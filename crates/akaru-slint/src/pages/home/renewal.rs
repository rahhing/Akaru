use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::CatalogRail;
#[cfg(not(mobile))]
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};
use slint::{Timer, TimerMode};
use tokio::task::AbortHandle;

use super::HomeController;
use crate::resting::{self, Stay};

const LOOK: Duration = Duration::from_secs(5);
const AFTER_RETURNING: Duration = Duration::from_secs(60);
const WHILE_WATCHED: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(super) struct State {
    rails: Vec<CatalogRail>,
    timer: Timer,
    asked: Cell<Option<Instant>>,
    attended: Cell<bool>,
    left: Cell<bool>,
    task: RefCell<Option<AbortHandle>>,
}

impl State {
    pub(super) fn new(rails: Vec<CatalogRail>) -> Self {
        Self {
            rails,
            asked: Cell::new(Some(Instant::now())),
            attended: Cell::new(true),
            ..Self::default()
        }
    }

    fn rest(&self) {
        self.attended.set(false);
        self.timer.stop();
    }

    pub(super) fn stop(&self) {
        self.left.set(true);
        self.timer.stop();

        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn is_due(&self, attended: bool, while_watched: Duration) -> bool {
        if !attended {
            self.attended.set(false);
        }

        let wait = if self.attended.get() {
            while_watched
        } else {
            AFTER_RETURNING
        };

        attended && self.asked.get().is_none_or(|asked| asked.elapsed() >= wait)
    }
}

impl HomeController {
    pub(super) fn keep_current(self: &Rc<Self>) {
        if self.ctx.sample.get() || self.no_sources || self.renewal.rails.is_empty() {
            return;
        }

        self.look_now_and_then();

        resting::follow(
            self.ctx.app.device(),
            Rc::downgrade(self),
            |home, stay| match stay {
                Stay::Left => home.renewal.rest(),
                Stay::Back => home.look_now_and_then(),
            },
        );
    }

    fn look_now_and_then(self: &Rc<Self>) {
        if self.renewal.left.get() {
            return;
        }

        let weak = Rc::downgrade(self);

        self.renewal
            .timer
            .start(TimerMode::Repeated, LOOK, move || {
                if let Some(home) = weak.upgrade() {
                    home.renew_when_due();
                }
            });
    }

    fn renew_when_due(&self) {
        let condition = self.ctx.app.device().condition();
        let while_watched = condition.pause_between_refreshes(WHILE_WATCHED);

        if self.renewal.is_due(self.is_attended(), while_watched) {
            self.renew();
        }
    }

    #[cfg(mobile)]
    fn is_attended(&self) -> bool {
        self.ctx.app.device().condition().shown
    }

    #[cfg(not(mobile))]
    fn is_attended(&self) -> bool {
        self.ctx
            .ui
            .upgrade()
            .and_then(|ui| ui.window().with_winit_window(|window| window.has_focus()))
            .unwrap_or_default()
    }

    pub(super) fn renew(&self) {
        self.renewal.asked.set(Some(Instant::now()));
        self.renewal.attended.set(true);

        let app = self.ctx.app.clone();
        let rails = self.renewal.rails.clone();

        let task = self.ctx.spawn(
            async move { app.refresh_server_home(rails).await },
            |renewed| {
                if let Err(error) = renewed {
                    tracing::debug!(%error, "Home stays as it was");
                }
            },
        );

        if let Some(former) = self.renewal.task.borrow_mut().replace(task) {
            former.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked_ago(seconds: u64) -> State {
        let state = State::new(Vec::new());

        state
            .asked
            .set(Instant::now().checked_sub(Duration::from_secs(seconds)));
        state
    }

    #[test]
    fn home_is_asked_for_again_only_while_someone_looks_at_it() {
        let state = asked_ago(600);

        assert!(!state.is_due(false, WHILE_WATCHED));
        assert!(state.is_due(true, WHILE_WATCHED));
    }

    #[test]
    fn coming_back_to_the_window_brings_home_up_to_date_sooner() {
        let state = asked_ago(90);

        assert!(!state.is_due(true, WHILE_WATCHED));
        assert!(!state.is_due(false, WHILE_WATCHED));
        assert!(state.is_due(true, WHILE_WATCHED));

        let state = asked_ago(20);

        assert!(!state.is_due(false, WHILE_WATCHED));
        assert!(!state.is_due(true, WHILE_WATCHED));
    }

    #[test]
    fn a_phone_that_was_left_brings_home_up_to_date_once_it_is_back() {
        let state = asked_ago(90);

        assert!(!state.is_due(true, WHILE_WATCHED));

        state.rest();

        assert!(state.is_due(true, WHILE_WATCHED));
    }

    #[test]
    fn home_waits_longer_when_the_device_saves_power() {
        let state = asked_ago(600);

        assert!(state.is_due(true, WHILE_WATCHED));
        assert!(!state.is_due(true, WHILE_WATCHED * 4));
    }
}
