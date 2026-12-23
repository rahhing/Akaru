use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use akaru_app::settings::{NavigationPosition, ProfileSettings};
use slint::{
    ComponentHandle, Image, ModelRc, PhysicalSize, Rgb8Pixel, VecModel,
    platform::{Key, WindowEvent},
};

use super::{
    Shots,
    browse::{click, episodes, posters, settled, show_features, slides},
    find::{click_labelled, labelled},
    idle::session::in_its_own_process,
    motion::motion_shots,
    rail, review_window,
};
use crate::{
    AppWindow, BackdropSpotlightData, BrowseMemory, Episode, FocusState, HomeData, HomeRail, Ids,
    Motion, PageKind, Poster, ShellLayout, Slide, Styles, appearance, navigation::Page,
    router::Video, screenshot::setup, styles,
};

const WINDOW: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const SMALL_WINDOW: PhysicalSize = PhysicalSize {
    width: 1024,
    height: 640,
};
const SMALL_PICTURE_START: f32 = 347.0;
const STYLE: &str = "magazine";
const GLOW_EDGE: u8 = 2;
const NUMBERED_LIST: i32 = 3;
const STRIP: i32 = 4;
const CONTINUE: i32 = 1;
const ADDED: i32 = 5;
const NEXT: i32 = 6;
const TRENDING: i32 = 7;
const MOVIES: i32 = 8;
const LIBRARIES: i32 = 1;
const SEARCH: i32 = 7;
const SETTINGS: i32 = 22;
const LONG_NAME: &str = "That Time I Got Reincarnated as a Lighthouse Keeper and Then Had to Look After the Whole Country";

fn shelf(row: i32, title: &str, posters: Vec<Poster>) -> HomeRail {
    HomeRail {
        kind: if row == ADDED { 3 } else { 0 },
        row,
        title: title.into(),
        posters: ModelRc::new(VecModel::from(posters)),
        ..Default::default()
    }
}

fn show_rails(ui: &AppWindow, rails: Vec<HomeRail>) {
    ui.global::<HomeData>()
        .set_rails(ModelRc::new(VecModel::from(rails)));
}

fn full_home(ui: &AppWindow) {
    show_rails(
        ui,
        vec![
            rail(1, CONTINUE, "Continue watching", episodes()),
            shelf(ADDED, "Recently added", posters(14)),
            rail(1, NEXT, "Next up", episodes()),
            shelf(TRENDING, "Trending", posters(12)),
            shelf(MOVIES, "Movies", posters(20)),
        ],
    );
    show_features(ui, slides());
}

fn dress(ui: &AppWindow, bar: NavigationPosition) {
    let mut settings = ProfileSettings::default();

    settings.appearance.style = STYLE.into();
    settings.appearance.navigation_position = bar;
    styles::offer(ui);
    appearance::apply(ui, &settings, &[]);
    ui.global::<HomeData>().set_managed_layout(true);
    ui.set_page(PageKind::Home);
}

fn stage() -> Shots {
    stage_of(WINDOW)
}

fn stage_of(size: PhysicalSize) -> Shots {
    let (pump, ui, _context) = review_window(size.width, size.height);

    dress(&ui, NavigationPosition::Style);
    ui.global::<Motion>().set_live(true);
    full_home(&ui);
    pump.step();
    pump.step();

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };

    shots.advance(Duration::from_secs(2));
    shots.advance(Duration::from_millis(16));
    shots
}

fn focus(shots: &Shots, row: i32, index: i32) {
    let state = shots.ui.global::<FocusState>();

    state.set_section(shots.ui.global::<Ids>().get_home());
    state.set_index(index);
    state.set_item(index);
    state.set_row(row);
    state.set_visible(true);
    for _ in 0..60 {
        shots.advance(Duration::from_millis(16));
    }
}

fn row_of(shots: &Shots, y: usize) -> Vec<Rgb8Pixel> {
    let width = shots.pump.width;

    shots.pump.pixels.borrow()[y * width..(y + 1) * width].to_vec()
}

fn frames_at_rest(shots: &Shots) -> usize {
    let mut frames = 0;

    for _ in 0..60 {
        shots
            .pump
            .clock
            .set(shots.pump.clock.get() + Duration::from_millis(40));
        slint::platform::update_timers_and_animations();
        shots.pump.window.draw_if_needed(|renderer| {
            frames += 1;
            renderer.render(&mut shots.pump.pixels.borrow_mut(), shots.pump.width);
        });
    }

    frames
}

