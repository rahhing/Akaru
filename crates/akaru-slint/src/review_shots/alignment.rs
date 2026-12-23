use std::{path::PathBuf, time::Duration};

use slint::{
    ComponentHandle, Image, Model, ModelRc, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    SharedString, private_unstable_api::re_exports::LogicalRect,
};

use super::{
    Shots,
    browse::fill_discover,
    find::{all_labelled, click_labelled, inside, labelled, starting_with},
    review_window,
    title_page::show_series,
};
use crate::{
    AutoDownloaderData, AutoField, AutoListRow, BackdropForm, CalendarCellEntry, CalendarDayCell,
    Episode, EpisodeForm, EpisodeRow, ExtensionsData, FocusState, HomeRail, LibrariesData,
    LibraryData, LibraryTile, ListRow, ListSection, Look, Motion, MyListsData, PageKind,
    ScheduleData, ShellLayout, StatsData, StatsMetric, StatsSource, SurfaceForm, TabForm,
    TitleData, TitleForm, TitleMenu, WatchOrderData,
    styles::{self, STYLES},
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
fn the_history_button_stands_level_with_its_heading_in_every_style() {
    let shots = window(true);
    let rows = ["One", "Two", "Three", "Four", "Five"].map(|name| StatsMetric {
        name: name.into(),
        ..Default::default()
    });

    shots
        .ui
        .global::<StatsData>()
        .set_recent(ModelRc::from(rows.as_slice()));
    shots.ui.set_page(PageKind::Stats);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let apart = middle_y(&shots, "Show more") - middle_y(&shots, "Watch history");

        assert!(apart.abs() <= 1.0, "{}: {apart}", style.name);
    }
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

    let tabs = middle_y(&shots, "Installed");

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

#[test]
fn a_list_title_stays_above_its_posters_in_every_style() {
    let shots = window(true);
    let entries = ModelRc::from(
        [ListRow {
            name: "Glass Harbor".into(),
            previous_slot: -1,
            ..Default::default()
        }]
        .as_slice(),
    );

    shots.ui.global::<MyListsData>().set_sections(ModelRc::from(
        [ListSection {
            name: "Watching right now".into(),
            entries,
            ..Default::default()
        }]
        .as_slice(),
    ));
    shots.ui.set_page(PageKind::MyLists);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let title = labelled(&shots.ui, "Watching right now");
        let poster = labelled(&shots.ui, "Glass Harbor");

        assert!(
            title.max_y() <= poster.origin.y,
            "{}: {title:?} {poster:?}",
            style.name,
        );
    }
}

#[test]
fn numbers_without_a_box_start_level_with_their_heading() {
    let shots = window(true);
    let metrics = ModelRc::from(
        [StatsMetric {
            name: "Films finished".into(),
            count: "12".into(),
            ..Default::default()
        }]
        .as_slice(),
    );

    shots.ui.global::<StatsData>().set_sections(ModelRc::from(
        [StatsSource {
            name: "Everything so far".into(),
            overview: true,
            metrics,
            ..Default::default()
        }]
        .as_slice(),
    ));
    shots.ui.set_page(PageKind::Stats);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let heading = labelled(&shots.ui, "Everything so far").origin.x;
        let number = labelled(&shots.ui, "12").origin.x;
        let boxed = matches!(style.look.surface, SurfaceForm::Glass | SurfaceForm::Tile);
        let inset = if boxed { 16.0 } else { 0.0 };

        assert_eq!(number - heading, inset, "{}", style.name);
    }
}

#[test]
fn rows_of_the_rule_queue_never_overlap_in_any_style() {
    let shots = window(true);
    let data = shots.ui.global::<AutoDownloaderData>();
    let row = |title: &str| AutoListRow {
        id: title.into(),
        title: title.into(),
        detail: "Waiting for seeders".into(),
        state: "Waiting".into(),
        ..Default::default()
    };

    data.set_available(true);
    data.set_tab(2);
    data.set_queue(ModelRc::from(
        [row("First release"), row("Second release")].as_slice(),
    ));
    shots.ui.set_page(PageKind::AutoDownloader);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let first = labelled(&shots.ui, "First release");
        let second = labelled(&shots.ui, "Second release");

        assert_eq!(first.origin.x, second.origin.x, "{}", style.name);
        assert!(second.origin.y - first.origin.y >= 70.0, "{}", style.name);
    }
}

fn pixel(shots: &Shots, x: f32, y: f32) -> Rgb8Pixel {
    shots.pump.pixels.borrow()[y as usize * shots.pump.width + x as usize]
}

fn red_picture() -> Image {
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(32, 32);

    buffer
        .make_mut_slice()
        .fill(Rgb8Pixel { r: 255, g: 0, b: 0 });
    Image::from_rgb8(buffer)
}

