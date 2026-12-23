use std::{cell::Cell, rc::Rc, time::Duration};

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    Pump,
    find::{all_labelled, click, labelled, middle},
    music_card, music_cards, review_window,
};
use crate::{
    AppWindow, MangaReaderData, Motion, MusicData, PageKind, SeerrData, SeerrRequestRow,
    SettingsData, SettingsPanel,
};

const FRAME: Duration = Duration::from_millis(16);
const SHEET_CONTROLS: usize = 14;

fn frames(pump: &Pump, count: usize) {
    for _ in 0..count {
        pump.clock.set(pump.clock.get() + FRAME);
        pump.step();
    }
}

fn play_music(pump: &Pump, ui: &AppWindow) {
    let data = ui.global::<MusicData>();
    let songs = ["First", "Second", "Third"].map(|title| music_card(title, "", 1));

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Music);
    data.set_queue(music_cards(&songs));
    data.set_current(songs[0].clone());
    data.set_visible(true);
    data.set_expanded(true);
    frames(pump, 90);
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

#[test]
fn closing_music_player_takes_no_clicks() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();

    data.on_control(move |_| count.set(count.get() + 1));
    play_music(&pump, &ui);

    let stop = middle(labelled(&ui, "Stop"));

    click(&pump, &ui, stop);

    assert_eq!(calls.get(), 1);

    data.set_expanded(false);
    frames(&pump, 1);
    click(&pump, &ui, stop);

    assert_eq!(calls.get(), 1);
}

#[test]
fn stopped_mini_player_cannot_open_the_full_player() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();

    play_music(&pump, &ui);
    data.set_expanded(false);
    frames(&pump, 60);

    let open = middle(labelled(&ui, "Open now playing"));

    data.set_visible(false);
    frames(&pump, 1);
    click(&pump, &ui, open);

    assert!(!data.get_expanded());
}

#[test]
fn music_player_forgets_its_focus_when_it_closes() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MusicData>();

    play_music(&pump, &ui);
    data.set_player_focus(4);
    data.set_expanded(false);
    frames(&pump, 30);

    assert_eq!(data.get_player_focus(), -1);
}

#[test]
fn failed_refresh_is_named_above_requests_already_listed() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<SeerrData>();
    let notice = "Your requests couldn’t be loaded";

    ui.set_page(PageKind::Settings);
    ui.global::<SettingsData>()
        .set_panel(SettingsPanel::Requests);
    data.set_connected(true);
    data.set_requests(ModelRc::new(VecModel::from(vec![SeerrRequestRow {
        title: "The Long Night".into(),
        ..Default::default()
    }])));
    frames(&pump, 10);

    assert!(all_labelled(&ui, notice).is_empty());

    data.set_requests_failed(true);
    frames(&pump, 10);

    assert!(!all_labelled(&ui, notice).is_empty());
    assert!(!all_labelled(&ui, "The Long Night").is_empty());
}
