use std::{sync::Arc, time::Duration};

use satra_app::{EpisodeRef, ImageFit, ImageSize, QueueItem, SeriesEpisode, TitleKey};
use satra_player::{
    PlaybackPhase, PlayerCommand, PlayerSnapshot, SeekMode, SeekTarget, tracks::TrackKind,
};
use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit::window::UserAttentionType},
};
use tokio::task::AbortHandle;
use zbus::OwnedObjectPath;

use crate::{
    mpris::{Command, Metadata, Properties, Service, Status, micros},
    navigation::PlayRequest,
    pages::player::{PlayerController, Prepared, Remote, playback},
};

#[derive(Default)]
pub(super) struct NowPlaying {
    service: Option<Service>,
    metadata: Option<Arc<Metadata>>,
    tags: Option<Arc<satra_player::snapshot::MediaTags>>,
    audio: bool,
    artwork_task: Option<AbortHandle>,
    neighbors_task: Option<AbortHandle>,
    back_task: Option<AbortHandle>,
    history: Vec<PlayRequest>,
    previous: Option<QueueItem>,
    has_next_episode: bool,
    replacing_entry: Option<i64>,
    seek_on_load: bool,
}

impl NowPlaying {
    pub(super) fn loading(&mut self, entry: Option<i64>, seek: bool) {
        self.replacing_entry = entry;
        self.seek_on_load = seek;
    }

    pub(super) fn change_track(&mut self) {
        self.unpublish();
        self.metadata.take();
        self.tags.take();
        self.previous.take();
        self.has_next_episode = false;

        for task in [
            self.artwork_task.take(),
            self.neighbors_task.take(),
            self.back_task.take(),
        ]
        .into_iter()
        .flatten()
        {
            task.abort();
        }
    }

    pub(super) fn unpublish(&mut self) {
        self.service.take();
    }

    fn is_track(&self, id: &OwnedObjectPath) -> bool {
        self.metadata
            .as_ref()
            .is_some_and(|metadata| metadata.id == *id)
    }

    fn can_go_previous(&self) -> bool {
        self.back_task.is_none() && (!self.history.is_empty() || self.previous.is_some())
    }
}

impl PlayerController {
    pub(super) fn sync_now_playing(
        &self,
        playback: &Prepared,
        snapshot: &PlayerSnapshot,
        seeked: bool,
    ) {
        let mut playing = self.now_playing.borrow_mut();

        #[cfg(test)]
        let Some(address) = self.ctx.test_mpris_bus.borrow().clone() else {
            return;
        };

        #[cfg(not(test))]
        if self.host.is_none() {
            return;
        }

        if !matches!(snapshot.phase, PlaybackPhase::Ready | PlaybackPhase::Ended)
            || snapshot.playlist_entry_id.is_none()
            || snapshot.playlist_entry_id == playing.replacing_entry
        {
            return;
        }

        playing.replacing_entry = None;

        let is_audio = audio(playback, snapshot);

        if playing.metadata.is_none() {
            let metadata = self.track_metadata(playback, snapshot, is_audio);

            self.load_artwork(&mut playing, playback, &metadata.id);
            self.find_episode_neighbors(&mut playing, playback, &metadata.id);

            playing.metadata = Some(Arc::new(metadata));
            playing.tags = is_audio.then(|| snapshot.tags.clone());
            playing.audio = is_audio;
        }

        let length = length(playback, self.part.get(), snapshot);
        let mut metadata = playing
            .metadata
            .as_ref()
            .expect("the track is loaded")
            .clone();

        if metadata.length != length {
            Arc::make_mut(&mut metadata).length = length;
        }
        if playing.audio != is_audio || (is_audio && playing.tags.as_ref() != Some(&snapshot.tags))
        {
            let (title, artist, album) = track_labels(playback, snapshot, is_audio);
            let labels = Arc::make_mut(&mut metadata);

            labels.title = title;
            labels.artist = artist;
            labels.album = album;
            playing.tags = is_audio.then(|| snapshot.tags.clone());
            playing.audio = is_audio;
        }

        playing.metadata = Some(metadata.clone());

        let part = self.part.get();
        let position = time(playback, part, snapshot);
        let ended = snapshot.phase == PlaybackPhase::Ended && part + 1 == playback.parts.len();
        let properties = Properties {
            metadata,
            status: if ended {
                Status::Stopped
            } else if snapshot.paused {
                Status::Paused
            } else {
                Status::Playing
            },
            can_play: true,
            can_seek: snapshot.seekable,
            can_next: playing.has_next_episode || self.ctx.app.has_queued_items(),
            can_previous: playing.can_go_previous(),
            volume: if snapshot.muted {
                0.0
            } else {
                snapshot.volume / 100.0
            },
            rate: snapshot.speed,
        };
        let jumped = (!snapshot.seeking && std::mem::take(&mut playing.seek_on_load)) || seeked;

        if let Some(service) = &playing.service {
            service.update(properties, position, jumped);
        } else {
            let weak = self.me.clone();
            let apply = move |command| {
                if let Some(controller) = weak.upgrade().filter(|controller| !controller.left.get())
                {
                    controller.apply_media_command(command);
                }
            };

            #[cfg(test)]
            let service = Service::start_on(
                &self.ctx.runtime,
                zbus::connection::Builder::address(address),
                properties,
                position,
                apply,
            );
            #[cfg(not(test))]
            let service = Service::start(&self.ctx.runtime, properties, position, apply);

            playing.service = Some(service);
        }
    }