#[test]
fn the_number_on_saved_never_touches_the_word_in_any_style() {
    let shots = window(true);

    shots.ui.global::<TitleMenu>().set_saved_count(1);
    shots.ui.set_page(PageKind::MyLists);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let button = labelled(&shots.ui, "Saved");
        let columns = (button.max_x() as usize - 14)..(button.max_x() as usize + 4);
        let rows = (button.origin.y as usize - 10)..(button.max_y() as usize);
        let holds = |y: usize, found: fn(Rgb8Pixel) -> bool| {
            columns
                .clone()
                .any(|x| found(pixel(&shots, x as f32, y as f32)))
        };
        let amber = |shade: Rgb8Pixel| shade.r > 200 && shade.g > 150 && shade.b < 120;
        let white = |shade: Rgb8Pixel| shade.r > 170 && shade.b > 170;

        let badge_end = rows.clone().rev().find(|&y| holds(y, amber));
        let badge_end = badge_end.expect("the number is drawn");
        let word_start = rows.clone().find(|&y| holds(y, white));

        assert!(
            word_start.is_none_or(|start| start >= badge_end + 3),
            "{}: {badge_end} {word_start:?}",
            style.name,
        );
    }
}

#[test]
fn a_cover_shows_its_progress_along_its_lower_edge() {
    let shots = window(true);
    let entries = ModelRc::from(
        [ListRow {
            name: "Glass Harbor".into(),
            previous_slot: -1,
            progress: 0.5,
            ..Default::default()
        }]
        .as_slice(),
    );

    shots.ui.global::<MyListsData>().set_sections(ModelRc::from(
        [ListSection {
            name: "Watching right now".into(),
            entries,
            ..Default::default()
        }]
        .as_slice(),
    ));
    shots.ui.set_page(PageKind::MyLists);
    rest(&shots);

    let cover = labelled(&shots.ui, "Glass Harbor");
    let shade = |part: f32, y| pixel(&shots, cover.origin.x + cover.width() * part, y).r;
    let done = |y| (1..9).all(|step| shade(step as f32 * 0.05, y) > 180);

    let rows = (0..cover.height() as usize)
        .map(|row| cover.origin.y + row as f32)
        .filter(|&y| done(y) && shade(0.7, y) < 90)
        .collect::<Vec<_>>();

    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(rows[0] > cover.center().y, "{rows:?} {cover:?}");
}

#[test]
fn a_release_with_a_picture_shows_where_the_keyboard_is() {
    let shots = sized(PhysicalSize::new(1440, 2100), true);
    let focus = shots.ui.global::<FocusState>();
    let release = CalendarCellEntry {
        id: 1,
        title: "Glass Harbor".into(),
        episode_label: "Episode 3".into(),
        time_label: "20:30".into(),
        resolvable: true,
        feature: red_picture(),
        ..Default::default()
    };

    shots
        .ui
        .global::<ScheduleData>()
        .set_recent(ModelRc::from([release].as_slice()));
    shots.ui.set_page(PageKind::Schedule);
    rest(&shots);

    let card = labelled(&shots.ui, "Glass Harbor, Episode 3, 20:30");
    let edge = || pixel(&shots, card.origin.x + 3.0, card.center().y).g;

    assert!(edge() < 60, "{}", edge());

    focus.set_everywhere(true);
    focus.set_visible(true);
    rest(&shots);

    assert!(edge() > 180, "{}", edge());
}

#[test]
fn a_day_with_a_picture_has_round_corners_in_every_style() {
    let shots = window(true);
    let data = shots.ui.global::<ScheduleData>();
    let day = CalendarDayCell {
        date_label: "Dec 1".into(),
        in_month: true,
        bg: red_picture(),
        ..Default::default()
    };

    data.set_show_still_images(true);
    data.set_days(ModelRc::from([day].as_slice()));
    shots.ui.set_page(PageKind::Schedule);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let tile = labelled(&shots.ui, "Dec 1, 0 releases");
        let corner = pixel(&shots, tile.origin.x, tile.origin.y).r;
        let edge = pixel(&shots, tile.center().x, tile.origin.y + 1.0).r;

        assert!(edge > 60, "{}: {edge}", style.name);
        assert!(corner < edge / 2, "{}: {corner} {edge}", style.name);
    }
}

fn libraries(shots: &Shots) {
    let data = shots.ui.global::<LibrariesData>();
    let tiles: Vec<_> = (0..12)
        .map(|key| LibraryTile {
            key,
            name: format!("Shelf {key}").into(),
            ..Default::default()
        })
        .collect();

    data.set_banner(Image::from_rgb8(SharedPixelBuffer::new(1920, 1080)));
    data.set_tiles(ModelRc::from(tiles.as_slice()));
    shots.ui.set_page(PageKind::Libraries);
}

#[test]
fn libraries_start_at_the_top_in_every_style_without_artwork() {
    let shots = window(true);

    libraries(&shots);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let shown = shots.ui.global::<Look>().get_artwork() > 0.0;
        let first = labelled(&shots.ui, "Shelf 0").origin.y;

        assert_eq!(first > 320.0, shown, "{}: {first}", style.name);
    }
}

