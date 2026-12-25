use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_player::{PlaybackPhase, PlayerCommand, PlayerSnapshot, VideoFit, keymap::PlayerAction};
#[cfg(target_os = "ios")]
use akaru_player::{SeekMode, SeekTarget};
use akaru_present::DesktopPresenter;
use akaru_ui::{AppWindow, VideoData};
use slint::{ComponentHandle, Timer, TimerMode};

use super::{Binge, PlayerController, labels, mpris, pip};
use crate::{
    media_controls::{Command, micros},
    mobile::small_window as window,
    small_window::{Abilities, Film, News, Playback, Press, picture_in, presses, shape},
};

const JUMP: Duration = Duration::from_secs(10);
const UNTIL_THE_PLAYER_ANSWERS: Duration = Duration::from_millis(60);

#[derive(Default)]
pub(super) struct State {
    opens_on_leaving: Cell<bool>,
    played: Cell<bool>,
    closing: Cell<bool>,
    soon: Timer,
}

impl Binge {
    fn goes_on(&self, auto_play_next: bool) -> bool {
        let is_ready = self.card.is_some()
            && self
                .ready
                .as_ref()
                .is_some_and(|next| !next.choose_source());

        self.task.is_some() || (auto_play_next && is_ready)
    }
}

impl PlayerController {
    pub(super) fn follow_small_window(&self) {
        let preferences = self.ctx.app.small_window_preferences().unwrap_or_default();
        let me = self.me.clone();

        self.small_window
            .opens_on_leaving
            .set(preferences.opens_on_leaving);

        window::listen(Some(Rc::new(move |news| {
            if let Some(player) = me.upgrade().filter(|player| !player.left.get()) {
                player.hear_from_small_window(news);
            }
        })));
    }

