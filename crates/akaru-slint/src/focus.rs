use akaru_focus::{
    Boundary, Direction, Focus, Intent, Item, ItemKey, Navigator, Outcome, Row, RowId, Section,
    SectionId, Target,
};
use slint::{ComponentHandle, Model};

use crate::{AppWindow, FocusState, Ids, keys::Pressed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    pub rail: SectionId,
    pub top: SectionId,
    pub rail_row: RowId,
    pub menu_row: RowId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Handled,
    Activate(Focus),
    Back,
    Menu,
    Unhandled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    ToRail,
    ToHistory,
}

pub struct PageFocus {
    navigator: Navigator,
    content: SectionId,
    chrome: Option<Chrome>,
    exit: Exit,
}

pub fn section(id: i32) -> SectionId {
    SectionId(id.unsigned_abs())
}

pub fn row(id: i32) -> RowId {
    RowId(u64::from(id.unsigned_abs()))
}

pub fn key(index: usize) -> ItemKey {
    ItemKey(index as u64)
}

pub fn indexed(count: usize) -> impl Iterator<Item = Item> {
    (0..count).map(|index| Item::new(key(index)))
}

pub fn keyed(keys: impl IntoIterator<Item = i32>) -> impl Iterator<Item = Item> {
    keys.into_iter()
        .map(|value| Item::new(ItemKey(u64::from(value.unsigned_abs()))))
}

pub fn item_index(focus: Focus) -> usize {
    usize::try_from(focus.item.0).unwrap_or(usize::MAX)
}

pub fn item_value(focus: Focus) -> i32 {
    i32::try_from(focus.item.0).unwrap_or(-1)
}

impl Chrome {
    pub fn read(ui: &AppWindow) -> Self {
        let ids = ui.global::<Ids>();

        Self {
            rail: section(ids.get_rail()),
            top: section(ids.get_top()),
            rail_row: row(ids.get_rail_row()),
            menu_row: row(ids.get_menu_row()),
        }
    }
}

impl PageFocus {
    pub fn with_chrome(ui: &AppWindow, content: SectionId, exit: Exit) -> Self {
        let chrome = Chrome::read(ui);
        let rail_keys: Vec<Item> = keyed(
            ui.get_rail_top()
                .iter()
                .chain(ui.get_rail_bottom().iter())
                .filter(|item| !item.hidden)
                .map(|item| item.key),
        )
        .collect();
        let mut navigator = Navigator::new();

        navigator.set_section(
            Section::new(chrome.rail)
                .with_row(Row::new(
                    chrome.rail_row,
                    akaru_focus::Flow::Vertical,
                    rail_keys,
                ))
                .on_boundary(Direction::Right, Boundary::Section(content))
                .on_boundary(Direction::Up, Boundary::Hold)
                .on_boundary(Direction::Down, Boundary::Hold),
        );
        navigator.set_section(
            Section::new(chrome.top)
                .with_row(Row::new(
                    chrome.menu_row,
                    akaru_focus::Flow::Horizontal,
                    ui.get_menu()
                        .iter()
                        .enumerate()
                        .filter(|(_, label)| !label.is_empty())
                        .map(|(index, _)| Item::new(ItemKey(index as u64))),
                ))
                .on_boundary(Direction::Down, Boundary::Section(content))
                .on_boundary(Direction::Left, Boundary::Section(chrome.rail))
                .on_boundary(Direction::Up, Boundary::Hold)
                .on_boundary(Direction::Right, Boundary::Hold)
                .on_back(chrome.rail),
        );

        Self {
            navigator,
            content,
            chrome: Some(chrome),
            exit,
        }
    }

    pub fn bare(content: SectionId) -> Self {
        Self {
            navigator: Navigator::new(),
            content,
            chrome: None,
            exit: Exit::ToHistory,
        }
    }

    pub fn content(&self) -> SectionId {
        self.content
    }

    pub fn focus(&self) -> Option<Focus> {
        self.navigator.focus()
    }

    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = Row>) -> bool {
        let mut section = rows
            .into_iter()
            .fold(Section::new(self.content), Section::with_row);

        section = match self.chrome {
            Some(chrome) => section
                .on_boundary(Direction::Up, Boundary::Section(chrome.top))
                .on_boundary(Direction::Left, Boundary::Section(chrome.rail))
                .on_boundary(Direction::Right, Boundary::Hold)
                .on_boundary(Direction::Down, Boundary::Hold),
            None => section
                .on_boundary(Direction::Up, Boundary::Hold)
                .on_boundary(Direction::Left, Boundary::Hold)
                .on_boundary(Direction::Right, Boundary::Hold)
                .on_boundary(Direction::Down, Boundary::Hold),
        };

        if let (Some(chrome), Exit::ToRail) = (self.chrome, self.exit) {
            section = section.on_back(chrome.rail);
        }

        self.navigator.set_section(section)
    }

    pub fn prefer(&mut self, target: Target) -> bool {
        self.navigator.prefer(target)
    }

    pub fn focus_on(&mut self, target: Target) -> Option<Focus> {
        self.navigator.focus_on(target)
    }

    pub fn handle(&mut self, ui: &AppWindow, pressed: &Pressed) -> Step {
        let routed = pressed.routed();
        let state = ui.global::<FocusState>();
        let has_focus = self.navigator.focus().is_some();

        if routed.reveals_focus && !state.get_visible() && has_focus {
            state.set_visible(true);
            self.sync(ui);

            if matches!(routed.intent, Some(Intent::Move(_)) | None) {
                return Step::Handled;
            }
        }

        match routed.intent {
            Some(Intent::Move(direction)) => {
                let outcome = self.navigator.navigate(direction);

                self.settle(ui, outcome)
            }
            Some(Intent::Activate) => self
                .navigator
                .focus()
                .map_or(Step::Unhandled, Step::Activate),
            Some(Intent::Back | Intent::Dismiss) => {
                let outcome = self.navigator.back();

                match self.settle(ui, outcome) {
                    Step::Unhandled => Step::Back,
                    step => step,
                }
            }
            Some(Intent::Menu) => Step::Menu,
            None => Step::Unhandled,
        }
    }

    fn settle(&self, ui: &AppWindow, outcome: Outcome) -> Step {
        match outcome {
            Outcome::Moved(_) => {
                self.sync(ui);
                Step::Handled
            }
            Outcome::Held => Step::Handled,
            Outcome::Unhandled => Step::Unhandled,
        }
    }

    pub fn sync(&self, ui: &AppWindow) {
        let state = ui.global::<FocusState>();

        match self.navigator.focus() {
            Some(focus) => {
                state.set_section(i32::try_from(focus.section.0).unwrap_or(-1));
                state.set_row(i32::try_from(focus.row.0).unwrap_or(-1));
                state.set_item(i32::try_from(focus.item.0).unwrap_or(-1));
                state.set_index(
                    self.navigator
                        .focus_index()
                        .and_then(|index| i32::try_from(index).ok())
                        .unwrap_or(-1),
                );
            }
            None => {
                state.set_section(-1);
                state.set_row(-1);
                state.set_item(-1);
                state.set_index(-1);
            }
        }
    }
}
