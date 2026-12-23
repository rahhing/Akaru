use std::rc::Rc;

use akaru_focus::{Direction, Focus, Intent};
use slint::ComponentHandle;

use super::Router;
use crate::{
    AppWindow, FieldFocus, FocusState, Ids, NavState, Navigation, NavigationEdge, ProfilesData,
    SearchData, ShellLayout, SpotlightData,
    focus::{self, Chrome},
    keys::Pressed,
    navigation::Page,
    navigation_look::{self, Links},
    pages::Controller,
    shortcuts::GlobalAction,
};

impl Router {
    pub(super) fn key(&self, pressed: &Pressed) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };

        let nav = ui.global::<NavState>();
        let state = ui.global::<FocusState>();
        let ids = ui.global::<Ids>();
        let intent = pressed.routed().intent;

        if nav.get_more_open() {
            if self.settings.global(pressed) == Some(GlobalAction::HistoryBack) {
                nav.set_more_open(false);
            } else if let Some(key) = more_key(&ui, intent) {
                self.rail(key);
                return true;
            }
            if !nav.get_more_open() {
                state.set_visible(true);
                self.focus_bar(&ui, ids.get_more());
            }
            return true;
        }

        if ui.global::<ProfilesData>().get_menu_open()
            && matches!(intent, Some(Intent::Back | Intent::Dismiss))
        {
            ui.global::<ProfilesData>().set_menu_open(false);
            state.set_visible(true);
            self.focus_bar(&ui, ids.get_avatar());
            return true;
        }

        if ui.get_chrome()
            && state.get_visible()
            && state.get_section() == ids.get_rail()
            && state.get_item() == ids.get_more()
            && intent == Some(Intent::Move(Chrome::read(&ui).to_content()))
        {
            open_more(&ui);
            return true;
        }

        let speech = ui.global::<crate::TtsData>();

        if speech.get_panel() != crate::TtsPanel::Closed {
            if !pressed.repeat
                && matches!(
                    pressed.routed().intent,
                    Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
                )
            {
                speech.invoke_dismiss();
            }
            return true;
        }

        if crate::rewatch::key(&ui, pressed) {
            return true;
        }

        let failure = ui.global::<crate::PlaybackFailure>();

        if failure.get_visible() {
            use akaru_focus::Intent;

            if !pressed.repeat {
                match pressed.routed().intent {
                    Some(Intent::Back | Intent::Dismiss) => failure.invoke_dismiss(),
                    Some(Intent::Activate)
                        if failure.get_choose_source() || !failure.get_alternative().is_empty() =>
                    {
                        failure.invoke_retry()
                    }
                    Some(Intent::Activate) => failure.invoke_dismiss(),
                    _ => {}
                }
            }
            return true;
        }

        let notices = ui.global::<crate::NoticeData>();
        let m = pressed.modifiers;

        if ui.get_chrome()
            && !pressed.repeat
            && m.alt
            && !m.control
            && !m.shift
            && !m.meta
            && pressed.text.eq_ignore_ascii_case("n")
        {
            self.ctx.notices.toggle();
            return true;
        }
        if notices.get_open()
            && matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss),
            )
        {
            return self.ctx.notices.close();
        }

        if ui.global::<crate::LinkData>().get_open() {
            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.link.close();
        }
        if ui.global::<crate::LinkData>().get_chat_open() && ui.global::<FieldFocus>().get_editing()
        {
            return false;
        }
        if self.metadata.open() {
            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.metadata.close();
        }

        let global = self.settings.global(pressed);
        let spotlight_open = ui.global::<SpotlightData>().get_open();

        if self.handle_spotlight_shortcut(&ui, pressed, global, spotlight_open) {
            return true;
        }

        if spotlight_open {
            return self.spotlight.key(&ui, pressed);
        }

        if let Some(handled) = self.music.key(pressed) {
            return handled;
        }

        if matches!(
            pressed.routed().intent,
            Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
        ) && self.seerr.close()
        {
            return true;
        }

        if let Some(controller) = self.active.borrow().clone()
            && matches!(self.current(), Page::Settings(_))
            && let Some(handled) = controller.key(&ui, pressed)
        {
            return handled;
        }

        let editing = ui.global::<FieldFocus>().get_editing();

        match self.settings.global(pressed) {
            Some(GlobalAction::HistoryBack) if !editing => return self.back(),
            Some(GlobalAction::HistoryForward) if !editing => return self.forward(),
            _ => {}
        }

        if self.on_discover.get() {
            if self.discover.handle_key(&pressed.text, pressed.repeat) {
                return true;
            }

            return matches!(
                pressed.routed().intent,
                Some(akaru_focus::Intent::Back | akaru_focus::Intent::Dismiss)
            ) && self.back();
        }

        let Some(controller) = self.active.borrow().clone() else {
            return false;
        };

        if let Some(handled) = controller.key(&ui, pressed) {
            return handled;
        }

        let step = controller.focus().borrow_mut().handle(&ui, pressed);
        let handled = match step {
            focus::Step::Handled => true,
            focus::Step::Activate(focus) => self.activate(&ui, &controller, focus),
            focus::Step::Back => controller.back() || self.back(),
            focus::Step::Menu | focus::Step::Unhandled => false,
        };

        if step != focus::Step::Unhandled {
            self.settle_field(&ui, &controller);
        }
        handled
    }

    fn advanced_search(&self, ui: &AppWindow, current: &Page) {
        if matches!(current, Page::Search { .. }) {
            let data = ui.global::<SearchData>();

            self.spotlight.close();
            data.invoke_advance(!data.get_advanced());
        } else {
            self.spotlight.close();
            self.open(Page::Search {
                conditions: Box::default(),
                advanced: true,
            });
        }
    }

    pub(super) fn handle_spotlight_shortcut(
        &self,
        ui: &AppWindow,
        pressed: &Pressed,
        global: Option<GlobalAction>,
        open: bool,
    ) -> bool {
        let current = self.current();
        let editing = ui.global::<FieldFocus>().get_editing();
        let modified = pressed.modifiers.control || pressed.modifiers.alt || pressed.modifiers.meta;

        if (editing && !modified)
            || matches!(current, Page::Profiles | Page::Onboarding | Page::SignIn)
            || (matches!(current, Page::Settings(_))
                && ui.global::<crate::SettingsData>().get_recording() != "")
        {
            return false;
        }

        let search = match global {
            Some(GlobalAction::AdvancedSearch) if !matches!(current, Page::Player(_)) => {
                if !pressed.repeat {
                    self.advanced_search(ui, &current);
                }
                return true;
            }
            Some(GlobalAction::SpotlightSearch)
                if !open && matches!(current, Page::Search { .. }) =>
            {
                let data = ui.global::<SearchData>();

                data.set_refocus(data.get_refocus() + 1);
                return true;
            }
            Some(GlobalAction::Spotlight) => false,
            Some(GlobalAction::SpotlightAlternate) if !matches!(current, Page::Player(_)) => false,
            Some(GlobalAction::SpotlightSearch) if !matches!(current, Page::Player(_)) => true,
            _ => return false,
        };

        if !pressed.repeat && (!search || !open) {
            self.spotlight.toggle(ui, current, search);
        }

        true
    }

    fn settle_field(&self, ui: &AppWindow, controller: &Rc<dyn Controller>) {
        let editing = ui.global::<FieldFocus>().get_editing();
        let on_field = controller
            .focus()
            .borrow()
            .focus()
            .is_some_and(|focus| controller.field(focus))
            && ui.global::<FocusState>().get_visible();

        if editing && !on_field {
            ui.invoke_reclaim_keys();
        }
    }

    fn activate(&self, ui: &AppWindow, controller: &Rc<dyn Controller>, focus: Focus) -> bool {
        if focus.section == self.chrome.rail {
            self.rail(focus::item_value(focus));
            return true;
        }

        controller.activate(ui, focus)
    }
}

