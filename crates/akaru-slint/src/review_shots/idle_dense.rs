use std::{env, path::PathBuf, thread, time::Duration};

use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, platform::WindowEvent,
};

use super::{
    super::{super::FRAME, find::labelled, music_art, still},
    QUIET, SIZE, Shots, WATCHED_FOR,
    pages::rows,
    settle, stays_idle, watch, window,
};
use crate::{
    DayPlan, DayStop, Episode, FocusState, HomeData, HomeRail, Ids, Motion, NavigationEdge,
    NavigationLabels, PageKind, Poster, ShelfLanes, ShellLayout, Styles, WeekDay,
    pages::home::day::{line::Line, room},
};

const SIZES: [(u32, u32); 3] = [(1024, 640), (1440, 900), (1920, 1080)];
const EDGES: [(NavigationEdge, &str); 2] =
    [(NavigationEdge::Top, "top"), (NavigationEdge::Left, "left")];
const TITLES: [&str; 14] = [
    "The Lantern Diaries",
    "Low Orbit",
    "Go Slowly, Kestrel",
    "Paper Chronicle",
    "Skip and Wander",
    "The Wall at Dawn",
    "Hunter of Maps",
    "Night Market",
    "After the Quest",
    "Clover Street",
    "Solo Climb",
    "Garden of Rain",
    "Steel Run",
    "Last Train North",
];
const EPISODES: [(&str, i32, i32, &str, f32, &str); 9] = [
    ("Orbit of Ash", 2, 2, "Golden Light", 0.38, "15m left"),
    ("Kestrel", 1, 15, "A Long Way Down", 0.34, "16m left"),
    ("Night Market", 1, 6, "Loud Night", 0.5, "23m left"),
    ("Return of the Tide", 2, 7, "Kickdown", 0.3, "17m left"),
    (
        "A Fantasy of Ash and Very Long Names",
        1,
        1,
        "Whisper, Chant, Prayer, Awaken and Begin Again",
        0.63,
        "9m left",
    ),
    ("Fresh Water", 1, 7, "The River", 0.0, ""),
    ("Low Orbit", 1, 3, "The Older Brother", 0.0, ""),
    ("Paper Chronicle", 1, 2, "Recapture of the Fort", 0.0, ""),
    ("Steel Run", 1, 11, "The Day It Stood Still", 0.0, ""),
];
type Airing = (i32, usize);

const DAY: &[Airing] = &[(90, 9), (540, 2), (870, 3), (960, 0), (1050, 4), (1380, 1)];
const ONE_AIRING: &[Airing] = &[(960, 0)];
const SAME_MINUTE: &[Airing] = &[(540, 2), (960, 0), (960, 4)];
const FULL_DAY: &[Airing] = &[
    (90, 9),
    (540, 2),
    (870, 3),
    (930, 5),
    (960, 0),
    (960, 6),
    (990, 7),
    (1050, 4),
    (1080, 8),
    (1200, 10),
    (1380, 1),
    (1410, 11),
];
const WEEK: [(&str, &str, &[usize]); 7] = [
    ("Tomorrow", "24", &[5, 8, 10]),
    ("Friday", "25", &[6]),
    ("Saturday", "26", &[12, 0, 13, 7, 2, 3]),
    ("Sunday", "27", &[4, 11]),
    ("Monday", "28", &[]),
    ("Tuesday", "29", &[3, 9]),
    ("Wednesday", "30", &[1, 2, 0]),
];
const NOW: i32 = 912;
const COMPACT: &str = "compact";
const TODAY: &str = "today";
const CONTINUE_ROW: i32 = 1;
const RECENT_ROW: i32 = 3;
const FOCUS_RING: f32 = 3.;

fn art(kind: &str, index: usize, spare: impl FnOnce() -> Image) -> Image {
    env::var_os("AKARU_REVIEW_ART")
        .map(|folder| PathBuf::from(folder).join(format!("{kind}{index}.jpg")))
        .and_then(|path| Image::load_from_path(&path).ok())
        .unwrap_or_else(spare)
}

fn poster(index: usize, line: &str) -> Poster {
    let pick = index % TITLES.len();

    Poster {
        id: i32::try_from(index).unwrap() + 1,
        title: TITLES[pick].into(),
        format_line: line.into(),
        season: line.into(),
        cover: art("p", pick, || music_art(pick % 6, false)),
        ..Default::default()
    }
}