    fn track_metadata(
        &self,
        playback: &Prepared,
        snapshot: &PlayerSnapshot,
        audio: bool,
    ) -> Metadata {
        let (title, artist, album) = track_labels(playback, snapshot, audio);
        let mut metadata = Metadata::new(title);

        metadata.artist = artist;
        metadata.album = album;

        metadata
    }

    fn load_artwork(&self, playing: &mut NowPlaying, playback: &Prepared, id: &OwnedObjectPath) {
        let tracking_key = playback
            .tracking
            .as_ref()
            .map(|tracking| &tracking.identity().title);
        let key = playback.remote.as_ref().map(Remote::key).or(tracking_key);
        let Some(key) = key else {
            return;
        };
        let initial = &playback.parts[playback.initial_part];
        let resumed = initial
            .offset
            .saturating_add(initial.source.start.unwrap_or_default());

        let frame = self.ctx.cards.frames.resume_path(key, resumed);
        let artwork = playback
            .remote
            .as_ref()
            .map(|remote| remote.session().artwork().clone())
            .or_else(|| self.ctx.app.title(key).map(|view| view.card.artwork))
            .unwrap_or_default();
        let paths = [artwork.poster, artwork.backdrop];
        let server = match key {
            TitleKey::Server { server, .. } => Some(server.clone()),
            _ => None,
        };
        let cache = self.ctx.cards.artwork.cache();
        let app = Arc::downgrade(&self.ctx.app);
        let weak = self.me.clone();
        let id = id.clone();

        playing.artwork_task = Some(self.ctx.spawn(
            async move {
                if frame.is_some() {
                    return frame;
                }

                for path in paths.into_iter().flatten() {
                    let file = match &server {
                        Some(server) => {
                            let app = app.upgrade()?;
                            let size = ImageSize {
                                width: 480,
                                height: 720,
                                fit: ImageFit::Cover,
                                blurred: false,
                            };

                            app.artwork(server.clone(), path, size)
                                .await
                                .ok()
                                .and_then(|image| image.file)
                        }
                        None => cache.cache_file(path).await,
                    };

                    if file.is_some() {
                        return file;
                    }
                }

                None
            },
            move |file| {
                if let Some(controller) = weak.upgrade() {
                    let mut playing = controller.now_playing.borrow_mut();

                    if let Some(metadata) = playing
                        .metadata
                        .as_mut()
                        .filter(|metadata| metadata.id == id)
                    {
                        Arc::make_mut(metadata).artwork = file;
                        playing.artwork_task.take();
                    }
                }
            },
        ));
    }

    fn find_episode_neighbors(
        &self,
        playing: &mut NowPlaying,
        playback: &Prepared,
        id: &OwnedObjectPath,
    ) {
        let Some(remote) = &playback.remote else {
            return;
        };
        let session = remote.session().clone();

        if session.episode().is_none() {
            return;
        }

        let app = Arc::downgrade(&self.ctx.app);
        let weak = self.me.clone();
        let id = id.clone();

        playing.neighbors_task = Some(self.ctx.spawn(
            async move {
                let app = app.upgrade()?;

                app.adjacent_episodes(&session).await.ok()
            },
            move |neighbors| {
                if let Some(controller) = weak.upgrade() {
                    let mut playing = controller.now_playing.borrow_mut();

                    if playing.is_track(&id) {
                        playing.neighbors_task.take();

                        if let Some((previous, next)) = neighbors {
                            playing.previous = previous;
                            playing.has_next_episode = next.is_some();
                        }
                    }
                }
            },
        ));
    }