fn more_keys(ui: &AppWindow) -> Vec<i32> {
    (navigation_look::in_use(ui).menu)(&Links::read(ui))
}

pub(super) fn open_more(ui: &AppWindow) {
    let nav = ui.global::<NavState>();
    let keys = more_keys(ui);
    let entry = if ui.global::<ShellLayout>().get_edge() == NavigationEdge::Bottom {
        keys.last()
    } else {
        keys.first()
    };
    if let Some(key) = entry {
        nav.set_more_focus(*key);
        nav.set_more_open(true);
    }
}

fn more_key(ui: &AppWindow, intent: Option<Intent>) -> Option<i32> {
    let nav = ui.global::<NavState>();
    let keys = more_keys(ui);

    let index = keys.iter().position(|&key| key == nav.get_more_focus());
    let covers_the_window = ui.global::<Navigation>().get_own_menu();
    let bottom = ui.global::<ShellLayout>().get_edge() == NavigationEdge::Bottom;

    match intent {
        Some(Intent::Activate) => {
            if let Some(index) = index {
                nav.set_more_open(false);
                return Some(keys[index]);
            }
            open_more(ui);
        }
        Some(Intent::Move(Direction::Up | Direction::Down)) => {
            let down = intent == Some(Intent::Move(Direction::Down));
            let next = match index {
                None if down => Some(0),
                None => keys.len().checked_sub(1),
                Some(i) if down => Some(i + 1),
                Some(i) => i.checked_sub(1),
            };
            if let Some(key) = next.and_then(|index| keys.get(index)) {
                nav.set_more_focus(*key);
            } else if down == bottom && !covers_the_window {
                nav.set_more_open(false);
            }
        }
        Some(Intent::Move(direction)) if covers_the_window => {
            let aside_from = ui.global::<Navigation>().get_aside_from();
            let next = index
                .and_then(|index| navigation_look::beside(&keys, index, aside_from, direction));

            if let Some(next) = next {
                nav.set_more_focus(keys[next]);
            }
        }
        Some(Intent::Move(_) | Intent::Back | Intent::Dismiss | Intent::Menu) => {
            nav.set_more_open(false)
        }
        None => {}
    }
    None
}
