use std::{cell::Cell, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, ModelRc, VecModel,
    platform::{Key, WindowEvent},
};

use super::{Pump, review_window};
use crate::{
    AppWindow, BackdropSpotlightData, FocusState, HomeData, HomeRail, Ids, LibraryData,
    NavigationEdge, NoticeData, PageKind, Poster, ShellLayout, Slide,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 900;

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