    pub(super) fn remember_previous(&self) {
        if let Some(request) = previous_request(&self.playback.borrow()) {
            self.now_playing.borrow_mut().history.push(request);
        }
    }

    fn play_previous(&self) {
        let mut playing = self.now_playing.borrow_mut();

        if !playing.can_go_previous() {
            return;
        }

        let from_history = playing.history.last().cloned();
        let from_episode = playing.previous.as_ref().map(|item| PlayRequest::Title {
            key: item.key.clone(),
            series: Some(self.playback.borrow().series.clone()),
            episode: None,
        });

        let Some(request) = from_history.clone().or(from_episode) else {
            return;
        };
        let Some(id) = playing
            .metadata
            .as_ref()
            .map(|metadata| metadata.id.clone())
        else {
            return;
        };
        let app = Arc::downgrade(&self.ctx.app);
        let clip = self.ctx.clip.clone();
        let weak = self.me.clone();

        playing.back_task = Some(self.ctx.spawn(
            async move {
                let Some(app) = app.upgrade() else {
                    return Ok(None);
                };

                playback::prepare(&app, request, clip).await.map(Some)
            },
            move |prepared| {
                let Some(controller) = weak.upgrade().filter(|controller| !controller.left.get())
                else {
                    return;
                };
                let mut playing = controller.now_playing.borrow_mut();

                if !playing.is_track(&id) {
                    return;
                }
                playing.back_task.take();

                let prepared = match prepared {
                    Ok(Some(prepared)) => prepared,
                    Ok(None) => return,
                    Err(error) => {
                        controller.ctx.toast(&error.to_string());
                        return;
                    }
                };

                if from_history.is_some() {
                    let playback = controller.playback.borrow();

                    if let Some(remote) = &playback.remote {
                        let item = QueueItem {
                            key: remote.key().clone(),
                            title: remote.session().source.title.clone(),
                        };

                        if let Err(error) = controller.ctx.app.play_next(item) {
                            controller.ctx.toast(&error.to_string());
                            return;
                        }
                    }

                    playing.history.pop();
                }

                drop(playing);
                controller.replace_playback(prepared);
            },
        ));
    }

    fn apply_media_command(&self, command: Command) {
        match command {
            Command::Raise => {
                if let Some(ui) = self.ctx.ui.upgrade() {
                    let _ = ui.show();

                    ui.window().set_minimized(false);
                    ui.window().with_winit_window(|window| {
                        window.focus_window();
                        if !window.has_focus() {
                            window.request_user_attention(Some(UserAttentionType::Informational));
                        }
                    });
                }
            }
            Command::Stop => self.ctx.stop_playback(),
            Command::Next => self.play_next(),
            Command::Previous => self.play_previous(),
            Command::Seek(offset) => self.seek_media(None, offset),
            Command::SetPosition(track, position) => self.seek_media(Some(&track), position),
            Command::Volume(volume) => {
                self.send(PlayerCommand::SetVolume(volume * 100.0));

                if volume > 0.0 && self.session.snapshot().muted {
                    self.send(PlayerCommand::SetMute(false));
                }
            }
            Command::Rate(rate) => self.send(PlayerCommand::SetSpeed(rate)),
            Command::Play => self.resume_media(),
            Command::Pause => self.send(PlayerCommand::Pause),
            Command::PlayPause => {
                if self.session.snapshot().phase == PlaybackPhase::Ended {
                    self.resume_media();
                } else {
                    self.send(PlayerCommand::TogglePause);
                }
            }
        }
    }

    fn resume_media(&self) {
        if self.session.snapshot().phase == PlaybackPhase::Ended {
            self.seek_media(None, i64::MIN);
        }

        self.send(PlayerCommand::Play);
    }

