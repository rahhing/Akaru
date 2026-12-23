use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Pump, review_window};
use crate::{
    AppWindow, BackdropSpotlightData, FocusState, HomeData, HomeRail, Ids, PageKind, Slide,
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
