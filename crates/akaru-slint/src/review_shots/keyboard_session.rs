use std::time::Duration;

use akaru_app::SettingsTab;
use slint::{
    ComponentHandle, SharedString,
    platform::{Key, WindowEvent},
};

use super::{
    access,
    session::{in_its_own_process, load, offline_session},
    step,
};
use crate::{
    AppWindow, DownloadsData, ExtensionsData, FieldFocus, FocusState, MyListsData, PageKind,
    ShellLayout, Styles, navigation::Page, screenshot::Pump, styles::STYLES,
};

const MODULE: &str = "screenshot::review_shots::idle::keyboard";
const STEP: Duration = Duration::from_millis(100);
const CONTROLS: usize = 40;
const SHEET_STEPS: usize = 12;

fn runs_alone(test: &str) -> bool {
    in_its_own_process(&format!("{MODULE}::{test}"))
}

struct Visiting {
    pump: Pump,
    ui: AppWindow,
    session: crate::Session,
}

impl Visiting {
    fn wait(&self, length: Duration) {
        let steps = length.as_millis().div_ceil(STEP.as_millis());

        for _ in 0..steps {
            step(&self.pump, STEP);
        }
    }

    fn open(&self, page: Page, kind: PageKind) {
        self.session.router.open(page);
        load(&self.pump, || !self.session.router.loading());
        self.wait(Duration::from_secs(1));

        assert_eq!(self.ui.get_page(), kind);
    }
}

fn visit() -> Visiting {
    let (pump, ui, session) = offline_session();

    Visiting { pump, ui, session }
}

fn press(visiting: &Visiting, key: Key) {
    let text: SharedString = key.into();
    let window = visiting.ui.window();

    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    visiting.wait(Duration::from_millis(300));
}

fn has_a_ring(ui: &AppWindow) -> bool {
    access::focused_control(ui).is_some()
}

fn focused(ui: &AppWindow) -> String {
    access::focused_control(ui).unwrap_or_default()
}

#[test]
fn tab_walks_the_controls_of_every_page_and_returns_to_the_page() {
    if !runs_alone("tab_walks_the_controls_of_every_page_and_returns_to_the_page") {
        return;
    }

    let visiting = visit();

    for (page, kind) in [
        (Page::MyLists(Default::default()), PageKind::MyLists),
        (Page::Extensions(Default::default()), PageKind::Extensions),
        (Page::Schedule, PageKind::Schedule),
        (Page::Books, PageKind::Books),
    ] {
        visiting.open(page, kind);
        press(&visiting, Key::Tab);

        let first = focused(&visiting.ui);

        assert!(has_a_ring(&visiting.ui), "{kind:?}: Tab reaches nothing");

        press(&visiting, Key::Tab);

        assert_ne!(focused(&visiting.ui), first, "{kind:?}: Tab stays put");

        press(&visiting, Key::Escape);

        assert!(!has_a_ring(&visiting.ui), "{kind:?}: Escape keeps the ring");
        assert!(visiting.ui.global::<FocusState>().get_visible());
        assert_eq!(visiting.ui.get_page(), kind, "Escape left the page");
    }
}

#[test]
fn tab_reaches_every_style_in_the_settings() {
    if !runs_alone("tab_reaches_every_style_in_the_settings") {
        return;
    }

    let visiting = visit();
    let expected = STYLES.iter().map(|style| style.name).collect::<Vec<_>>();

    visiting.open(Page::Settings(SettingsTab::Appearance), PageKind::Settings);

    let reached = expected
        .iter()
        .map(|_| {
            press(&visiting, Key::Tab);
            focused(&visiting.ui)
        })
        .collect::<Vec<_>>();

    for (name, control) in expected.iter().zip(&reached) {
        assert!(control.contains(name), "{reached:?}");
    }

    press(&visiting, Key::Return);

    assert_eq!(
        visiting.ui.global::<Styles>().get_key(),
        STYLES[STYLES.len() - 1].key
    );
}

#[test]
fn arrows_reach_the_controls_of_the_tool_pages_and_the_bar() {
    if !runs_alone("arrows_reach_the_controls_of_the_tool_pages_and_the_bar") {
        return;
    }

    let visiting = visit();

    for (page, kind) in [
        (Page::Downloads(Default::default()), PageKind::Downloads),
        (Page::Accounts, PageKind::Accounts),
        (Page::Stats, PageKind::Stats),
    ] {
        visiting.open(page, kind);

        let mut reached = std::collections::BTreeSet::new();

        for _ in 0..CONTROLS {
            press(&visiting, Key::DownArrow);
            reached.insert(focused(&visiting.ui));
        }

        assert!(reached.len() > 1, "{kind:?}: {reached:?}");

        for _ in 0..CONTROLS {
            press(&visiting, Key::UpArrow);
        }

        let state = visiting.ui.global::<FocusState>();

        assert!(state.get_visible());
        assert_eq!(state.get_section(), 1, "{kind:?}: the bar is out of reach");
    }
}

#[test]
fn the_first_arrow_shows_where_a_page_begins() {
    if !runs_alone("the_first_arrow_shows_where_a_page_begins") {
        return;
    }

    let visiting = visit();

    for (page, kind) in [
        (Page::Home, PageKind::Home),
        (Page::Discover, PageKind::Discover),
        (Page::Schedule, PageKind::Schedule),
        (Page::Manga, PageKind::Manga),
        (Page::Novels, PageKind::Novels),
        (Page::MyLists(Default::default()), PageKind::MyLists),
        (Page::Books, PageKind::Books),
        (Page::Extensions(Default::default()), PageKind::Extensions),
    ] {
        visiting.ui.global::<FocusState>().set_visible(false);
        visiting.open(page, kind);
        press(&visiting, Key::DownArrow);

        let state = visiting.ui.global::<FocusState>();

        assert!(state.get_visible(), "{kind:?}: the arrow shows nothing");
        assert!(state.get_section() > 1, "{kind:?}: it begins in the bar");
        assert!(state.get_row() >= 0 && state.get_index() >= 0, "{kind:?}");
    }
}

