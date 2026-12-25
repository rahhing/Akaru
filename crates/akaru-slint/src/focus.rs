use std::time::Duration;

use akaru_focus::{
    Boundary, Direction, Flow, Focus, Intent, Item, ItemKey, Navigator, Outcome, Row, RowId,
    Section, SectionId, Target,
};
use slint::{ComponentHandle, Timer};

use crate::{
    AppWindow, FocusState, Form, Ids, NavigationEdge, Notice, Notices, ShellLayout,
    keys::Pressed,
    navigation_look::{self, Links},
    pages::notice,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chrome {
    pub rail: SectionId,
    edge: NavigationEdge,
    pub rail_row: RowId,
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
    notice: Notice,
    roams: bool,
}

pub fn show_after_a_touch(ui: &AppWindow, pressed: &Pressed) {
    if ui.global::<Form>().get_touch() && pressed.routed().reveals_focus {
        ui.global::<FocusState>().set_visible(true);
    }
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

pub fn key_of(value: i32) -> ItemKey {
    ItemKey(u64::from(value.unsigned_abs()))
}

pub fn indexed(count: usize) -> impl Iterator<Item = Item> {
    (0..count).map(|index| Item::new(key(index)))
}

pub fn keyed(keys: impl IntoIterator<Item = i32>) -> impl Iterator<Item = Item> {
    keys.into_iter().map(|value| Item::new(key_of(value)))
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
            edge: ui.global::<ShellLayout>().get_edge(),
            rail_row: row(ids.get_rail_row()),
        }
    }

    pub fn to_content(self) -> Direction {
        match self.edge {
            NavigationEdge::Left => Direction::Right,
            NavigationEdge::Right => Direction::Left,
            NavigationEdge::Top => Direction::Down,
            NavigationEdge::Bottom => Direction::Up,
        }
    }

    fn toward_bar(self) -> Direction {
        match self.edge {
            NavigationEdge::Left => Direction::Left,
            NavigationEdge::Right => Direction::Right,
            NavigationEdge::Top => Direction::Up,
            NavigationEdge::Bottom => Direction::Down,
        }
    }

    pub fn bar(self, ui: &AppWindow, content: SectionId) -> Section {
        let keys = (navigation_look::in_use(ui).stops)(&Links::read(ui));
        let flow = match self.edge {
            NavigationEdge::Top | NavigationEdge::Bottom => Flow::Horizontal,
            NavigationEdge::Left | NavigationEdge::Right => Flow::Vertical,
        };

        bounded(Section::new(self.rail).with_row(Row::new(self.rail_row, flow, keyed(keys))))
            .on_boundary(self.to_content(), Boundary::Section(content))
    }

    pub fn content(self, section: Section) -> Section {
        bounded(section).on_boundary(self.toward_bar(), Boundary::Section(self.rail))
    }
}

fn bounded(section: Section) -> Section {
    Direction::ALL
        .into_iter()
        .fold(section, |section, direction| {
            section.on_boundary(direction, Boundary::Hold)
        })
}

impl PageFocus {
    pub fn with_chrome(ui: &AppWindow, content: SectionId, exit: Exit) -> Self {
        let chrome = Chrome::read(ui);
        let mut navigator = Navigator::new();

        navigator.set_section(chrome.bar(ui, content));

        Self {
            navigator,
            content,
            chrome: Some(chrome),
            exit,
            notice: Notice::default(),
            roams: false,
        }
    }

    pub fn roaming(ui: &AppWindow, content: SectionId, exit: Exit) -> Self {
        let mut focus = Self::with_chrome(ui, content, exit);

        focus.set_rows([Row::new(row(0), Flow::Horizontal, indexed(1))]);
        focus.roams = true;
        focus
    }

    pub fn roams(&self) -> bool {
        self.roams
    }

    pub fn is_in_content(&self) -> bool {
        self.focus()
            .is_none_or(|focus| focus.section == self.content)
    }

    pub fn leaves_toward_bar(&self, direction: Direction) -> bool {
        self.chrome
            .is_some_and(|chrome| chrome.toward_bar() == direction)
    }

    pub fn bare(content: SectionId) -> Self {
        Self {
            navigator: Navigator::new(),
            content,
            chrome: None,
            exit: Exit::ToHistory,
            notice: Notice::default(),
            roams: false,
        }
    }

    pub fn content(&self) -> SectionId {
        self.content
    }

    pub fn focus(&self) -> Option<Focus> {
        self.navigator.focus()
    }

    pub fn rows(&self) -> &[Row] {
        self.navigator
            .section(self.content)
            .map_or(&[], |section| &section.rows)
    }

    pub fn set_notice(&mut self, notice: Notice) {
        self.notice = notice;

        let rows = self.rows().to_vec();

        self.set_rows(rows);
    }

    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = Row>) -> bool {
        let mut section = rows
            .into_iter()
            .filter(|existing| existing.id != row(notice::ROW))
            .chain(notice::row(&self.notice))
            .fold(Section::new(self.content), Section::with_row);

        section = match self.chrome {
            Some(chrome) => chrome.content(section),
            None => bounded(section),
        };

        if let (Some(chrome), Exit::ToRail) = (self.chrome, self.exit) {
            section = section.on_back(chrome.rail);
        }

        self.navigator.set_section(section)
    }

    pub fn refresh_chrome(&mut self, ui: &AppWindow) {
        let Some(previous) = self.chrome else { return };
        let chrome = Chrome::read(ui);

        self.chrome = Some(chrome);
        self.navigator.set_section(chrome.bar(ui, self.content));

        if chrome.edge != previous.edge
            && let Some(section) = self.navigator.section(self.content).cloned()
        {
            self.navigator.set_section(chrome.content(section));
        }
        self.sync(ui);
    }

    pub fn prefer(&mut self, target: Target) -> bool {
        self.navigator.prefer(target)
    }

    pub fn remember_item(&mut self, row: RowId, index: usize) -> bool {
        self.navigator
            .remember(Target::item(self.content, row, key(index)))
    }

    pub fn focus_on(&mut self, target: Target) -> Option<Focus> {
        self.navigator.focus_on(target)
    }

    pub fn enter(&mut self, ui: &AppWindow, row: RowId, index: usize) {
        let item = self
            .navigator
            .remembered(self.content, row)
            .unwrap_or_else(|| key(index));

        self.navigator
            .focus_on(Target::item(self.content, row, item));
        self.sync(ui);
    }

    pub fn leave(&mut self, ui: &AppWindow, direction: Direction) {
        let outcome = self.navigator.leave(direction);

        self.settle(ui, outcome);
    }

    pub fn remember(&mut self, target: Target) -> bool {
        self.navigator.remember(target)
    }

    pub fn handle(&mut self, ui: &AppWindow, pressed: &Pressed) -> Step {
        let routed = pressed.routed();
        let state = ui.global::<FocusState>();

        if routed.begins() && self.navigator.begin(self.content) {
            state.set_visible(true);
            self.sync(ui);

            return Step::Handled;
        }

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
            Some(Intent::Activate)
                if self
                    .navigator
                    .focus()
                    .is_some_and(|focus| focus.row == row(notice::ROW)) =>
            {
                let ui = ui.as_weak();
                let act = self.notice.act;

                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.global::<Notices>().invoke_act(act);
                    }
                });
                Step::Handled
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