    pub(super) fn leave_small_window(&self) {
        self.small_window.soon.stop();
        window::listen(None);
        window::forget();

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            data.set_small_window_offered(false);

            if data.get_small_window() {
                window::close();
            }
        }
    }

    pub(super) fn toggle_small_window(&self) -> bool {
        let is_offered = self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<VideoData>().get_small_window_offered());

        if is_offered {
            self.sync_small_window(&self.session.snapshot());
            window::toggle();
        }

        is_offered
    }

    pub(super) fn sync_small_window_soon(&self) {
        let me = self.me.clone();

        self.small_window
            .soon
            .start(TimerMode::SingleShot, UNTIL_THE_PLAYER_ANSWERS, move || {
                if let Some(player) = me.upgrade().filter(|player| !player.left.get()) {
                    player.sync_small_window(&player.session.snapshot());
                }
            });
    }

    pub(super) fn sync_small_window(&self, snapshot: &PlayerSnapshot) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let presenter = self.presenter_for_small_window(snapshot);

        if data.get_small_window_offered() != presenter.is_some() {
            data.set_small_window_offered(presenter.is_some());
        }

        if let Some(presenter) = &presenter {
            window::follow(
                presenter,
                self.film(&ui, snapshot),
                self.playback_now(snapshot),
            );
        } else {
            window::forget();
        }

        let is_done = presenter.is_none() || self.has_run_out(snapshot);

        if is_done && data.get_small_window() && !self.small_window.closing.replace(true) {
            window::close();
        }
    }

    fn presenter_for_small_window(
        &self,
        snapshot: &PlayerSnapshot,
    ) -> Option<Rc<DesktopPresenter>> {
        let is_music = labels::audio(&self.playback.borrow(), snapshot);

        self.host
            .as_ref()
            .and_then(|host| host.presenter())
            .filter(|presenter| !is_music && window::can_show(presenter))
    }

    fn has_run_out(&self, snapshot: &PlayerSnapshot) -> bool {
        if self.is_reconnecting() {
            return false;
        }

        match snapshot.phase {
            _ if snapshot.is_cut_off() => true,
            PlaybackPhase::Ended => {
                let auto_play_next = self.preferences.get().auto_play_next;
                let playback = self.playback.borrow();
                let part = self.part.get();

                let is_the_last = part + 1 >= playback.parts.len();
                let is_this_film = playback
                    .parts
                    .get(part)
                    .is_some_and(|part| snapshot.path.as_deref() == Some(&part.source.uri));

                is_this_film && is_the_last && !self.binge.borrow().goes_on(auto_play_next)
            }
            PlaybackPhase::Failed | PlaybackPhase::Condemned | PlaybackPhase::Closed => true,
            PlaybackPhase::Idle | PlaybackPhase::Loading | PlaybackPhase::Ready => false,
        }
    }

    fn film(&self, ui: &AppWindow, snapshot: &PlayerSnapshot) -> Film {
        let data = ui.global::<VideoData>();
        let playing = self.now_playing.borrow();
        let playback = self.playback.borrow();
        let is_live = data.get_live();
        let is_small = data.get_small_window();

        let plays = !snapshot.paused
            && matches!(
                snapshot.phase,
                PlaybackPhase::Loading | PlaybackPhase::Ready
            );
        let can = Abilities {
            plays,
            seeks: data.get_can_seek() && snapshot.seekable,
            live: is_live,
            has_next: if is_live {
                data.get_can_go_back()
            } else {
                self.can_go_on(&playing, &playback)
            },
            has_previous: data.get_can_go_back(),
        };
        let size = pip::video_size(snapshot);
        let is_filled = self.ctx.video_fit.get() == VideoFit::Fill;

        Film {
            plays,
            opens_by_itself: plays
                && (snapshot.video.is_some() || is_small)
                && self.small_window.opens_on_leaving.get(),
            shape: shape(size),
            picture: picture_in(self.picture_place(ui), size, is_filled),
            presses: presses(can, window::room()),
        }
    }

    fn picture_place(&self, ui: &AppWindow) -> [f32; 4] {
        let placed = self.host.as_ref().and_then(|host| host.framed(ui));

        placed.map_or_else(
            || {
                let size = ui.window().size();

                [0.0, 0.0, size.width as f32, size.height as f32]
            },
            |frame| [frame.x, frame.y, frame.width, frame.height],
        )
    }

    fn playback_now(&self, snapshot: &PlayerSnapshot) -> Playback {
        let playback = self.playback.borrow();
        let part = self.part.get();

        Playback {
            position: mpris::time(&playback, part, snapshot),
            duration: playback
                .live
                .is_none()
                .then(|| mpris::length(&playback, part, snapshot))
                .flatten(),
            paused: snapshot.paused,
        }
    }

    fn hear_from_small_window(&self, news: News) {
        match news {
            News::Opened => {
                self.small_window.played.set(false);
                self.small_window.closing.set(false);
                self.write_into_the_picture(true);
                self.disturb();
            }
            News::Covered => self.pause_for_now(),
            News::Closed => {
                self.write_into_the_picture(false);
                self.pause_for_now();
            }
            News::Uncovered => self.come_back(),
            News::Returned { in_one_move } => {
                if self.small_window.played.take() && in_one_move {
                    self.send(PlayerCommand::Play);
                }

                self.write_into_the_picture(false);
                self.disturb();
                self.show_controls();
                self.look_closely();
            }
            News::Refused => self.ctx.toast("The small window didn’t open. Try again."),
            News::Forbidden => self
                .ctx
                .toast("Allow picture in picture for Akaru in the settings of this device."),
            News::Pressed(press) => self.press(press),
            News::Jumped { micros } => self.apply_media_command(Command::Seek(micros)),
        }

        self.sync_small_window_soon();
    }

    #[cfg(target_os = "ios")]
    fn write_into_the_picture(&self, on: bool) {
        drop(self.session.write_into_the_picture(on));

        if self.session.snapshot().paused {
            self.send(PlayerCommand::Seek {
                target: SeekTarget::Relative(0.0),
                mode: SeekMode::Exact,
            });
        }
    }

    #[cfg(not(target_os = "ios"))]
    fn write_into_the_picture(&self, _on: bool) {}

    fn pause_for_now(&self) {
        if !self.session.snapshot().paused {
            self.small_window.played.set(true);
            self.send(PlayerCommand::Pause);
        }
    }

    fn press(&self, press: Press) {
        match press {
            Press::Play => self.apply_media_command(Command::Play),
            Press::Pause => self.apply_media_command(Command::Pause),
            Press::Back => self.apply_media_command(Command::Seek(-micros(JUMP))),
            Press::Forward => self.apply_media_command(Command::Seek(micros(JUMP))),
            Press::Previous => self.apply(PlayerAction::PreviousEpisode),
            Press::Next => self.apply(PlayerAction::NextEpisode),
        }
    }
}
