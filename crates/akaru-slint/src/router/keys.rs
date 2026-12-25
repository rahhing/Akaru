use std::rc::Rc;

use akaru_focus::{Direction, Focus, Intent, Key};
use akaru_player::keymap::Modifiers;
use slint::ComponentHandle;

use super::Router;
use crate::{
    AppWindow, FieldFocus, FocusState, Form, Ids, LinkData, NavState, Navigation, NavigationEdge,
    NoticeData, PlaybackFailure, ProfilesData, SearchData, ShellLayout, SpotlightData, TtsData,
    TtsPanel,
    focus::{self, Chrome},
    keys::Pressed,
    mobile_data,
    navigation::Page,
    navigation_look::{self, Links},
    pages::Controller,
    rewatch,
    shortcuts::GlobalAction,
};

type Layer = fn(&Router, &AppWindow, &Pressed) -> Option<bool>;

const LAYERS: [Layer; 10] = [
    Router::more_menu_key,
    Router::profile_menu_key,
    Router::open_more_key,
    Router::read_aloud_key,
    Router::mobile_data_key,
    Router::rewatch_key,
    Router::playback_failure_key,
    Router::notices_key,
    Router::link_key,
    Router::metadata_key,
];

impl Router {
    pub(super) fn key(&self, pressed: &Pressed) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };

        if let Some(handled) = LAYERS.iter().find_map(|layer| layer(self, &ui, pressed)) {
            return handled;
        }

        let global = self.settings.global(pressed);
        let spotlight_open = ui.global::<SpotlightData>().get_open();

        if self.handle_spotlight_shortcut(&ui, pressed, global, spotlight_open) {
            return true;
        }

        if spotlight_open {
            return self.spotlight.key(&ui, pressed);
        }

        if self.roam.keeps_from_the_page(&ui, pressed) {
            return false;
        }

        if let Some(handled) = self.music.key(pressed) {
            return handled;
        }

        if closes(pressed) && self.seerr.close() {
            return true;
        }

        let through_history = matches!(
            self.settings.global(pressed),
            Some(GlobalAction::HistoryBack | GlobalAction::HistoryForward)
        );

        if !through_history && let Some(handled) = self.walks_controls(&ui, pressed) {
            return handled;
        }

        if let Some(controller) = self.active.borrow().clone()
            && matches!(self.current(), Page::Settings(_))
            && let Some(handled) = controller.key(&ui, pressed)
        {
            return handled;
        }

        let editing = ui.global::<FieldFocus>().get_editing() && pressed.mouse_history().is_none();

        match self.settings.global(pressed) {
            Some(GlobalAction::HistoryBack) if !editing => return self.page_back() || self.back(),
            Some(GlobalAction::HistoryForward) if !editing => return self.forward(),
            _ => {}
        }

        if self.on_discover.get() {
            if self.discover.handle_key(&pressed.text, pressed.repeat) {
                return true;
            }

            return closes(pressed) && self.back();
        }

        let Some(controller) = self.active.borrow().clone() else {
            return false;
        };

        if let Some(handled) = controller.key(&ui, pressed) {
            return handled;
        }

        if controller.focus().borrow().roams()
            && let Some(handled) = self.roams(&ui, &controller, pressed)
        {
            return handled;
        }

        if by_finger(&ui) && closes(pressed) {
            return controller.back() || self.back();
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

    fn page_back(&self) -> bool {
        let controller = self.active.borrow().clone();

        !self.loading() && controller.is_some_and(|controller| controller.back())
    }

    fn more_menu_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let nav = ui.global::<NavState>();

        if !nav.get_more_open() {
            return None;
        }

        if self.settings.global(pressed) == Some(GlobalAction::HistoryBack) {
            nav.set_more_open(false);
        } else if let Some(key) = more_key(ui, pressed.routed().intent) {
            self.rail(key);
            return Some(true);
        }
        if !nav.get_more_open() {
            self.return_to_bar(ui, ui.global::<Ids>().get_more());
        }

        Some(true)
    }

    fn profile_menu_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let profiles = ui.global::<ProfilesData>();

        if !profiles.get_menu_open() || !closes(pressed) {
            return None;
        }

        profiles.set_menu_open(false);
        self.return_to_bar(ui, ui.global::<Ids>().get_avatar());

        Some(true)
    }

    fn return_to_bar(&self, ui: &AppWindow, key: i32) {
        if by_finger(ui) {
            return;
        }

        ui.global::<FocusState>().set_visible(true);
        self.focus_bar(ui, key);
    }

    fn open_more_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let state = ui.global::<FocusState>();
        let ids = ui.global::<Ids>();

        let on_more = ui.get_chrome()
            && !ui.global::<SpotlightData>().get_open()
            && state.get_visible()
            && state.get_section() == ids.get_rail()
            && state.get_item() == ids.get_more();

        if !on_more || pressed.routed().intent != Some(Intent::Move(Chrome::read(ui).to_content()))
        {
            return None;
        }

        open_more(ui);

        Some(true)
    }

    fn read_aloud_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let speech = ui.global::<TtsData>();

        if speech.get_panel() == TtsPanel::Closed {
            return None;
        }

        if !pressed.repeat && closes(pressed) {
            speech.invoke_dismiss();
        }

        Some(!tabs(pressed))
    }

    fn mobile_data_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        mobile_data::key(ui, pressed).then_some(true)
    }

    fn rewatch_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        rewatch::key(ui, pressed).then_some(true)
    }

    fn playback_failure_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let failure = ui.global::<PlaybackFailure>();

        if !failure.get_visible() {
            return None;
        }

        if !pressed.repeat {
            let offers_another =
                failure.get_choose_source() || !failure.get_alternative().is_empty();

            match pressed.routed().intent {
                Some(Intent::Activate) if offers_another => failure.invoke_retry(),
                Some(Intent::Activate) if failure.get_can_try_again() => failure.invoke_try_again(),
                Some(Intent::Back | Intent::Dismiss | Intent::Activate) => failure.invoke_dismiss(),
                _ => {}
            }
        }

        Some(!tabs(pressed))
    }

    fn notices_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let only_alt = Modifiers {
            alt: true,
            ..Default::default()
        };

        if ui.get_chrome()
            && !pressed.repeat
            && pressed.modifiers == only_alt
            && pressed.text.eq_ignore_ascii_case("n")
        {
            self.ctx.notices.toggle();
            return Some(true);
        }

        (ui.global::<NoticeData>().get_open() && closes(pressed)).then(|| self.ctx.notices.close())
    }

    fn link_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let link = ui.global::<LinkData>();

        if link.get_open() {
            return Some(closes(pressed) && self.link.close());
        }

        (link.get_chat_open() && ui.global::<FieldFocus>().get_editing()).then_some(false)
    }

    fn metadata_key(&self, _: &AppWindow, pressed: &Pressed) -> Option<bool> {
        self.metadata
            .open()
            .then(|| closes(pressed) && self.metadata.close())
    }

    fn advanced_search(&self, ui: &AppWindow, current: &Page) {
        if self.spotlight.advance() {
            return;
        }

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

fn tabs(pressed: &Pressed) -> bool {
    pressed.focus_key() == Key::Tab
}

fn by_finger(ui: &AppWindow) -> bool {
    ui.global::<Form>().get_touch() && !ui.global::<FocusState>().get_visible()
}

fn closes(pressed: &Pressed) -> bool {
    matches!(
        pressed.routed().intent,
        Some(Intent::Back | Intent::Dismiss)
    )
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