fn posters(count: usize, shift: usize) -> Vec<Poster> {
    (0..count)
        .map(|index| poster(index * 3 + shift, "2024 · Show"))
        .collect()
}

fn episode(index: usize) -> Episode {
    let pick = index % EPISODES.len();
    let (series, season, episode, title, progress, left) = EPISODES[pick];

    Episode {
        id: i32::try_from(index).unwrap() + 1,
        key: i32::try_from(index).unwrap() + 1,
        series: series.into(),
        season,
        episode,
        title: title.into(),
        progress,
        left: left.into(),
        thumbnail: art("s", pick, || still(u8::try_from(pick * 25).unwrap())),
        ..Default::default()
    }
}

fn shelf(row: i32, title: &str, posters: Vec<Poster>) -> HomeRail {
    HomeRail {
        row,
        title: title.into(),
        posters: rows(posters),
        ..Default::default()
    }
}

fn resume(count: usize) -> HomeRail {
    HomeRail {
        kind: 1,
        row: CONTINUE_ROW,
        title: "Continue watching".into(),
        episodes: rows((0..count).map(episode)),
        ..Default::default()
    }
}

fn set_shelves(shots: &Shots, resumable: usize, posters_each: usize) {
    let home = shots.ui.global::<HomeData>();

    home.set_continue_watching(rows((0..resumable).map(episode)));
    home.set_rails(rows([
        resume(resumable),
        shelf(RECENT_ROW, "Recently added", posters(posters_each, 8)),
        shelf(4, "Anime", posters(posters_each, 1)),
        HomeRail {
            row: 5,
            title: "Trending".into(),
            loading: true,
            ..Default::default()
        },
        HomeRail {
            row: 6,
            title: "Movies".into(),
            empty: "No movies in your library yet.".into(),
            ..Default::default()
        },
        shelf(7, "Your list", posters(posters_each, 5)),
    ]));
}

fn set_day(shots: &Shots, day: &[Airing]) {
    let today = shots.ui.global::<DayPlan>();
    let minutes = day.iter().map(|(minute, _)| *minute).collect::<Vec<_>>();

    let line = Line::new(&minutes, room(&today));

    today.set_line_width(line.width);
    today.set_step(line.step);
    today.set_now(if day.is_empty() { -1.0 } else { line.at(NOW) });
    today.set_posters(rows(day.iter().enumerate().map(|(order, (_, index))| {
        poster(*index, &format!("Episode {}", order * 4 + 3))
    })));
    today.set_stops(rows(minutes.iter().zip(&line.stops).map(|(minute, x)| {
        DayStop {
            time: format!("{:02}:{:02}", minute / 60, minute % 60).into(),
            x: *x,
            past: *minute <= NOW,
        }
    })));
}

fn set_week(shots: &Shots) {
    shots
        .ui
        .global::<DayPlan>()
        .set_week(rows(WEEK.map(|(name, date, covers)| WeekDay {
            name: name.into(),
            brief: match name {
                "Tomorrow" => "Thu".into(),
                _ => name[..3].into(),
            },
            date: date.into(),
            spoken: name.into(),
            count: i32::try_from(covers.len()).unwrap(),
            covers: rows(covers.iter().map(|index| poster(*index, ""))),
        })));
}

fn show(shots: &Shots, style: &str) {
    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    shots.ui.set_rail_current(0);
    shots.ui.global::<Styles>().set_key(style.into());
    home.set_managed_layout(true);
    crate::pages::home::show_banner(&home, art("s", 0, || still(90)));
    set_shelves(shots, 12, 20);
    show_day(shots);
}

pub(super) fn show_day(shots: &Shots) {
    let today = shots.ui.global::<DayPlan>();

    today.set_heading("6 episodes today".into());
    today.set_detail("Next in 48 minutes, The Lantern Diaries".into());
    set_week(shots);
    settle(&shots.pump, FRAME);
    set_day(shots, DAY);
}

fn focus(shots: &Shots, row: i32, index: i32) {
    let state = shots.ui.global::<FocusState>();

    state.set_visible(row >= 0);
    state.set_section(shots.ui.global::<Ids>().get_home());
    state.set_row(row);
    state.set_index(index);
}

