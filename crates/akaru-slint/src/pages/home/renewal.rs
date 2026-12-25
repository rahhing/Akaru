use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::CatalogRail;
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};
use tokio::task::AbortHandle;

use super::HomeController;

const LOOK: Duration = Duration::from_secs(5);
const AFTER_RETURNING: Duration = Duration::from_secs(60);
const WHILE_WATCHED: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(super) struct State {
    rails: Vec<CatalogRail>,
    timer: Timer,
    asked: Cell<Option<Instant>>,
    attended: Cell<bool>,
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

    pub(super) fn stop(&self) {
        self.timer.stop();

        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }

    fn is_due(&self, attended: bool) -> bool {
        if !attended {
            self.attended.set(false);
        }

        let wait = if self.attended.get() {
            WHILE_WATCHED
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
        let attended = self
            .ctx
            .ui
            .upgrade()
            .and_then(|ui| ui.window().with_winit_window(|window| window.has_focus()))
            .unwrap_or_default();

        if self.renewal.is_due(attended) {
            self.renew();
        }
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

        assert!(!state.is_due(false));
        assert!(state.is_due(true));
    }

    #[test]
    fn coming_back_to_the_window_brings_home_up_to_date_sooner() {
        let state = asked_ago(90);

        assert!(!state.is_due(true));
        assert!(!state.is_due(false));
        assert!(state.is_due(true));

        let state = asked_ago(20);

        assert!(!state.is_due(false));
        assert!(!state.is_due(true));
    }
}
