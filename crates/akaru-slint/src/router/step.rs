use std::rc::Rc;

use slint::ComponentHandle;
use tokio::task::AbortHandle;

use super::{
    Router,
    position::{Checkpoint, RouteHistory},
};
use crate::{Ids, NavState};

type Direction = fn(&mut RouteHistory, Rc<Checkpoint>) -> Option<Rc<Checkpoint>>;

#[derive(Clone)]
pub(super) struct Step {
    pub(super) history: RouteHistory,
    pub(super) saved: Rc<Checkpoint>,
}

pub(super) struct Pending {
    pub(super) task: AbortHandle,
    pub(super) step: Option<Step>,
}

impl Router {
    pub fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<NavState>().get_more_open()
        {
            ui.global::<NavState>().set_more_open(false);
            self.focus_bar(&ui, ui.global::<Ids>().get_more());
            return true;
        }

        if self.loading() && self.pending_step().is_none() {
            self.cancel_navigation();
            return true;
        }

        self.step(RouteHistory::back)
    }

    pub(super) fn forward(&self) -> bool {
        self.step(RouteHistory::forward)
    }

    fn pending_step(&self) -> Option<Step> {
        self.pending
            .borrow()
            .as_ref()
            .and_then(|pending| pending.step.clone())
    }

    fn step(&self, direction: Direction) -> bool {
        let Step { mut history, saved } = self.pending_step().unwrap_or_else(|| {
            let mut history = self.history.borrow().clone();

            self.checkpoint_search(&mut history);

            Step {
                history,
                saved: Rc::new(self.save()),
            }
        });

        let Some(restored) = direction(&mut history, saved) else {
            return self.loading();
        };

        if self.loading() && history.depth() == self.history.borrow().depth() {
            self.cancel_navigation();
        } else {
            self.navigate(history, Some(Rc::unwrap_or_clone(restored)));
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Options,
        navigation::Page,
        router::{Router, Video},
        screenshot::review_shots::review_window,
    };

    fn target(router: &Router) -> Option<Page> {
        router
            .pending_step()
            .map(|step| step.history.current().clone())
    }

    #[test]
    fn quick_steps_go_on_from_the_page_that_still_loads() {
        let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
        let (_pump, ui, _context) = review_window(1280, 900);

        let session = crate::start_session(&ui, &options, Video::Headless).unwrap();
        let router = &session.router;
        let downloads = Page::Downloads(Default::default());

        router.reset(Page::Home);
        router.open(Page::Libraries);
        router.open(downloads.clone());
        router.context().offline.set(false);

        assert!(router.back());
        assert_eq!(target(router), Some(Page::Libraries));

        assert!(router.back());
        assert_eq!(target(router), Some(Page::Home));

        assert!(router.back());
        assert_eq!(target(router), Some(Page::Home));

        assert!(router.forward());
        assert_eq!(target(router), Some(Page::Libraries));

        assert!(router.forward());
        assert!(!router.loading());
        assert_eq!(router.current(), downloads);
    }
}