#[test]
fn every_magazine_spread_opens_the_item_under_the_pointer() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let episodes = opened.clone();
    let titles = opened.clone();

    home.on_open_episode(move |id| episodes.borrow_mut().push(("episode", id)));
    home.on_open_title(move |id| titles.borrow_mut().push(("title", id)));

    click(&shots, 200., 850.);
    click(&shots, 1200., 850.);

    assert_eq!(opened.take(), [("episode", 1), ("episode", 2)]);

    home.set_scroll(-700.);
    shots.advance(Duration::from_secs(1));
    click(&shots, 400., 601.);
    click(&shots, 400., 691.);
    click(&shots, 1000., 601.);

    assert_eq!(opened.take(), [("title", 1), ("title", 2), ("title", 4)]);
}

#[test]
fn the_magazine_opening_turns_plays_and_opens_its_title() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();
    let spotlight = shots.ui.global::<BackdropSpotlightData>();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let titles = opened.clone();

    home.on_open_title(move |id| titles.borrow_mut().push(id));
    click(&shots, 1000., 300.);

    assert_eq!(opened.take(), [1]);

    click_labelled(&shots.pump, &shots.ui, "Show title 2");

    assert_eq!(spotlight.get_index(), 1);

    shots.ui.window().dispatch_event(WindowEvent::PointerExited);
    shots.advance(Duration::from_secs(1));
    shots.advance(Duration::from_secs(10));

    assert_eq!(spotlight.get_index(), 2);

    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    shots.advance(Duration::from_millis(16));
    shots.advance(Duration::from_secs(10));

    assert_eq!(spotlight.get_index(), 2, "reduced motion stops the timer");

    spotlight.invoke_choose(0);
    shots.advance(Duration::from_millis(16));

    assert!(!shots.ui.window().has_active_animations());
}

#[test]
fn the_numbers_of_many_stories_stay_beside_the_picture() {
    let shots = stage_of(SMALL_WINDOW);

    for (stories, chosen, last) in [(12, 0, 12), (12, 11, 12), (40, 20, 21), (40, 39, 40)] {
        let many = slides().into_iter().cycle().take(stories).collect();

        show_features(&shots.ui, many);
        shots
            .ui
            .global::<BackdropSpotlightData>()
            .invoke_choose(chosen);
        shots.advance(Duration::from_secs(1));

        let number = labelled(&shots.ui, &format!("Show title {last}"));

        assert!(
            number.origin.x + number.size.width <= SMALL_PICTURE_START,
            "{last} of {stories} runs onto the picture"
        );
    }
}

fn cover_edges(shots: &Shots, title: &str) -> Vec<usize> {
    let heading = labelled(&shots.ui, title);
    let row = row_of(shots, (heading.origin.y + 160.0) as usize);
    let page = row[0];

    (1..row.len())
        .filter(|x| row[x - 1] == page && row[*x] != page)
        .collect()
}

#[test]
fn covers_arrive_where_their_waiting_shapes_stood() {
    const PAST_THE_OPENING: f32 = 700.0;

    let shots = stage();
    let styles = shots.ui.global::<Styles>();
    let waiting = |row, title: &str| HomeRail {
        loading: true,
        ..shelf(row, title, Vec::new())
    };
    let shelves = [
        waiting(TRENDING, "Trending"),
        waiting(NEXT, "Fresh"),
        waiting(MOVIES, "Movies"),
    ];

    let spreads =
        styles.invoke_arrange(STYLE.into(), ModelRc::new(VecModel::from(shelves.to_vec())));
    let strip = slint::Model::iter(&spreads)
        .position(|spread| spread == STRIP)
        .unwrap();
    let title = shelves[strip].title.clone();

    show_rails(&shots.ui, shelves.to_vec());
    shots.ui.global::<HomeData>().set_scroll(-PAST_THE_OPENING);
    for _ in 0..3 {
        shots.advance(Duration::from_secs(1));
    }

    let below = labelled(&shots.ui, &title).origin.y - 300.0;

    shots
        .ui
        .global::<HomeData>()
        .set_scroll(-PAST_THE_OPENING - below);
    shots.advance(Duration::from_secs(1));

    let shapes = cover_edges(&shots, &title);

    show_rails(
        &shots.ui,
        shelves
            .into_iter()
            .map(|waiting| shelf(waiting.row, &waiting.title, posters(12)))
            .collect(),
    );
    for _ in 0..3 {
        shots.advance(Duration::from_secs(1));
    }

    let covers = cover_edges(&shots, &title);

    assert!(shapes.len() > 3, "{shapes:?}");
    assert_eq!(covers[..shapes.len()], shapes);
}

