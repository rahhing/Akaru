use std::{path::PathBuf, time::Duration};

use slint::{ComponentHandle, ModelRc, PhysicalSize, SharedString};

use super::{
    Shots,
    browse::fill_discover,
    find::{click_labelled, labelled},
    review_window,
};
use crate::{
    AutoDownloaderData, AutoField, CalendarCellEntry, CalendarDayCell, ExtensionsData, Motion,
    PageKind, ScheduleData, ShellLayout, StatsData, StatsMetric,
};

const SIZE: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};

fn window(reduced: bool) -> Shots {
    sized(SIZE, reduced)
}

fn sized(size: PhysicalSize, reduced: bool) -> Shots {
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_reduced_motion(reduced);

    Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    }
}

fn rest(shots: &Shots) {
    for _ in 0..60 {
        shots.advance(Duration::from_millis(20));
    }
}

fn middle_y(shots: &Shots, label: &str) -> f32 {
    labelled(&shots.ui, label).center().y
}

fn discover(reduced: bool) -> Shots {
    let shots = window(reduced);
    let weak = shots.ui.as_weak();

    fill_discover(&shots.ui);
    shots
        .ui
        .on_tab_selected(move |tab| weak.unwrap().set_tab(tab));
    shots.ui.set_page(PageKind::Discover);
    rest(&shots);
    shots
}

#[test]
fn the_discover_source_sits_level_with_the_tabs() {
    let shots = discover(true);

    assert_eq!(middle_y(&shots, "AniList"), middle_y(&shots, "Anime"));

    click_labelled(&shots.pump, &shots.ui, "Schedule");
    rest(&shots);

    assert_eq!(middle_y(&shots, "AniList"), middle_y(&shots, "Anime"));
}

#[test]
fn discover_tabs_glide_to_their_new_place_and_rest() {
    let shots = discover(false);
    let start = middle_y(&shots, "Anime");

    click_labelled(&shots.pump, &shots.ui, "Schedule");
    shots.advance(Duration::from_millis(40));

    let moving = middle_y(&shots, "Anime");

    rest(&shots);

    let end = middle_y(&shots, "Anime");

    assert!(end < moving && moving < start, "{start} {moving} {end}");

    let settled = shots.pump.pixels.borrow().clone();

    rest(&shots);

    assert!(settled == *shots.pump.pixels.borrow());
}

#[test]
fn discover_tabs_change_at_once_with_reduced_motion() {
    let shots = discover(true);

    click_labelled(&shots.pump, &shots.ui, "Schedule");
    shots.advance(Duration::from_millis(16));

    let first = shots.pump.pixels.borrow().clone();

    rest(&shots);

    assert!(first == *shots.pump.pixels.borrow());
}

#[test]
fn watch_history_keeps_its_columns_whatever_the_time_says() {
    let shots = window(true);
    let data = shots.ui.global::<StatsData>();
    let rows = [
        ("A short one", "Today 20:29", "Living room"),
        (
            "A much longer title that would push the other columns aside",
            "Sep 30, 2024",
            "Bedroom",
        ),
    ]
    .map(|(name, count, detail)| StatsMetric {
        name: name.into(),
        count: count.into(),
        detail: detail.into(),
        ..Default::default()
    });

    data.set_recent(ModelRc::from(rows.as_slice()));
    shots.ui.set_page(PageKind::Stats);
    rest(&shots);

    let source = |label| labelled(&shots.ui, label).origin.x;
    let time = |label| labelled(&shots.ui, label).max_x();

    assert_eq!(source("Living room"), source("Bedroom"));
    assert_eq!(time("Today 20:29"), time("Sep 30, 2024"));
}

#[test]
fn rule_fields_stand_in_equal_columns() {
    let shots = window(true);
    let data = shots.ui.global::<AutoDownloaderData>();
    let field = |label: &str, choices: &[SharedString]| AutoField {
        id: label.into(),
        label: label.into(),
        choices: ModelRc::from(choices),
        selected: if choices.is_empty() { -1 } else { 0 },
        ..Default::default()
    };
    let every = ["Every episode of the show from the very first one".into()];

    data.set_available(true);
    data.set_editor(1);
    data.set_identity(ModelRc::from(
        [field("Folder", &[]), field("Language", &every)].as_slice(),
    ));
    data.set_episodes(ModelRc::from(
        [field("Offset", &[]), field("Numbering", &every)].as_slice(),
    ));
    shots.ui.set_page(PageKind::AutoDownloader);
    rest(&shots);

    let start = |label| labelled(&shots.ui, label).origin.x;

    assert!(start("Language") > start("Folder"));
    assert_eq!(
        start("Language") - start("Folder"),
        start("Numbering") - start("Offset"),
    );
}

#[test]
fn the_extension_tools_share_one_middle() {
    let shots = window(true);

    shots.ui.global::<ExtensionsData>().set_tab(0);
    shots.ui.set_page(PageKind::Extensions);
    rest(&shots);

    let tabs = middle_y(&shots, "Marketplace");

    for label in ["Search extensions", "All kinds", "Refresh repositories"] {
        assert_eq!(middle_y(&shots, label), tabs, "{label}");
    }
}

#[test]
fn days_in_a_narrow_schedule_never_overlap() {
    let shots = sized(PhysicalSize::new(900, 900), true);
    let data = shots.ui.global::<ScheduleData>();
    let day = |number: i32, releases: i32| CalendarDayCell {
        date_label: format!("Dec {number}").into(),
        in_month: true,
        entry_count: releases,
        entries: ModelRc::from(
            (0..releases)
                .map(|id| CalendarCellEntry {
                    id,
                    title: "A show".into(),
                    ..Default::default()
                })
                .collect::<Vec<_>>()
                .as_slice(),
        ),
        ..Default::default()
    };

    data.set_days(ModelRc::from([day(1, 1), day(2, 0), day(3, 3)].as_slice()));
    shots.ui.set_page(PageKind::Schedule);
    rest(&shots);

    let first = labelled(&shots.ui, "Dec 1, 1 release");
    let third = labelled(&shots.ui, "Dec 3, 3 releases");

    assert!(first.height() > 80.0, "{first:?}");
    assert_eq!(third.origin.y - first.max_y(), 12.0);
}