    fn seek_media(&self, track: Option<&OwnedObjectPath>, offset: i64) {
        let snapshot = self.session.snapshot();
        let playback = self.playback.borrow();
        let part = self.part.get();
        let playing = self.now_playing.borrow();

        if !snapshot.seekable
            || !matches!(snapshot.phase, PlaybackPhase::Ready | PlaybackPhase::Ended)
            || snapshot.playlist_entry_id == playing.replacing_entry
            || snapshot.path.as_deref() != Some(&playback.parts[part].source.uri)
            || track.is_some_and(|id| !playing.is_track(id))
        {
            return;
        }

        let position = if track.is_some() {
            offset
        } else {
            micros(time(&playback, part, &snapshot))
                .saturating_add(offset)
                .max(0)
        };
        let position = Duration::from_micros(position as u64);
        let duration = length(&playback, part, &snapshot);

        if duration.is_some_and(|duration| position > duration) {
            let can_advance = playing.has_next_episode || self.ctx.app.has_queued_items();

            drop(playing);
            drop(playback);
            if track.is_none() && can_advance {
                self.play_next();
            }

            return;
        }

        let target_part = playback
            .parts
            .iter()
            .rposition(|part| part.offset <= position)
            .unwrap_or_default();
        let target_position = position.saturating_sub(playback.parts[target_part].offset);

        drop(playing);
        drop(playback);

        if target_part == part {
            self.send(PlayerCommand::Seek {
                target: SeekTarget::Absolute(target_position),
                mode: SeekMode::Exact,
            });
        } else {
            self.load_part_at(target_part, Some(target_position));
        }
    }
}

fn audio(playback: &Prepared, snapshot: &PlayerSnapshot) -> bool {
    if let Some(remote) = &playback.remote {
        let session = remote.session();

        if session.is_audio() || session.episode().is_some() {
            return session.is_audio();
        }
    }

    snapshot.tracks_of(TrackKind::Audio).next().is_some()
        && !snapshot
            .tracks_of(TrackKind::Video)
            .any(|track| !track.is_album_art)
}

fn audio_metadata(
    playback: &Prepared,
    snapshot: &PlayerSnapshot,
) -> (String, Option<String>, Option<String>) {
    let tags = &snapshot.tags;
    let title = tags
        .title
        .clone()
        .unwrap_or_else(|| playback_title(playback).to_owned());
    let artist = tags.artist.clone().or_else(|| {
        playback
            .remote
            .as_ref()?
            .session()
            .audio_artist()
            .map(str::to_owned)
    });

    (title, artist, tags.album.clone())
}

fn track_labels(
    playback: &Prepared,
    snapshot: &PlayerSnapshot,
    audio: bool,
) -> (String, Option<String>, Option<String>) {
    if audio {
        return audio_metadata(playback, snapshot);
    }

    let title = playback_title(playback).to_owned();
    let remote_episode = playback
        .remote
        .as_ref()
        .and_then(|remote| remote.session().episode());
    let local_episode = playback.tracking.as_ref().and_then(|tracking| {
        let EpisodeRef::Main { number } = tracking.identity().episode else {
            return None;
        };

        Some(SeriesEpisode {
            series: Some(playback.series.clone()),
            season: None,
            number: Some(number),
        })
    });

    let Some(episode) = remote_episode.or(local_episode.as_ref()) else {
        return (title, None, None);
    };
    let series = episode.series.as_deref().unwrap_or(&playback.series);
    let number = match (episode.season, episode.number) {
        (Some(season), Some(number)) => Some(format!("S{season:02}E{number:02}")),
        (None, Some(number)) => Some(format!("Episode {number}")),
        _ => None,
    };
    let artist = number.map_or_else(
        || series.to_owned(),
        |number| format!("{series} · {number}"),
    );

    (title, Some(artist), Some(series.to_owned()))
}

fn playback_title(playback: &Prepared) -> &str {
    if playback.episode.is_empty() {
        &playback.series
    } else {
        &playback.episode
    }
}

fn previous_request(playback: &Prepared) -> Option<PlayRequest> {
    if let Some(remote) = &playback.remote {
        return Some(PlayRequest::Title {
            key: remote.key().clone(),
            series: Some(playback.series.clone()),
            episode: (!playback.episode.is_empty()).then(|| playback.episode.clone()),
        });
    }

    playback.local.clone().map(PlayRequest::Local)
}

fn length(playback: &Prepared, index: usize, snapshot: &PlayerSnapshot) -> Option<Duration> {
    playback
        .remote
        .as_ref()
        .and_then(|remote| remote.session().duration().map(Duration::from))
        .or_else(|| {
            let last = playback.parts.last()?;
            let duration = last.duration.or_else(|| {
                (index + 1 == playback.parts.len())
                    .then_some(snapshot.duration)
                    .flatten()
            })?;

            Some(last.offset.saturating_add(duration))
        })
}

fn time(playback: &Prepared, index: usize, snapshot: &PlayerSnapshot) -> Duration {
    if snapshot.phase == PlaybackPhase::Ended
        && index + 1 == playback.parts.len()
        && let Some(duration) = length(playback, index, snapshot)
    {
        return duration;
    }

    playback.parts[index]
        .offset
        .saturating_add(snapshot.position)
}
