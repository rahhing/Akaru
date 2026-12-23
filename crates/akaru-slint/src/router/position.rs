use std::rc::Rc;

use akaru_app::TitleKey;
use akaru_focus::Focus;
use slint::ComponentHandle;

use super::Router;
#[cfg(test)]
use crate::navigation::Page;
use crate::{AppWindow, FocusState, navigation::History, pages::Saved};

#[derive(Clone, Debug, Default)]
pub(super) struct BrowsePosition {
    pub(super) rails: std::collections::HashMap<(i32, i32), f32>,
    pub(super) focus: Option<Focus>,
    pub(super) y: f32,
    pub(super) slide: i32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Checkpoint {
    pub(super) season: Option<TitleKey>,
    pub(super) page: Saved,
    pub(super) visible: bool,
    pub(super) tab: i32,
    pub(super) position: BrowsePosition,
    pub(super) providers: std::collections::HashMap<i32, BrowsePosition>,
}

pub(super) type RouteHistory = History<Rc<Checkpoint>>;

impl Checkpoint {
    pub(super) fn switch_provider(&mut self, next: i32) {
        let target = self.providers.remove(&next).unwrap_or_default();

        self.providers
            .insert(self.tab, std::mem::replace(&mut self.position, target));
        self.tab = next;
    }
}

impl Router {
    pub(super) fn install_position(&self, ui: &AppWindow, state: Checkpoint, discover: bool) {
        let tab = state.tab;

        *self.browse.borrow_mut() = state;
        if discover {
            ui.set_tab(tab);
        }

        let memory = ui.global::<crate::BrowseMemory>();

        memory.set_revision(memory.get_revision().wrapping_add(1));
    }

    pub(super) fn restore_provider(&self, ui: &AppWindow) {
        let (focus, slide, y) = {
            let state = self.browse.borrow();
            (state.position.focus, state.position.slide, state.position.y)
        };

        if let Some(focus) = focus {
            self.discover.restore_browse_focus(ui, focus);
        }
        self.discover.restore_slide(ui, slide);
        ui.global::<crate::BrowseMemory>().set_discover_y(y);
    }

    pub(super) fn save(&self) -> Checkpoint {
        let mut state = self.browse.borrow().clone();

        if let Some(ui) = self.ctx.ui.upgrade() {
            state.visible = ui.global::<FocusState>().get_visible();
            if self.on_discover.get() {
                state.tab = ui.get_tab();
                state.position.focus = self.discover.browse_focus();
                state.position.slide = ui.get_slide_index();
                state.position.y = ui.global::<crate::BrowseMemory>().get_discover_y();
            }
        }
        if let Some(controller) = self.active.borrow().as_ref() {
            state.page = controller.save();
            state.season = controller.current_season();
        }
        state
    }
}

#[cfg(test)]
#[test]
fn history_restores_distinct_discover_providers_and_rail_offsets() {
    let mut history = RouteHistory::new(Page::Discover);
    let mut state = Checkpoint::default();

    state.position.y = -720.0;
    state.position.slide = 2;
    state.position.rails.insert((1, 2), -418.0);
    state.switch_provider(4);

    assert!(state.position.rails.is_empty());

    state.position.y = -210.0;

    let saved = Rc::new(state);

    history.push(Page::Home, saved.clone());

    let mut pending = history.clone();

    let snapshot = pending.back(Rc::default()).unwrap();

    assert!(Rc::ptr_eq(&snapshot, &saved));

    let mut restored = Rc::unwrap_or_clone(snapshot);

    assert_eq!(restored.tab, 4);
    assert_eq!(restored.position.y, -210.0);

    restored.switch_provider(0);

    assert_eq!(restored.position.y, -720.0);
    assert_eq!(restored.position.slide, 2);
    assert_eq!(restored.position.rails[&(1, 2)], -418.0);
    assert_eq!(history.back(Rc::default()).unwrap().tab, 4);

    restored.switch_provider(4);

    assert_eq!(restored.position.y, -210.0);
}
