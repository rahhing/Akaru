use std::{cell::Cell, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, VecModel,
    platform::{Key, WindowEvent},
};

use super::{
    Pump,
    find::{all_labelled, click, labelled, middle},
    review_window,
};
use crate::{
    AppWindow, BackdropSpotlightData, FocusState, HomeData, HomeRail, Ids, LibraryData, Motion,
    NavState, NavigationEdge, NavigationLabels, NoticeData, PageKind, Poster, ShellLayout, Slide,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 900;

fn hover(pump: &Pump, ui: &AppWindow, position: LogicalPosition) {
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    pump.step();
}

fn rest(pump: &Pump) {
    for _ in 0..4 {
        pump.clock.set(pump.clock.get() + Duration::from_secs(1));
        pump.step();
    }
}

fn point_at(ui: &AppWindow, section: i32, row: i32) {
    let focus = ui.global::<FocusState>();

    focus.set_section(section);
    focus.set_row(row);
    focus.set_item(0);
    focus.set_index(0);
    focus.set_visible(true);
}

fn shelf(row: i32, title: &str) -> HomeRail {
    HomeRail {
        row,
        title: title.into(),
        empty: "Nothing here yet.".into(),
        ..Default::default()
    }
}

#[test]
fn a_focused_hero_stays_in_view_while_a_shelf_has_nothing_to_focus() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let home = ui.global::<HomeData>();
    let mut shelves: Vec<_> = (1..12).map(|row| shelf(row, "Movies")).collect();

    shelves.push(shelf(0, "Next Up"));
    ui.global::<BackdropSpotlightData>().set_item(Slide {
        id: 1,
        title: "Glass Harbor".into(),
        ..Default::default()
    });
    home.set_managed_layout(true);
    home.set_rails(ModelRc::new(VecModel::from(shelves)));
    ui.set_page(PageKind::Home);
    rest(&pump);
    home.set_scroll(-120.0);
    rest(&pump);
    point_at(&ui, ui.global::<Ids>().get_home(), home.get_feature_row());
    rest(&pump);

    assert_eq!(home.get_scroll(), 0.0);
}

#[test]
fn moving_up_into_the_top_bar_brings_back_the_top_of_the_page() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let ids = ui.global::<Ids>();
    let library = ui.global::<LibraryData>();

    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    library.set_posters(ModelRc::new(VecModel::from(
        (0..90)
            .map(|id| Poster {
                id,
                title: "Glass Harbor".into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_page(PageKind::Library);
    rest(&pump);
    library.set_scroll(-200.0);
    rest(&pump);

    assert_eq!(library.get_scroll(), -200.0);

    point_at(&ui, ids.get_rail(), ids.get_rail_row());
    rest(&pump);

    assert_eq!(library.get_scroll(), 0.0);
}

#[test]
fn the_notification_shortcut_reaches_the_app_while_the_panel_is_open() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let notices = ui.global::<NoticeData>();
    let calls = Rc::new(Cell::new(0));
    let page_keys = Rc::new(Cell::new(0));

    ui.on_key({
        let calls = calls.clone();
        let page_keys = page_keys.clone();

        move |text, _, _, _, alt, _| {
            if alt && text == "n" {
                calls.set(calls.get() + 1);
            } else if text != slint::SharedString::from(Key::Alt) {
                page_keys.set(page_keys.get() + 1);
            }
            true
        }
    });
    ui.set_page(PageKind::Home);
    rest(&pump);
    notices.set_open(true);
    rest(&pump);

    for text in [Key::Alt.into(), "n".into()] {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text });
    }
    for text in ["n".into(), Key::Alt.into()] {
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });

    assert_eq!(calls.get(), 1);
    assert_eq!(page_keys.get(), 0);
}

#[test]
fn a_side_bar_closes_after_a_count_changes_under_the_pointer() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let layout = ui.global::<ShellLayout>();
    let bar = ui.global::<NavState>();
    let away = LogicalPosition::new(700.0, 450.0);

    layout.set_edge(NavigationEdge::Left);
    layout.set_navigation_labels(NavigationLabels::OnHover);
    ui.set_page(PageKind::Home);
    rest(&pump);

    let closed = labelled(&ui, "Downloads");

    hover(&pump, &ui, middle(closed));
    rest(&pump);

    assert!(labelled(&ui, "Downloads").width() > closed.width() + 40.0);

    bar.set_downloads(3);
    rest(&pump);
    hover(&pump, &ui, away);
    rest(&pump);

    assert_eq!(labelled(&ui, "Downloads").width(), closed.width());
}

#[test]
fn a_page_on_its_way_out_does_not_open_its_cards() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let home = ui.global::<HomeData>();
    let opened = Rc::new(Cell::new(0));

    home.on_open_title({
        let opened = opened.clone();

        move |_| opened.set(opened.get() + 1)
    });
    home.set_managed_layout(true);
    home.set_rails(ModelRc::new(VecModel::from(vec![HomeRail {
        posters: ModelRc::new(VecModel::from(vec![Poster {
            id: 7,
            title: "Glass Harbor".into(),
            ..Default::default()
        }])),
        ..shelf(2, "Movies")
    }])));
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Home);
    rest(&pump);

    let card = middle(labelled(&ui, "Glass Harbor"));

    click(&pump, &ui, card);

    assert_eq!(opened.get(), 1);

    ui.set_page(PageKind::Schedule);
    pump.step();

    assert!(!all_labelled(&ui, "Glass Harbor").is_empty());

    click(&pump, &ui, card);

    assert_eq!(opened.get(), 1);
}
