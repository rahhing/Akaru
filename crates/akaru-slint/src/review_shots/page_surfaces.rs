use std::{cell::Cell, rc::Rc, time::Duration};

use slint::ComponentHandle;

use super::{
    Pump,
    find::{click, labelled, middle},
    review_window,
};
use crate::{MangaReaderData, PageKind};

const FRAME: Duration = Duration::from_millis(16);
const SHEET_CONTROLS: usize = 14;

fn frames(pump: &Pump, count: usize) {
    for _ in 0..count {
        pump.clock.set(pump.clock.get() + FRAME);
        pump.step();
    }
}

#[test]
fn manga_page_bar_stays_when_the_bottom_bar_is_hidden() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MangaReaderData>();
    let sought = Rc::new(Cell::new(-1));
    let target = sought.clone();

    data.on_seek(move |page| target.set(page));
    data.set_page_count(8);
    data.set_progress_bar(true);
    data.set_chrome(true);
    ui.set_page(PageKind::MangaReader);
    frames(&pump, 10);

    let above_the_bar = labelled(&ui, "Page 3");

    assert_eq!(above_the_bar.origin.y + above_the_bar.size.height, 852.0);

    data.set_chrome(false);
    frames(&pump, 10);

    let at_the_edge = labelled(&ui, "Page 3");

    assert_eq!(at_the_edge.origin.y + at_the_edge.size.height, 900.0);

    click(&pump, &ui, middle(at_the_edge));

    assert_eq!(sought.get(), 2);
    assert!(!data.get_chrome());
}