#[test]
fn the_masthead_opens_its_sections_and_pins_while_scrolling() {
    let shots = stage();
    let shell = shots.ui.global::<ShellLayout>();
    let visited = Rc::new(RefCell::new(Vec::new()));
    let keys = visited.clone();

    shots.ui.on_navigate(move |key| keys.borrow_mut().push(key));
    click(&shots, 86., 137.);
    click(&shots, 461., 137.);
    click(&shots, 1311., 137.);

    assert_eq!(visited.take(), [SEARCH, LIBRARIES, SETTINGS]);

    shots.ui.global::<HomeData>().set_scroll(-700.);
    shots.advance(Duration::from_secs(1));
    click(&shots, 1254., 30.);

    assert_eq!(visited.take(), [SETTINGS]);

    let below_the_name = shell.get_page_top();

    shots.ui.set_page(PageKind::Title);
    for _ in 0..4 {
        shots.advance(Duration::from_millis(400));
    }

    assert!(shell.get_page_top() < below_the_name);
}

#[test]
fn nothing_shows_through_the_pinned_masthead() {
    let shots = stage();
    let page = row_of(&shots, 3)[0];
    let mut passed_under = false;

    for scroll in (-900..=-300).step_by(50) {
        shots.ui.global::<HomeData>().set_scroll(scroll as f32);
        shots.advance(Duration::from_secs(1));
        passed_under |= row_of(&shots, 80).iter().any(|pixel| *pixel != page);

        assert!(
            row_of(&shots, 3)
                .iter()
                .all(|pixel| pixel.r.abs_diff(page.r) <= GLOW_EDGE),
            "the page shows through the bar at {scroll}"
        );
    }

    assert!(passed_under, "nothing bright came near the bar");
}

fn lines_end_at_the_edges(shots: &Shots, page_start: usize) -> Vec<bool> {
    let page_end = shots.pump.width - 1;
    let middle = (page_start + page_end) / 2;
    let half = (page_end - page_start) / 4;
    let background = row_of(shots, shots.size.height as usize - 1)[page_end];

    (0..shots.size.height as usize)
        .map(|y| row_of(shots, y))
        .filter(|row| {
            row[middle] != background
                && row[middle..middle + half]
                    .iter()
                    .all(|pixel| *pixel == row[middle])
        })
        .map(|row| row[page_start] != background && row[page_end] != background)
        .collect()
}

#[test]
fn the_lines_of_a_magazine_page_run_to_the_edges_of_the_window() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();

    let at_the_top = lines_end_at_the_edges(&shots, 0);

    home.set_scroll(-700.);
    shots.advance(Duration::from_secs(1));

    let scrolled = lines_end_at_the_edges(&shots, 0);

    home.set_scroll(0.);
    dress(&shots.ui, NavigationPosition::Left);
    for _ in 0..4 {
        shots.advance(Duration::from_millis(400));
    }

    let bar = shots.ui.global::<ShellLayout>().get_left().ceil() as usize;
    let beside_a_bar = lines_end_at_the_edges(&shots, bar);

    assert!(bar > 0);
    assert!(at_the_top.len() >= 3, "{at_the_top:?}");
    assert!(scrolled.len() >= 2, "{scrolled:?}");
    assert!(!beside_a_bar.is_empty());

    assert!(at_the_top.iter().all(|reached| *reached), "{at_the_top:?}");
    assert!(scrolled.iter().all(|reached| *reached), "{scrolled:?}");
    assert!(
        beside_a_bar.iter().all(|reached| *reached),
        "{beside_a_bar:?}"
    );
}

#[test]
fn a_bar_somebody_placed_replaces_the_masthead() {
    let (pump, ui, _context) = review_window(WINDOW.width, WINDOW.height);

    dress(&ui, NavigationPosition::Style);
    pump.step();

    assert_eq!(ui.global::<ShellLayout>().get_look(), STYLE);

    dress(&ui, NavigationPosition::Bottom);
    pump.step();

    assert_eq!(ui.global::<ShellLayout>().get_look(), "");
}

#[test]
fn a_resting_magazine_draws_nothing() {
    let shots = stage();

    assert_eq!(frames_at_rest(&shots), 0, "the top kept redrawing");

    shots.ui.global::<HomeData>().set_scroll(-1200.);
    for _ in 0..4 {
        shots.advance(Duration::from_secs(1));
    }

    assert_eq!(
        frames_at_rest(&shots),
        0,
        "the scrolled page kept redrawing"
    );
}

