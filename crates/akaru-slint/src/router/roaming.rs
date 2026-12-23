use std::rc::Rc;

use akaru_focus::{Intent, Key, Target};
use slint::ComponentHandle;

use super::Router;
use crate::{
    AppWindow, BookReaderData, FieldFocus, FocusState, MangaReaderData, PageKind, focus,
    keys::Pressed, navigation::Page, pages::Controller,
};

impl Router {
    pub(super) fn walks_controls(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let roams = self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|controller| controller.focus().borrow().roams());

        if roams || matches!(self.current(), Page::Player(_)) {
            return None;
        }
        if pressed.focus_key() == Key::Tab {
            if !shows_reader_bar(ui) {
                self.roam.walk(ui, pressed.modifiers.shift);
            }
            return Some(true);
        }
        if !self.roam.is_walking(ui) {
            return None;
        }

        match pressed.routed().intent? {
            Intent::Move(direction) if self.roam.step(ui, direction) => Some(true),
            Intent::Move(_) => {
                self.roam.release(ui);
                None
            }
            Intent::Back | Intent::Dismiss => {
                self.roam.release(ui);
                Some(true)
            }
            Intent::Activate => Some(false),
            Intent::Menu => None,
        }
    }

    pub(super) fn roams(
        &self,
        ui: &AppWindow,
        controller: &Rc<dyn Controller>,
        pressed: &Pressed,
    ) -> Option<bool> {
        let intent = pressed.routed().intent;
        let state = ui.global::<FocusState>();
        let on_control = self.roam.is_on_a_control(ui);
        let in_content = on_control || controller.focus().borrow().is_in_content();

        if pressed.focus_key() == Key::Tab {
            state.set_visible(true);

            if self.roam.tab(ui, pressed.modifiers.shift) {
                self.to_content(ui, controller);
            } else {
                ui.invoke_reclaim_keys();
                self.focus_bar(ui, ui.get_rail_current());
            }
            return Some(true);
        }

        match intent {
            Some(Intent::Move(direction)) if in_content => {
                state.set_visible(true);
                self.to_content(ui, controller);

                let moved = if on_control {
                    self.roam.step(ui, direction)
                } else {
                    self.roam.enter(ui, direction) || self.roam.scroll(ui, direction)
                };

                if !moved && controller.focus().borrow().leaves_toward_bar(direction) {
                    ui.invoke_reclaim_keys();
                    return None;
                }
                Some(true)
            }
            Some(Intent::Move(direction)) => {
                let step = controller.focus().borrow_mut().handle(ui, pressed);
                let entered = controller.focus().borrow().is_in_content();

                if entered {
                    self.roam.enter(ui, direction);
                }
                Some(step != focus::Step::Unhandled)
            }
            Some(Intent::Back | Intent::Dismiss) if ui.global::<FieldFocus>().get_editing() => {
                ui.invoke_reclaim_keys();
                Some(true)
            }
            Some(Intent::Back | Intent::Dismiss) if in_content => {
                if controller.back() {
                    self.roam.settle(ui);
                    return Some(true);
                }

                ui.invoke_reclaim_keys();
                None
            }
            Some(Intent::Activate) if in_content => Some(false),
            _ => None,
        }
    }

    fn to_content(&self, ui: &AppWindow, controller: &Rc<dyn Controller>) {
        let mut graph = controller.focus().borrow_mut();

        let content = graph.content();

        graph.focus_on(Target::section(content));
        graph.sync(ui);
    }
}

fn shows_reader_bar(ui: &AppWindow) -> bool {
    let manga = ui.global::<MangaReaderData>();
    let book = ui.global::<BookReaderData>();

    match ui.get_page() {
        PageKind::MangaReader if !manga.get_chrome() => manga.set_chrome(true),
        PageKind::BookReader if !book.get_chrome() => book.set_chrome(true),
        _ => return false,
    }
    true
}
