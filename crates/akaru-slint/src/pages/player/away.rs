use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_player::{PlaybackPhase, PlayerCommand, PlayerSnapshot};
use slint::{ComponentHandle, TimerMode};

use super::{Begin, PlayerController, TICK};
use crate::{
    LinkData,
    resting::{self, Stay},
};

const CALM_TICK: Duration = Duration::from_secs(1);
const CALM_AFTER: Duration = Duration::from_secs(4);
const PARK_AFTER: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Parked {
    position: Option<Duration>,
}

#[derive(Debug, Default)]
pub(super) struct Away {
    left: Cell<bool>,
    paused_for: Cell<Duration>,
    alone_for: Cell<Duration>,
    seen_at: Cell<Option<Duration>>,
    parked: Cell<Option<Parked>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Look { after: Duration },
    Park,
}

impl Away {
    pub(super) fn is_parked(&self) -> bool {
        self.parked.get().is_some()
    }

    fn start_over(&self) {
        self.paused_for.set(Duration::ZERO);
        self.alone_for.set(Duration::ZERO);
        self.seen_at.set(None);
    }

    fn next(&self, passed: Duration, paused: bool) -> Next {
        if !paused {
            self.start_over();

            return Next::Look {
                after: if self.left.get() { CALM_TICK } else { TICK },
            };
        }

        self.paused_for.set(self.paused_for.get() + passed);
        self.alone_for.set(if self.left.get() {
            self.alone_for.get() + passed
        } else {
            Duration::ZERO
        });

        if self.alone_for.get() >= PARK_AFTER {
            return Next::Park;
        }

        Next::Look {
            after: if self.paused_for.get() >= CALM_AFTER {
                CALM_TICK
            } else {
                TICK
            },
        }
    }
}

impl PlayerController {
    pub(super) fn follow_device(self: &Rc<Self>) {
        resting::follow(
            self.ctx.app.device(),
            Rc::downgrade(self),
            |player, stay| match stay {
                Stay::Left => player.go_away(),
                Stay::Back => player.come_back(),
            },
        );
    }

