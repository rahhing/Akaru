use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};

use akaru_app::{
    CachedImage, DomainEvent, ImageFit, ImageSize, Lyrics, MusicItem, MusicTab, ProfileId,
    RepeatMode, TitleKey,
};
use akaru_discord::ActivityKind;
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use tokio::{
    sync::{broadcast, watch},
    task::{AbortHandle, JoinHandle},
};

use super::{
    card, player_key, player_navigation,
    transport::{self, Action, Command, View},
};
use crate::{
    AppWindow, MusicCardData, MusicControl, MusicData,
    keys::Pressed,
    pages::{Context, player::format_time},
    presence::NowPlaying,
};

mod mpris;

pub struct MusicPlayback {
    ctx: Rc<Context>,
    send: tokio::sync::mpsc::UnboundedSender<Command>,
    view: RefCell<watch::Receiver<View>>,
    watching: RefCell<Option<slint::JoinHandle<()>>>,
    task: RefCell<Option<JoinHandle<()>>>,
    state: RefCell<Display>,
    pub tab: Cell<MusicTab>,
    controls: RefCell<akaru_focus::Navigator>,
    presenting: Cell<bool>,
    mpris: RefCell<mpris::NowPlaying>,
}

#[derive(Default)]
struct Display {
    token: u64,
    tracks: Arc<Vec<MusicItem>>,
    lyrics: Option<Lyrics>,
    details: Vec<AbortHandle>,
    last_error: u64,
    profile: Option<ProfileId>,
}

impl Display {
    fn cancel(&mut self) {
        for task in self.details.drain(..) {
            task.abort();
        }
    }
}

fn shown_progress(position: Duration, duration: Option<Duration>) -> f32 {
    duration
        .filter(|duration| !duration.is_zero())
        .map_or(0.0, |duration| {
            (position.as_secs() as f32 / duration.as_secs_f32()).clamp(0.0, 1.0)
        })
}

impl MusicPlayback {
    pub fn new(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let (send, view, task) = transport::start(ctx.app.clone(), &ctx.runtime);

        let playback = Rc::new(Self {
            ctx: ctx.clone(),
            send,
            view: RefCell::new(view),
            watching: RefCell::default(),
            task: RefCell::new(Some(task)),
            state: RefCell::new(Display {
                profile: ctx.app.active_profile().map(|profile| profile.id),
                ..Display::default()
            }),
            tab: Cell::new(MusicTab::default()),
            controls: RefCell::new(player_navigation()),
            presenting: Cell::new(false),
            mpris: RefCell::default(),
        });

        playback.bind(ui);
        playback
    }

    pub fn send(&self, action: Action) {
        let _ = self.send.send(Command::Action(action));
    }

    pub fn video(&self, active: bool) -> bool {
        if !active {
            return self.send.send(Command::Video(false, None)).is_ok();
        }

        let (ack, done) = mpsc::sync_channel(1);

        let paused = self.send.send(Command::Video(true, Some(ack))).is_ok()
            && done.recv_timeout(Duration::from_secs(2)).is_ok();

        if paused {
            self.ctx.power.music(false);
            self.mpris.borrow_mut().unpublish();
        }

        paused
    }

    pub fn shutdown(&self) {
        let _ = self.send.send(Command::Shutdown);

        if let Some(task) = self.task.borrow_mut().take() {
            self.ctx.track_reporter(task);
        }

        if let Some(watching) = self.watching.borrow_mut().take() {
            watching.abort();
        }

        self.state.borrow_mut().cancel();
        self.ctx.power.music(false);

        self.mpris.borrow_mut().unpublish();
    }

    pub(super) fn current_key(&self) -> Option<TitleKey> {
        self.view
            .borrow()
            .borrow()
            .track
            .as_ref()
            .map(|track| track.key.clone())
    }

    pub fn key(&self, pressed: &Pressed) -> Option<bool> {
        let ui = self.ctx.ui.upgrade()?;
        let data = ui.global::<MusicData>();

        if !data.get_visible() || data.get_video() {
            return None;
        }
        if pressed.modifiers.control && pressed.text.eq_ignore_ascii_case("m") && !pressed.repeat {
            data.set_queue_open(false);
            data.set_expanded(!data.get_expanded());
            return Some(true);
        }
        if !data.get_expanded() {
            return None;
        }
        if pressed.text.as_str() == " " && !pressed.repeat {
            self.send(Action::PlayPause);
        } else if let Some(intent) = pressed.routed().intent {
            player_key(&data, &mut self.controls.borrow_mut(), intent);
        }

        Some(true)
    }

    fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<MusicData>();
        let weak = Rc::downgrade(self);