#[test]
fn magazine_sections_far_below_wait_until_they_are_near() {
    let (pump, ui, _context) = review_window(WINDOW.width, WINDOW.height);
    let built = Rc::new(RefCell::new(Vec::new()));
    let rows = built.clone();
    let home = ui.global::<Ids>().get_home();

    ui.global::<BrowseMemory>().on_recall(move |section, row| {
        if section == home {
            rows.borrow_mut().push(row);
        }
        0.
    });
    dress(&ui, NavigationPosition::Style);
    full_home(&ui);
    pump.step();
    pump.step();

    assert!(built.borrow().contains(&CONTINUE));
    assert!(!built.borrow().contains(&TRENDING));
    assert!(!built.borrow().contains(&MOVIES));

    ui.global::<HomeData>().set_scroll(-1500.);
    pump.step();
    pump.step();

    assert!(built.borrow().contains(&TRENDING));
}

#[test]
fn magazine_focus_brings_its_item_into_view() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();
    let offsets = Rc::new(RefCell::new(Vec::new()));
    let moved = offsets.clone();

    home.on_scrolled(move |row, offset| moved.borrow_mut().push((row, offset)));
    focus(&shots, CONTINUE, 1);

    assert!(home.get_scroll() < 0., "the section was not scrolled to");
    assert!(
        offsets
            .borrow()
            .iter()
            .all(|(row, offset)| *row != CONTINUE || *offset == 0.)
    );

    focus(&shots, CONTINUE, 2);

    let page = shots.ui.get_browsing_content_width() + 28.;

    assert_eq!(offsets.borrow().last(), Some(&(CONTINUE, -page)));

    let before = home.get_scroll();

    focus(&shots, ADDED, 7);

    assert!(home.get_scroll() < before);
    assert!(
        offsets
            .borrow()
            .iter()
            .any(|(row, offset)| *row == ADDED && *offset < 0.)
    );
}

#[test]
fn keys_walk_a_magazine_home_as_it_looks() {
    if !in_its_own_process(concat!(
        "screenshot::review_shots::home_magazine::",
        "keys_walk_a_magazine_home_as_it_looks"
    )) {
        return;
    }

    let options = crate::Options::parse(
        ["--offline", "--size", "1440x900"]
            .map(String::from)
            .into_iter(),
    )
    .unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = crate::start_session(&ui, &options, Video::Still).unwrap();
    let state = ui.global::<FocusState>();
    let place = || (state.get_row(), state.get_index());

    let press = |key: Key| {
        let text: slint::SharedString = key.into();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };

    session.router.start(Page::Home);
    pump.settle(|| !session.router.loading() && session.artwork.pending() == 0);
    ui.global::<Styles>().invoke_choose(STYLE.into());
    pump.run_for(Duration::from_secs(1));

    assert_eq!(ui.global::<Styles>().get_key(), STYLE);

    let mut rows = Vec::new();

    press(Key::DownArrow);
    for _ in 0..40 {
        if rows.last() != Some(&state.get_row()) {
            rows.push(state.get_row());
        }
        press(Key::DownArrow);
    }

    let shown = ui.global::<HomeData>().get_rails();
    let ordered: Vec<i32> = slint::Model::iter(&shown).map(|rail| rail.row).collect();
    let visited: Vec<i32> = ordered
        .iter()
        .copied()
        .filter(|row| rows.contains(row))
        .collect();

    assert!(visited.len() > 2, "{rows:?} of {ordered:?}");
    assert!(
        rows.ends_with(&visited[1..]),
        "{rows:?} against {visited:?}"
    );

    let list = slint::Model::iter(&shown)
        .zip(slint::Model::iter(
            &ui.global::<Styles>()
                .invoke_arrange(STYLE.into(), shown.clone()),
        ))
        .find(|(_, spread)| *spread == NUMBERED_LIST)
        .map(|(rail, _)| rail.row)
        .expect("a long section becomes a numbered list");

    for _ in 0..60 {
        if state.get_row() == list {
            break;
        }
        press(Key::UpArrow);
    }
    for _ in 0..3 {
        press(Key::UpArrow);
        if state.get_row() != list {
            press(Key::DownArrow);
            break;
        }
    }

    assert_eq!(place(), (list, 0));

    press(Key::DownArrow);

    assert_eq!(place(), (list, 1));

    press(Key::RightArrow);

    assert_eq!(place(), (list, 4));

    press(Key::LeftArrow);
    press(Key::UpArrow);

    assert_eq!(place(), (list, 0));

    session.router.leave();
}