    pub(super) fn start_ticking(&self) {
        let me = self.me.clone();

        self.tick_timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(player) = me.upgrade() {
                player.tick();
            }
        });
    }

    pub(super) fn look_closely(&self) {
        self.away.start_over();

        if self.tick_timer.running() && self.tick_timer.interval() != TICK {
            self.tick_timer.set_interval(TICK);
        }
    }

    pub(super) fn settle_tick(&self, snapshot: &PlayerSnapshot) {
        if !self.ctx.app.device().is_handheld() || self.left.get() {
            return;
        }

        let paused = snapshot.paused && !self.is_shared_with_others();
        let can_be_reopened = self.playback.borrow().link.is_none();

        let has_a_place = snapshot.phase == PlaybackPhase::Ready && !snapshot.position.is_zero();

        if paused && has_a_place && self.ctx.app.device().condition().is_watched() {
            self.away.seen_at.set(Some(snapshot.position));
        }

        match self.away.next(self.tick_timer.interval(), paused) {
            Next::Look { after } if self.tick_timer.interval() != after => {
                self.tick_timer.set_interval(after);
            }
            Next::Look { .. } => {}
            Next::Park if can_be_reopened => self.park(snapshot),
            Next::Park => self.tick_timer.set_interval(CALM_TICK),
        }
    }

    fn go_away(&self) {
        if self.left.get() {
            return;
        }

        self.away.left.set(true);
        self.preview_timer.stop();
        self.hide_timer.stop();
    }

    pub(super) fn come_back(&self) {
        self.away.left.set(false);

        if self.left.get() {
            return;
        }

        if !self.away.is_parked() && !self.tick_timer.running() {
            self.start_ticking();
        }

        self.reopen_once_it_can_be_drawn();
        self.restart_hide_timer();
        self.look_closely();
    }

    pub(super) fn forget_what_was_parked(&self) {
        if self.away.parked.take().is_some() {
            self.start_ticking();
        }
    }

    fn reopen_once_it_can_be_drawn(&self) {
        if !self.away.is_parked() {
            return;
        }

        let me = self.me.clone();
        let reopen = move || {
            if let Some(player) = me.upgrade() {
                player.reopen();
            }
        };

        match self.host.as_ref().and_then(|host| host.presenter()) {
            Some(presenter) => presenter.when_ready(reopen),
            None => reopen(),
        }
    }

    pub(super) fn reopen(&self) -> bool {
        if self.left.get() {
            return false;
        }

        let Some(parked) = self.away.parked.take() else {
            return false;
        };

        self.torrent_rests(false);
        self.load_part_at(self.part.get(), parked.position, Begin::Paused);
        self.start_ticking();
        true
    }

    fn torrent_rests(&self, rests: bool) {
        let playback = self.playback.borrow();
        let torrent = playback
            .streaming
            .as_ref()
            .and_then(|streaming| streaming.torrent.as_ref());

        let Some((torrents, film)) = torrent else {
            return;
        };

        let answer = self.ctx.runtime.block_on(async {
            if rests {
                torrents.rest(film).await
            } else {
                torrents.resume(film).await
            }
        });

        if let Err(error) = answer {
            tracing::warn!(%error, rests, "the torrent of the film didn’t follow");
        }
    }

    fn park(&self, snapshot: &PlayerSnapshot) {
        if matches!(snapshot.phase, PlaybackPhase::Ended | PlaybackPhase::Failed) {
            self.tick_timer.stop();
            return;
        }

        let playback = self.playback.borrow();
        let is_loaded = snapshot.phase == PlaybackPhase::Ready
            && snapshot.path.as_deref() == Some(&playback.parts[self.part.get()].source.uri);

        if !is_loaded {
            return;
        }

        self.away.parked.set(Some(Parked {
            position: playback
                .live
                .is_none()
                .then(|| self.away.seen_at.get().unwrap_or(snapshot.position)),
        }));
        drop(playback);

        self.tick_timer.stop();
        self.previews.take();
        self.now_playing.borrow_mut().unpublish();
        self.ctx.presence.clear();
        self.ctx.power.player(false, false);
        self.send(PlayerCommand::Stop);
        self.torrent_rests(true);
    }

    fn is_shared_with_others(&self) -> bool {
        self.ctx.ui.upgrade().is_some_and(|ui| {
            let link = ui.global::<LinkData>();

            link.get_hosting() || !link.get_party().is_empty()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: Next = Next::Look { after: TICK };
    const CALM: Next = Next::Look { after: CALM_TICK };

    #[test]
    fn a_paused_film_on_show_is_looked_at_less_often_but_stays() {
        let away = Away::default();

        assert_eq!(away.next(TICK, true), SHOWN);
        assert_eq!(away.next(CALM_AFTER, true), CALM);
        assert_eq!(away.next(PARK_AFTER * 10, true), CALM);
        assert_eq!(away.next(CALM_TICK, false), SHOWN);
        assert_eq!(away.next(TICK, true), SHOWN);
    }

    #[test]
    fn a_film_that_was_paused_for_long_still_waits_a_minute_after_leaving() {
        let away = Away::default();

        away.next(PARK_AFTER * 5, true);
        away.left.set(true);

        assert_eq!(away.next(CALM_TICK, true), CALM);
        assert_eq!(away.next(PARK_AFTER / 2, true), CALM);
        assert_eq!(away.next(PARK_AFTER / 2, true), Next::Park);
    }

    #[test]
    fn what_plays_after_leaving_is_never_put_away() {
        let away = Away::default();

        away.left.set(true);

        assert_eq!(away.next(PARK_AFTER * 60, false), CALM);
        assert_eq!(away.next(CALM_TICK, true), SHOWN);
        assert_eq!(away.next(PARK_AFTER, true), Next::Park);
    }
}