fn in_a_fresh_window(work: impl FnOnce() + Send) {
    thread::scope(|scope| scope.spawn(work).join().expect("the window is drawn"));
}

fn stage(style: &str, size: PhysicalSize, test: impl FnOnce(&Shots)) {
    let (pump, ui, _context) = window(size);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };

    show(&shots, style);
    settle(&shots.pump, FRAME).expect("Home settles");
    test(&shots);
}

fn every_state(shots: &Shots, style: &str) {
    let home = shots.ui.global::<HomeData>();
    let today = shots.ui.global::<DayPlan>();

    show(shots, style);
    shots.take("full.png");

    for (name, row, index) in [
        ("resume", CONTINUE_ROW, 1),
        ("day", today.get_day_row(), 3),
        ("week", today.get_week_row(), 2),
        ("shelf", RECENT_ROW, 4),
    ] {
        focus(shots, row, index);
        shots.take(&format!("focus-{name}.png"));
    }
    focus(shots, -1, -1);
    home.set_scroll(0.0);

    set_shelves(shots, 1, 1);
    set_day(shots, ONE_AIRING);
    today.set_heading("1 episode today".into());
    shots.take("one-item.png");

    set_shelves(shots, 0, 20);
    set_day(shots, &[]);
    today.set_heading("Nothing airs today".into());
    today.set_detail("Next is Saturday 26 December, with 6 episodes".into());
    shots.take("quiet.png");

    today.set_heading("Today".into());
    today.set_detail("Loading upcoming episodes…".into());
    today.set_loading(true);
    home.set_rails(rows((1..5).map(|row| HomeRail {
        row,
        title: format!("Shelf {row}").into(),
        loading: true,
        ..Default::default()
    })));
    shots.take("loading.png");
    today.set_loading(false);

    today.set_retry(true);
    today.set_detail("The schedule couldn’t be loaded.".into());
    shots.take("schedule-failed.png");
    today.set_retry(false);

    today.set_shown(false);
    set_shelves(shots, 12, 20);
    shots.take("schedule-hidden.png");
    today.set_shown(true);

    home.set_no_sources(true);
    home.set_rails(ModelRc::default());
    home.set_continue_watching(ModelRc::default());
    shots.take("empty.png");
    home.set_no_sources(false);
}

#[test]
fn compact_is_idle() {
    stays_idle(&[], |shots| every_state(shots, COMPACT));
}

#[test]
fn today_is_idle() {
    stays_idle(&[], |shots| every_state(shots, TODAY));
}

#[test]
fn two_lines_need_more_than_one_line_of_items() {
    stage(COMPACT, SIZE, |shots| {
        let compact = shots.ui.global::<ShelfLanes>();

        assert_eq!(compact.get_count(), 2);
        assert_eq!(compact.get_row(), CONTINUE_ROW);

        set_shelves(shots, 1, 1);
        settle(&shots.pump, FRAME).expect("one item settles");

        assert_eq!(compact.get_count(), 1);
    });
}

#[test]
fn the_focus_ring_of_the_home_menu_fits_below_the_window_buttons() {
    stage(COMPACT, SIZE, |shots| {
        let menu = labelled(&shots.ui, "Home menu");
        let page_top = shots.ui.global::<ShellLayout>().get_page_top();

        assert!(menu.origin.y - FOCUS_RING >= page_top);
    });
}

#[test]
fn a_narrow_today_puts_the_resume_card_below() {
    stage(TODAY, PhysicalSize::new(1024, 640), |shots| {
        let today = shots.ui.global::<DayPlan>();
        let layout = shots.ui.global::<ShellLayout>();

        assert!(!today.get_stacked());

        layout.set_edge(NavigationEdge::Left);
        layout.set_navigation_labels(NavigationLabels::Always);
        settle(&shots.pump, FRAME).expect("the side bar widens");

        assert!(today.get_stacked());
        assert!(today.get_room() > 0.0);
    });
}