fn magazine_shots(size: PhysicalSize, bar: NavigationPosition) {
    let folder = format!("magazine-{}-{bar:?}", size.width).to_lowercase();
    let shots = motion_shots(&folder, size).unwrap();
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();
    let state = ui.global::<FocusState>();
    let screen = size.height as f32;

    crate::smart_backdrop::bind(ui);
    dress(ui, bar);
    full_home(ui);
    settled(&shots, "top.png");
    for screens in 1..=3 {
        home.set_scroll(-screen * 0.85 * screens as f32);
        settled(&shots, &format!("scrolled-{screens}.png"));
    }
    home.set_scroll(0.);

    for (name, row, index) in [
        ("focus-play.png", 0, 0),
        ("focus-pair.png", CONTINUE, 2),
        ("focus-list.png", ADDED, 4),
        ("focus-strip.png", NEXT, 1),
        ("focus-lead.png", TRENDING, 0),
    ] {
        focus(&shots, row, index);
        settled(&shots, name);
    }
    state.set_visible(false);
    home.set_scroll(0.);
    settled(&shots, "back-at-top.png");

    home.set_actions_open(true);
    settled(&shots, "tools.png");
    home.set_actions_open(false);

    let waiting = |row, title: &str| HomeRail {
        row,
        title: title.into(),
        loading: true,
        ..Default::default()
    };

    show_rails(
        ui,
        vec![
            waiting(ADDED, "Recently added"),
            waiting(TRENDING, "Trending"),
            waiting(MOVIES, "Movies"),
        ],
    );
    settled(&shots, "loading.png");
    show_rails(
        ui,
        vec![
            HomeRail {
                kind: 1,
                empty: "Start watching something and it shows up here.".into(),
                ..waiting(CONTINUE, "Continue watching")
            },
            HomeRail {
                kind: 2,
                loading: false,
                failed: true,
                empty: "Airing times are unavailable right now.".into(),
                ..waiting(NEXT, "Airing next")
            },
        ],
    );
    settled(&shots, "empty.png");

    let long = Episode {
        series: LONG_NAME.into(),
        ..episodes()[0].clone()
    };

    show_rails(
        ui,
        vec![
            rail(1, CONTINUE, "Continue watching", vec![long]),
            shelf(
                ADDED,
                LONG_NAME,
                vec![Poster {
                    title: LONG_NAME.into(),
                    ..posters(1)[0].clone()
                }],
            ),
        ],
    );
    show_features(
        ui,
        vec![Slide {
            title: LONG_NAME.into(),
            ..slides()[0].clone()
        }],
    );
    settled(&shots, "single.png");
    home.set_scroll(-screen * 0.85);
    settled(&shots, "single-scrolled.png");
    home.set_scroll(0.);

    full_home(ui);
    home.set_backdrop_enabled(false);
    settled(&shots, "no-backdrop.png");
    home.set_backdrop_enabled(true);
    show_features(
        ui,
        vec![Slide {
            banner: Image::default(),
            ..slides()[0].clone()
        }],
    );
    settled(&shots, "cover-only.png");
    home.set_no_sources(true);
    show_features(ui, vec![Slide::default()]);
    show_rails(ui, Vec::new());
    settled(&shots, "first-steps.png");
}

#[test]
#[ignore = "renders the Magazine Home into AKARU_REVIEW_SHOTS"]
fn review_magazine_small() {
    magazine_shots(PhysicalSize::new(1024, 640), NavigationPosition::Style);
}

#[test]
#[ignore = "renders the Magazine Home into AKARU_REVIEW_SHOTS"]
fn review_magazine_regular() {
    magazine_shots(WINDOW, NavigationPosition::Style);
}

#[test]
#[ignore = "renders the Magazine Home into AKARU_REVIEW_SHOTS"]
fn review_magazine_wide() {
    magazine_shots(PhysicalSize::new(1920, 1080), NavigationPosition::Style);
}

#[test]
#[ignore = "renders the Magazine Home into AKARU_REVIEW_SHOTS"]
fn review_magazine_beside_a_left_bar() {
    magazine_shots(PhysicalSize::new(1441, 900), NavigationPosition::Left);
}

#[test]
#[ignore = "renders the Magazine Home into AKARU_REVIEW_SHOTS"]
fn review_magazine_huge() {
    magazine_shots(PhysicalSize::new(3840, 2160), NavigationPosition::Style);
}