        data.on_control(move |control| {
            if let Some(player) = weak.upgrade() {
                player.send(match control {
                    MusicControl::Previous => Action::Previous,
                    MusicControl::PlayPause => Action::PlayPause,
                    MusicControl::Next => Action::Next,
                    MusicControl::Shuffle => Action::Shuffle,
                    MusicControl::Repeat => Action::Repeat,
                    MusicControl::Stop => Action::Stop,
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_jump(move |index| {
            if let (Ok(index), Some(player)) = (usize::try_from(index), weak.upgrade()) {
                player.send(Action::Select(index));
            }
        });

        let weak = Rc::downgrade(self);

        data.on_seek(move |progress| {
            if let Some(player) = weak.upgrade() {
                let view = player.view.borrow();

                if let Some(duration) = view.borrow().duration {
                    player.send(Action::Seek(duration.mul_f32(progress.clamp(0.0, 1.0))));
                }
            }
        });

        let weak = Rc::downgrade(self);

        data.on_set_volume(move |volume| {
            if let Some(player) = weak.upgrade() {
                player.send(Action::Volume(f64::from(volume) * 100.0));
            }
        });

        let weak = Rc::downgrade(self);
        let mut views = self.view.borrow().clone();
        let mut events = self.ctx.app.subscribe_events();

        let watching = slint::spawn_local(async move {
            while music_stirred(&mut views, &mut events).await {
                let Some(player) = weak.upgrade() else {
                    break;
                };

                player.refresh();
            }
        });

        *self.watching.borrow_mut() = watching.ok();
    }

    fn refresh(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let profile = self.ctx.app.active_profile().map(|profile| profile.id);

        if self.state.borrow().profile != profile {
            self.state.borrow_mut().profile = profile;
            self.tab.set(MusicTab::default());
            self.send(Action::Stop);
        }

        let mut reader = self.view.borrow_mut();

        if !reader.has_changed().unwrap_or_default() {
            return;
        }

        let view = reader.borrow_and_update().clone();

        drop(reader);

        let data = ui.global::<MusicData>();
        let mut state = self.state.borrow_mut();

        let playback_changed = data.get_visible() != view.track.is_some()
            || data.get_can_next() != view.next
            || (view.track.is_some() && view.token != state.token);

        if view.track.is_none() {
            state.cancel();
            data.set_expanded(false);
            data.set_queue_open(false);
        } else if view.token != state.token
            && let Some(track) = &view.track
        {
            state.cancel();
            state.token = view.token;
            state.lyrics = None;

            data.set_current(card(track, None, Image::default()));
            data.set_album(track.album.as_deref().unwrap_or_default().into());
            data.set_backdrop(Image::default());
            data.set_has_backdrop(false);
            data.set_lyrics(ModelRc::default());
            data.set_lyric_status("Loading lyrics…".into());

            state.details.extend(self.load_details(track, view.token));
        }
        if !Arc::ptr_eq(&state.tracks, &view.tracks) {
            state.tracks = view.tracks.clone();

            data.set_queue(ModelRc::new(VecModel::from(
                view.tracks
                    .iter()
                    .enumerate()
                    .map(|(index, track)| card(track, Some(index), Image::default()))
                    .collect::<Vec<_>>(),
            )));
        }
        if let Some((id, message)) = &view.error
            && *id != state.last_error
        {
            state.last_error = *id;
            self.ctx.toast(message);
        }

        data.set_visible(view.track.is_some());
        data.set_paused(view.paused);
        data.set_video(view.video);
        data.set_seekable(view.seekable);
        data.set_can_next(view.next);
        data.set_shuffled(view.shuffled);
        data.set_repeat(match view.repeat {
            RepeatMode::Off => 0,
            RepeatMode::All => 1,
            RepeatMode::One => 2,
        });
        data.set_queue_index(
            view.current
                .and_then(|index| index.try_into().ok())
                .unwrap_or(-1),
        );
        data.set_volume((view.volume / 100.0) as f32);
        data.set_elapsed(format_time(view.position).into());
        data.set_total(view.duration.map(format_time).unwrap_or_default().into());
        data.set_progress(shown_progress(view.position, view.duration));
        data.set_lyric(lyric_index(state.lyrics.as_ref(), view.position));

        drop(state);
        if playback_changed {
            data.invoke_playback_changed();
        }

        self.ctx
            .power
            .music(view.track.is_some() && !view.video && !view.stopped && !view.paused);
        self.show_presence(&view);

        self.publish(&view);
    }

    fn show_presence(&self, view: &View) {
        let listening = view.track.as_ref().filter(|_| !view.video && !view.stopped);

        match listening {
            Some(track) => self.ctx.presence.show(Some(NowPlaying {
                media: &akaru_app::PresenceMedia::default(),
                kind: ActivityKind::Listening,
                title: &track.title,
                subtitle: track.artist.as_deref(),
                position: view.position,
                duration: view.duration,
                paused: view.paused,
                artwork: track.artwork.poster.as_deref(),
            })),
            None if self.presenting.replace(false) => self.ctx.presence.clear(),
            None => {}
        }

        if listening.is_some() {
            self.presenting.set(true);
        }
    }

    fn load_details(self: &Rc<Self>, track: &MusicItem, token: u64) -> Vec<AbortHandle> {
        let app = self.ctx.app.clone();
        let key = track.key.clone();
        let weak = Rc::downgrade(self);

        let lyrics = self
            .ctx
            .spawn(async move { app.music_lyrics(key).await }, move |result| {
                let Some(player) = weak
                    .upgrade()
                    .filter(|player| player.state.borrow().token == token)
                else {
                    return;
                };
                let Some(ui) = player.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MusicData>();

                match result {
                    Ok(Some(lyrics)) => {
                        let position = player.view.borrow().borrow().position;

                        data.set_lyrics(ModelRc::new(VecModel::from(
                            lyrics
                                .lines()
                                .iter()
                                .map(|line| line.text.as_str().into())
                                .collect::<Vec<_>>(),
                        )));
                        data.set_lyric(lyric_index(Some(&lyrics), position));
                        player.state.borrow_mut().lyrics = Some(lyrics);
                    }
                    Ok(None) => {
                        data.set_lyric_status("Lyrics are unavailable for this track.".into())
                    }
                    Err(_) => data.set_lyric_status("Could not load lyrics.".into()),
                }
            });
        let mut details = vec![lyrics];

        let TitleKey::Server { server, .. } = &track.key else {
            return details;
        };
        let Some(path) = track.artwork.poster.clone() else {
            return details;
        };

        for blurred in [false, true] {
            let weak = Rc::downgrade(self);
            let app = self.ctx.app.clone();
            let server = server.clone();
            let path = path.clone();
            let size = ImageSize {
                width: 480,
                height: 480,
                fit: ImageFit::Cover,
                blurred,
            };

            let task = self.ctx.spawn(
                async move { app.artwork(server, path, size).await },
                move |result| {
                    let Some(player) = weak
                        .upgrade()
                        .filter(|player| player.state.borrow().token == token)
                    else {
                        return;
                    };
                    if let Ok(artwork) = result {
                        player.apply_artwork(artwork, blurred, token);
                    }
                },
            );

            details.push(task);
        }

        details
    }

    fn apply_artwork(self: &Rc<Self>, artwork: CachedImage, blurred: bool, _token: u64) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MusicData>();
        let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            artwork.rgba(),
            artwork.width(),
            artwork.height(),
        );
        let image = Image::from_rgba8(pixels);

        if blurred {
            data.set_has_backdrop(true);
            data.set_backdrop(image);
        } else {
            let mut current: MusicCardData = data.get_current();

            current.image = image;
            current.has_image = true;
            data.set_current(current);

            {
                let view = self.view.borrow().borrow().clone();

                self.mpris.borrow_mut().artwork(_token, artwork.file);
                self.publish(&view);
            }
        }
    }
}

impl Drop for MusicPlayback {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn music_stirred(
    views: &mut watch::Receiver<View>,
    events: &mut broadcast::Receiver<DomainEvent>,
) -> bool {
    loop {
        tokio::select! {
            changed = views.changed() => return changed.is_ok(),
            event = events.recv() => match event {
                Ok(DomainEvent::ProfileSwitched { .. } | DomainEvent::ProfileDeleted { .. })
                | Err(broadcast::error::RecvError::Lagged(_)) => return true,
                Ok(_) => {}
                Err(broadcast::error::RecvError::Closed) => return false,
            },
        }
    }
}

fn lyric_index(lyrics: Option<&Lyrics>, position: Duration) -> i32 {
    lyrics
        .and_then(|lyrics| lyrics.active_line(position))
        .and_then(|index| index.try_into().ok())
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_moves_once_a_second_with_the_clock() {
        let length = Some(Duration::from_secs(200));
        let at = |millis| shown_progress(Duration::from_millis(millis), length);

        assert_eq!(at(50_000), 0.25);
        assert_eq!(at(50_000), at(50_920));
        assert!(at(51_000) > at(50_920));
        assert_eq!(at(400_000), 1.0);
        assert_eq!(shown_progress(Duration::from_secs(4), None), 0.0);
        assert_eq!(
            shown_progress(Duration::from_secs(4), Some(Duration::ZERO)),
            0.0
        );
    }
}