#[test]
fn the_line_rests_when_it_is_out_of_sight() {
    stage(TODAY, SIZE, |shots| {
        let home = shots.ui.global::<HomeData>();
        let today = shots.ui.global::<DayPlan>();

        assert!(today.get_live());

        home.set_scroll(-900.0);
        settle(&shots.pump, FRAME).expect("the page stops");

        assert!(!today.get_live());

        today.set_now(today.get_now() + 1.0);

        assert_eq!(watch(&shots.pump, QUIET).painted, 0);

        home.set_scroll(0.0);
        settle(&shots.pump, FRAME).expect("the page stops");

        assert!(today.get_live());
    });
}

#[test]
fn a_new_minute_redraws_the_line_and_rests() {
    stage(TODAY, SIZE, |shots| {
        let today = shots.ui.global::<DayPlan>();

        today.set_now(today.get_now() + 1.0);

        let work = watch(&shots.pump, WATCHED_FOR);

        assert!(work.redraws <= 2, "{work:?}");
        assert!(
            work.painted < u64::from(SIZE.width) * u64::from(SIZE.height) / 2,
            "{work:?}"
        );
    });
}

#[test]
fn reduced_motion_keeps_both_styles_still() {
    for style in [COMPACT, TODAY] {
        in_a_fresh_window(|| {
            stage(style, SIZE, |shots| {
                shots.ui.global::<ShellLayout>().set_reduced_motion(true);
                settle(&shots.pump, FRAME);

                assert!(!shots.ui.global::<Motion>().get_on());

                focus(shots, RECENT_ROW, 1);

                let (lasted, work) = settle(&shots.pump, FRAME).expect("the focus lands");

                assert!(lasted <= Duration::from_millis(50), "{style} {work:?}");
            })
        });
    }
}

fn point(shots: &Shots, x: f32, y: f32) {
    shots.ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
}

fn review(name: &str) {
    let folder = PathBuf::from(env::var_os("AKARU_REVIEW_SHOTS").expect("a folder for pictures"));

    for (width, height) in SIZES {
        for (edge, side) in EDGES {
            in_a_fresh_window(|| {
                let size = PhysicalSize::new(width, height);
                let (pump, ui, _context) = window(size);
                let output = folder.join(format!("{name}-{width}-{side}"));

                std::fs::create_dir_all(&output).unwrap();

                let shots = Shots {
                    pump,
                    ui,
                    output,
                    size,
                };

                shots.ui.global::<ShellLayout>().set_edge(edge);
                every_state(&shots, name);
                show(&shots, name);
                shots.take("settled.png");
                point(&shots, width as f32 * 0.4, height as f32 * 0.45);
                shots.take("hover.png");
                point(&shots, 2.0, 2.0);
                shots.ui.global::<HomeData>().set_scroll(-500.0);
                shots.take("scrolled.png");
            });
        }
    }
}

#[test]
#[ignore = "writes pictures into AKARU_REVIEW_SHOTS"]
fn review_days() {
    let folder = PathBuf::from(env::var_os("AKARU_REVIEW_SHOTS").expect("a folder for pictures"));
    let days = [
        ("one", ONE_AIRING),
        ("six", DAY),
        ("same-minute", SAME_MINUTE),
        ("twelve", FULL_DAY),
    ];

    for (width, height) in SIZES {
        let output = folder.join(format!("days-{width}"));

        in_a_fresh_window(|| {
            let size = PhysicalSize::new(width, height);
            let (pump, ui, _context) = window(size);

            std::fs::create_dir_all(&output).unwrap();

            let shots = Shots {
                pump,
                ui,
                output,
                size,
            };

            show(&shots, TODAY);

            for (name, day) in days {
                focus(&shots, -1, -1);
                set_day(&shots, day);
                settle(&shots.pump, FRAME).expect("the day settles");
                shots.take(&format!("{name}.png"));
                focus(
                    &shots,
                    shots.ui.global::<DayPlan>().get_day_row(),
                    i32::try_from(day.len()).unwrap() - 1,
                );
                shots.take(&format!("{name}-last.png"));
            }
        });
    }
}

#[test]
#[ignore = "writes pictures into AKARU_REVIEW_SHOTS"]
fn review_compact() {
    review(COMPACT);
}

#[test]
#[ignore = "writes pictures into AKARU_REVIEW_SHOTS"]
fn review_today() {
    review(TODAY);
}