#[test]
fn a_sheet_keeps_the_keyboard_until_it_closes() {
    if !runs_alone("a_sheet_keeps_the_keyboard_until_it_closes") {
        return;
    }

    let visiting = visit();

    visiting.open(Page::MyLists(Default::default()), PageKind::MyLists);

    let lists = visiting.ui.global::<MyListsData>();

    press(&visiting, Key::Tab);
    press(&visiting, Key::Tab);

    let before = focused(&visiting.ui);

    lists.set_filters_open(true);
    visiting.wait(Duration::from_millis(500));

    for key in [Key::Tab, Key::DownArrow] {
        for _ in 0..SHEET_STEPS {
            press(&visiting, key);

            assert!(access::focus_is_in_a_sheet(&visiting.ui), "{key:?} left it");
        }
    }

    press(&visiting, Key::Escape);
    visiting.wait(Duration::from_millis(500));

    assert!(!lists.get_filters_open());
    assert_eq!(focused(&visiting.ui), before, "focus did not return");
    assert_eq!(visiting.ui.get_page(), PageKind::MyLists);
}

#[test]
fn the_back_shortcut_works_while_tab_walks_the_controls() {
    if !runs_alone("the_back_shortcut_works_while_tab_walks_the_controls") {
        return;
    }

    let visiting = visit();

    visiting.open(Page::Schedule, PageKind::Schedule);
    visiting.open(Page::MyLists(Default::default()), PageKind::MyLists);
    press(&visiting, Key::Tab);
    press(&visiting, Key::Tab);

    let left: SharedString = Key::LeftArrow.into();

    assert!(
        visiting
            .ui
            .invoke_key(left, false, false, false, true, false)
    );

    visiting.wait(Duration::from_secs(1));

    assert_eq!(visiting.ui.get_page(), PageKind::Schedule);
}

#[test]
fn the_keyboard_survives_a_control_that_disappears() {
    if !runs_alone("the_keyboard_survives_a_control_that_disappears") {
        return;
    }

    let visiting = visit();

    visiting.open(Page::Downloads(Default::default()), PageKind::Downloads);
    press(&visiting, Key::DownArrow);
    press(&visiting, Key::DownArrow);

    let data = visiting.ui.global::<DownloadsData>();

    for tab in [1, 2, 3, 4, 0] {
        data.set_tab(tab);
        visiting.wait(Duration::from_millis(400));
        visiting.ui.global::<FocusState>().invoke_recover();
        press(&visiting, Key::DownArrow);

        assert!(
            has_a_ring(&visiting.ui),
            "the keyboard is dead on downloads tab {tab}"
        );
    }
}

#[test]
fn a_text_field_keeps_its_keys() {
    if !runs_alone("a_text_field_keeps_its_keys") {
        return;
    }

    let visiting = visit();

    visiting.open(Page::Extensions(Default::default()), PageKind::Extensions);

    let editing = || visiting.ui.global::<FieldFocus>().get_editing();

    for _ in 0..CONTROLS {
        if editing() {
            break;
        }
        press(&visiting, Key::Tab);
    }

    assert!(editing(), "no field was reached");

    for letter in ["a", "e", "d"] {
        visiting
            .ui
            .window()
            .dispatch_event(WindowEvent::KeyPressed {
                text: letter.into(),
            });
    }
    press(&visiting, Key::LeftArrow);

    assert_eq!(visiting.ui.global::<ExtensionsData>().get_search(), "aed");
    assert!(editing());

    press(&visiting, Key::Escape);

    assert!(!editing());
}

#[test]
fn tab_leaves_a_text_field_for_the_next_control() {
    if !runs_alone("tab_leaves_a_text_field_for_the_next_control") {
        return;
    }

    let visiting = visit();

    visiting.open(Page::Extensions(Default::default()), PageKind::Extensions);

    let editing = || visiting.ui.global::<FieldFocus>().get_editing();

    for _ in 0..CONTROLS {
        if editing() {
            break;
        }
        press(&visiting, Key::Tab);
    }

    let field = focused(&visiting.ui);

    press(&visiting, Key::Tab);

    assert!(!editing());
    assert!(has_a_ring(&visiting.ui), "focus was lost after {field}");
    assert_ne!(focused(&visiting.ui), field);
}

#[test]
fn a_sheet_that_disappears_at_once_gives_the_keyboard_back() {
    if !runs_alone("a_sheet_that_disappears_at_once_gives_the_keyboard_back") {
        return;
    }

    let visiting = visit();

    visiting.ui.global::<ShellLayout>().set_reduced_motion(true);
    visiting.open(Page::MyLists(Default::default()), PageKind::MyLists);

    let lists = visiting.ui.global::<MyListsData>();

    press(&visiting, Key::Tab);
    press(&visiting, Key::Tab);

    let before = focused(&visiting.ui);

    lists.set_filters_open(true);
    visiting.wait(Duration::from_millis(300));
    press(&visiting, Key::Tab);
    press(&visiting, Key::Escape);

    assert!(!lists.get_filters_open());
    assert_eq!(focused(&visiting.ui), before);
    assert_eq!(visiting.ui.global::<FocusState>().get_sheets(), 0);
}