#[test]
fn the_arrow_keys_know_how_many_library_cards_stand_side_by_side() {
    let shots = window(true);

    libraries(&shots);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let top = labelled(&shots.ui, "Shelf 0").origin.y;
        let beside = (0..12)
            .flat_map(|key| all_labelled(&shots.ui, &format!("Shelf {key}")))
            .filter(|card| card.origin.y == top)
            .count();

        assert_eq!(
            shots.ui.get_library_tile_columns(),
            beside as i32,
            "{}",
            style.name
        );
    }
}

#[test]
fn both_lines_under_an_episode_fit_on_its_card_in_every_style() {
    let shots = window(true);
    let episodes = ModelRc::from(
        [Episode {
            series: "Orbit of Ash".into(),
            season: 1,
            episode: 4,
            title: "Low Orbit".into(),
            ..Default::default()
        }]
        .as_slice(),
    );

    shots
        .ui
        .global::<LibraryData>()
        .set_continue_watching(HomeRail {
            title: "Continue watching".into(),
            kind: 1,
            episodes,
            ..Default::default()
        });
    shots.ui.set_page(PageKind::Library);

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let card = labelled(&shots.ui, "Orbit of Ash, Season 1, Episode 4");
        let detail = labelled(&shots.ui, "S1 E4 · Low Orbit");

        assert!(
            detail.max_y() <= card.max_y(),
            "{}: {detail:?} {card:?}",
            style.name,
        );
    }
}

#[test]
fn episodes_start_and_end_on_the_page_edge_in_every_style() {
    let shots = window(true);
    let data = shots.ui.global::<TitleData>();
    let shell = shots.ui.global::<ShellLayout>();

    show_series(&shots.ui, Image::default());
    shots.ui.global::<WatchOrderData>().set_enabled(true);
    data.set_episodes(ModelRc::from(
        data.get_episodes()
            .iter()
            .take(12)
            .map(|row| EpisodeRow {
                thumbnail: red_picture(),
                ..row
            })
            .collect::<Vec<_>>()
            .as_slice(),
    ));

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        let name = style.name;
        let look = &style.look;
        let cards = look.title_form == TitleForm::Cinema;
        let grid = look.title_form == TitleForm::Refined && look.episodes != EpisodeForm::Table;

        let boxed = grid && look.surface == SurfaceForm::Tile;
        let tab = labelled(&shots.ui, if cards { "Related" } else { "Episodes" });
        let left = tab.origin.x
            - if look.tabs == TabForm::Tile {
                12.0
            } else {
                0.0
            };
        let right = SIZE.width as f32 - shell.get_right() - (left - shell.get_left());
        let first = starting_with(&shots.ui, "Play Episode 1,");
        let second = starting_with(&shots.ui, "Play Episode 2,");
        let picture = |row: LogicalRect| {
            (row.origin.x as usize..row.max_x() as usize)
                .find(|&x| {
                    let shade = pixel(&shots, x as f32, row.center().y);
                    shade.r > 150 && shade.g < 60
                })
                .map(|x| x as f32)
        };

        assert_eq!(first.width(), second.width(), "{name}");

        if cards || grid {
            let inset = if boxed { 12.0 } else { 0.0 };
            let start = picture(first).unwrap();

            assert!(
                (start - left - inset).abs() <= 1.0,
                "{name}: {start} {left}"
            );
        }
        if cards {
            assert_eq!(first.origin.x, left, "{name}");

            continue;
        }

        let reach = left - first.origin.x;
        let last = if grid { second } else { first };

        assert_eq!(reach == 0.0, boxed, "{name}: {reach}");
        assert!(
            (last.max_x() - right - reach).abs() <= 1.0,
            "{name}: {last:?} {right}",
        );

        if grid {
            let step = second.origin.x - first.origin.x;
            let between = picture(second).unwrap() - picture(first).unwrap();

            assert!((between - step).abs() <= 1.0, "{name}: {between} {step}");
        }
        if !boxed {
            let icon = inside(&shots.ui, last, "Download episode").center().x + 8.0;

            assert!((icon - right).abs() <= 1.0, "{name}: {icon} {right}");
        }
    }
}

#[test]
fn the_heading_of_libraries_stays_readable_over_a_white_picture_that_fills_the_window() {
    let shots = window(true);
    let mut white = SharedPixelBuffer::<Rgb8Pixel>::new(1920, 1080);

    white.make_mut_slice().fill(Rgb8Pixel::new(255, 255, 255));
    libraries(&shots);
    shots
        .ui
        .global::<LibrariesData>()
        .set_banner(Image::from_rgb8(white));

    for style in STYLES {
        styles::apply(&shots.ui, style);
        rest(&shots);

        if shots.ui.global::<Look>().get_backdrop() != BackdropForm::Full {
            continue;
        }

        let beside = pixel(
            &shots,
            shots.size.width as f32 - 8.0,
            middle_y(&shots, "Match inbox"),
        );

        assert!(beside.r < 128, "{}: {beside:?}", style.name);
    }
}
