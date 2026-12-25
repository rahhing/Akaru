use std::rc::Rc;

use slint::ComponentHandle;
use tokio::task::AbortHandle;

use super::{
    Router,
    position::{Checkpoint, RouteHistory},
};
use crate::{Ids, NavState, navigation::Page};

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

        if let Some(ui) = self.ctx.ui.upgrade()
            && matches!(self.current(), Page::Settings(_))
            && !self.came_from_settings()
            && self.settings.return_to_list(&ui)
        {
            return true;
        }

        if self.loading() && self.pending_step().is_none() {
            self.cancel_navigation();
            return true;
        }

        self.step(RouteHistory::back)
    }

    fn came_from_settings(&self) -> bool {
        matches!(self.history.borrow().previous(), Some(Page::Settings(_)))
    }

    pub(super) fn forward(&self) -> bool {
        self.step(RouteHistory::forward)
    }

    pub(super) fn stays_on(&self, page: &Page) -> bool {
        if self.current() != *page || !(self.on_discover.get() || self.active.borrow().is_some()) {
            return false;
        }

        let reloads = self
            .pending_step()
            .is_some_and(|step| step.history.current() == page);

        if self.loading() && !reloads {
            self.cancel_navigation();
        }

        true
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
    use akaru_player::keymap::Modifiers;
    use slint::{ComponentHandle, platform::Key};

    use crate::{
        NovelsData, Options,
        keys::Pressed,
        navigation::{Page, Place},
        router::{Router, Video},
        screenshot::review_shots::review_window,
    };

    fn target(router: &Router) -> Option<Page> {
        router
            .pending_step()
            .map(|step| step.history.current().clone())
    }

    #[test]
    fn back_closes_what_a_page_has_open_before_it_leaves_the_page() {
        let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
        let (_pump, ui, _context) = review_window(1280, 900);

        let session = crate::start_session(&ui, &options, Video::Headless).unwrap();
        let router = &session.router;
        let novels = ui.global::<NovelsData>();
        let back = Pressed {
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
            ..Pressed::plain(char::from(Key::LeftArrow))
        };

        router.reset(Page::Home);
        router.open(Page::Novels);
        novels.set_picker_open(true);

        assert!(router.key(&back));
        assert!(!novels.get_picker_open());
        assert_eq!(router.current(), Page::Novels);

        assert!(router.key(&back));
        assert_eq!(router.current(), Page::Home);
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
        router.context().sample.set(false);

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
    #[test]
    fn the_link_of_the_shown_page_stops_another_page_that_still_loads() {
        let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
        let (_pump, ui, _context) = review_window(1280, 900);

        let session = crate::start_session(&ui, &options, Video::Headless).unwrap();
        let router = &session.router;

        for (page, link) in [
            (Page::Discover, Place::Discover),
            (Page::Libraries, Place::Libraries),
        ] {
            router.context().sample.set(true);
            router.reset(page.clone());
            router.context().sample.set(false);
            router.rail(Place::Home.key());

            assert!(router.loading());

            router.rail(link.key());

            assert!(!router.loading());
            assert_eq!(router.current(), page);
            assert!(!router.back());
        }
    }
}
