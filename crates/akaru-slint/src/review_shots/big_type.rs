use std::{cell::RefCell, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use akaru_app::ProfileSettings;
use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, Rgb8Pixel, Rgba8Pixel,
    SharedPixelBuffer, VecModel, Weak,
    platform::{PointerEventButton, WindowEvent},
};

use super::{
    Shots,
    browse::{picture, posters},
    find::labelled,
    motion::motion_shots,
    rail, review_window, still, wide,
};
use crate::{
    AppWindow, BackdropSpotlightData, Episode, FocusState, HomeData, HomeRail, Ids, LibrariesData,
    Motion, MusicData, NavState, Navigation, NavigationEdge, PageKind, SettingsData, ShellLayout,
    Slide, TitleMenu, appearance, styles,
};

const REGULAR: PhysicalSize = PhysicalSize::new(1440, 900);

const LIBRARIES: i32 = 1;
const DOWNLOADS: i32 = 21;
const NOTIFICATIONS: i32 = 36;

const WORDS: [(&str, i32, i32, &str, f32); 9] = [
    ("Glass Harbor", 1, 4, "Golden Light", 0.52),
    ("Night Train", 2, 2, "Bogus Booty", 0.34),
    ("The Last Gate", 1, 15, "Loud Night", 0.0),
    ("Return of Kings", 0, 0, "Return of Kings", 0.3),
    (
        "Fantasy and Ash",
        1,
        1,
        "Whisper, Chant, Prayer, Awaken",
        0.63,
    ),
    (
        "That Quiet Year I Spent as a Lighthouse Keeper and Everything That Came After",
        1,
        12,
        "The Longest Episode Name Anybody Has Ever Tried to Fit Beside a Progress Bar",
        0.9,
    ),
    ("Our Planet", 1, 7, "Fresh Water", 0.0),
    ("Orbit of Ash", 1, 8, "Low Orbit", 0.1),
    ("Harbor Lights", 3, 1, "First Snow", 0.2),
];

fn words(count: usize) -> Vec<Episode> {
    WORDS
        .iter()
        .take(count)
        .enumerate()
        .map(
            |(index, (series, season, episode, title, progress))| Episode {
                backdrop_url: format!("h{}", index % 3).into(),
                ..wide(
                    index as i32 + 1,
                    series,
                    *season,
                    *episode,
                    title,
                    *progress,
                )
            },
        )
        .collect()
}

fn banner(url: &str) -> Image {
    picture(url, || {
        still(url.trim_start_matches('h').parse::<u8>().unwrap_or(0) * 80 + 30)
    })
}

fn feature() -> Slide {
    Slide {
        id: 1,
        title: "Glass Harbor".into(),
        episodes: "2016 · 2 seasons".into(),
        genres: super::strings(&["Action", "Horror", "Mystery"]),
        banner: banner("h0"),
        has_banner: true,
        ..Default::default()
    }
}

fn fill(ui: &AppWindow, episodes: Vec<Episode>) -> Rc<RefCell<Vec<i32>>> {
    let row = ui.global::<Ids>().get_home_continue_row();
    let home = ui.global::<HomeData>();
    let followed = Rc::new(RefCell::new(Vec::new()));

    styles::apply(ui, styles::of("big-type"));
    ui.global::<ShellLayout>().set_look("big-type".into());
    ui.set_page(PageKind::Home);
    home.set_managed_layout(true);
    home.set_lead_continue(true);
    home.set_banner(banner("h0"));
    home.set_play_label("Resume S1 E4".into());
    ui.global::<BackdropSpotlightData>().set_item(feature());
    home.set_continue_watching(ModelRc::new(VecModel::from(episodes.clone())));
    home.set_rails(ModelRc::new(VecModel::from(vec![
        rail(1, row, "Continue watching", episodes),
        HomeRail {
            kind: 3,
            row: 5,
            title: "Recently added".into(),
            posters: ModelRc::new(VecModel::from(posters(14))),
            ..Default::default()
        },
        HomeRail {
            row: 6,
            title: "Trending".into(),
            loading: true,
            ..Default::default()
        },
        HomeRail {
            row: 7,
            title: "Movies".into(),
            empty: "No movies yet.".into(),
            ..Default::default()
        },
    ])));

    let weak: Weak<AppWindow> = ui.as_weak();
    let log = followed.clone();

    home.on_follow(move |id| {
        log.borrow_mut().push(id);
        weak.unwrap()
            .global::<HomeData>()
            .set_banner(banner(&format!("h{}", (id - 1) % 3)));
    });

    let weak = ui.as_weak();

    home.on_turn_lead(move || {
        let ui = weak.unwrap();
        let home = ui.global::<HomeData>();
        let next = home.get_lead_first() + home.get_lead_count();
        let total = slint::Model::row_count(&home.get_continue_watching()) as i32;

        home.set_lead_first(if next < total { next } else { 0 });
    });

    followed
}

fn stage(size: PhysicalSize, episodes: Vec<Episode>) -> (Shots, Rc<RefCell<Vec<i32>>>) {
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);

    let followed = fill(&ui, episodes);
    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };

    rest(&shots);
    (shots, followed)
}

fn rest(shots: &Shots) {
    for _ in 0..8 {
        shots.advance(Duration::from_millis(300));
    }
}

fn focus(ui: &AppWindow, row: i32, index: i32) {
    let state = ui.global::<FocusState>();

    state.set_section(ui.global::<Ids>().get_home());
    state.set_row(row);
    state.set_item(index);
    state.set_index(index);
    state.set_visible(index >= 0);
}

fn point(shots: &Shots, x: f32, y: f32) {
    shots.ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
    shots.pump.step();
}

fn click(shots: &Shots, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;

    point(shots, x, y);
    for event in [
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        shots.ui.window().dispatch_event(event);
        shots.pump.step();
    }
}

fn frames_while_waiting(shots: &Shots) -> usize {
    let mut frames = 0;

    for _ in 0..100 {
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

fn pictures(size: PhysicalSize) {
    let shots = motion_shots(&format!("big-type-{}", size.width), size).unwrap();
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();
    let row = ui.global::<Ids>().get_home_continue_row();

    fill(ui, words(9));
    shots.strip("enter", 6);
    shots.take("full.png");
    focus(ui, row, 2);
    shots.strip("select", 8);
    shots.take("focus.png");
    focus(ui, row, home.get_lead_count());
    shots.take("focus-more.png");
    home.invoke_turn_lead();
    focus(ui, row, 0);
    shots.take("second-page.png");
    focus(ui, 5, 1);
    shots.take("focus-shelf.png");
    focus(ui, row, -1);
    home.set_scroll(-(size.height as f32) * 0.9);
    shots.take("scrolled.png");
    home.set_scroll(0.0);
    home.set_lead_first(0);
    point(&shots, 200.0, size.height as f32 * 0.42);
    shots.take("hover.png");
    ui.global::<NavState>().set_more_open(true);
    shots.strip("menu-open", 8);
    shots.take("menu.png");
    ui.global::<NavState>().set_more_focus(DOWNLOADS);
    shots.take("menu-tools.png");
    ui.global::<NavState>().set_more_open(false);
    shots.strip("menu-close", 5);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Left);
    shots.take("left.png");
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    home.set_continue_watching(ModelRc::new(VecModel::from(words(1))));
    shots.take("one.png");
    home.set_continue_watching(ModelRc::default());
    shots.take("nothing-to-continue.png");
    ui.global::<BackdropSpotlightData>()
        .set_item(Slide::default());
    shots.take("no-feature.png");
    home.set_no_sources(true);
    home.set_rails(ModelRc::default());
    shots.take("first-steps.png");
}

#[test]
#[ignore = "renders the Big type Home into AKARU_REVIEW_SHOTS"]
fn review_big_type_wide() {
    pictures(PhysicalSize::new(1920, 1080));
}

#[test]
#[ignore = "renders the Big type Home into AKARU_REVIEW_SHOTS"]
fn review_big_type_regular() {
    pictures(REGULAR);
}

#[test]
#[ignore = "renders the Big type Home into AKARU_REVIEW_SHOTS"]
fn review_big_type_compact() {
    pictures(PhysicalSize::new(1024, 640));
}

#[test]
#[ignore = "renders the Big type Home into AKARU_REVIEW_SHOTS"]
fn review_big_type_extremes() {
    let size = PhysicalSize::new(3840, 2160);
    let shots = motion_shots("big-type-3840", size).unwrap();

    fill(&shots.ui, words(9));
    shots.take("full.png");
}

#[test]
#[ignore = "renders the Big type Home into AKARU_REVIEW_SHOTS"]
fn review_big_type_at_five_times_zoom() {
    let size = PhysicalSize::new(384, 216);
    let shots = motion_shots("big-type-384", size).unwrap();

    fill(&shots.ui, words(9));
    shots.take("full.png");
}

#[test]
fn the_picture_follows_a_title_only_after_the_pointer_rests_on_it() {
    let (shots, followed) = stage(REGULAR, words(3));

    followed.borrow_mut().clear();
    point(&shots, 300.0, 455.0);
    shots.advance(Duration::from_millis(40));
    point(&shots, 300.0, 880.0);
    rest(&shots);

    assert!(followed.borrow().is_empty(), "a passing pointer moved it");

    point(&shots, 300.0, 455.0);
    rest(&shots);

    assert!(!followed.borrow().is_empty());
}

#[test]
fn a_title_plays_and_its_details_open() {
    let (shots, _) = stage(REGULAR, words(1));
    let home = shots.ui.global::<HomeData>();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let played = calls.clone();
    let opened = calls.clone();

    home.on_open_episode(move |id| played.borrow_mut().push(("play", id)));
    home.on_open_title(move |id| opened.borrow_mut().push(("details", id)));
    for y in (100..560).step_by(8) {
        click(&shots, 230.0, y as f32);
    }

    let calls = calls.borrow();

    assert!(calls.contains(&("play", 1)));
    assert!(calls.contains(&("details", 1)));
}

#[test]
fn a_resting_big_type_home_draws_nothing() {
    let (shots, _) = stage(REGULAR, words(9));

    assert!(!shots.ui.window().has_active_animations());
    assert_eq!(frames_while_waiting(&shots), 0);
}

#[test]
fn reduced_motion_changes_the_title_without_moving_anything() {
    let (shots, followed) = stage(REGULAR, words(9));
    let row = shots.ui.global::<Ids>().get_home_continue_row();

    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    rest(&shots);
    followed.borrow_mut().clear();
    focus(&shots.ui, row, 2);
    shots.advance(Duration::from_millis(16));
    shots.advance(Duration::from_millis(16));

    assert!(!followed.borrow().is_empty());
    assert!(followed.borrow().iter().all(|&id| id == 3));
    assert!(!shots.ui.window().has_active_animations());
    assert_eq!(frames_while_waiting(&shots), 0);
}

#[test]
fn one_title_has_no_second_page() {
    let (shots, _) = stage(REGULAR, words(1));
    let home = shots.ui.global::<HomeData>();

    assert_eq!(home.get_lead_count(), 1);
}

#[test]
fn the_list_turns_its_pages_and_returns_to_the_first() {
    let (shots, _) = stage(REGULAR, words(9));
    let home = shots.ui.global::<HomeData>();
    let page = home.get_lead_count();

    assert!((3..9).contains(&page));

    home.invoke_turn_lead();
    rest(&shots);

    assert_eq!(home.get_lead_first(), page);
    assert_eq!(home.get_lead_count(), page.min(9 - page));

    while home.get_lead_first() > 0 {
        home.invoke_turn_lead();
        rest(&shots);
    }

    assert_eq!(home.get_lead_count(), page);
}

#[test]
fn a_long_title_ends_before_the_edge_of_the_page() {
    let size = PhysicalSize::new(1024, 640);
    let (shots, _) = stage(size, words(6).split_off(5));

    shots.ui.global::<HomeData>().set_backdrop_enabled(false);
    rest(&shots);

    let pixels = shots.pump.pixels.borrow();
    let width = size.width as usize;

    let edge = |x: usize| (180..420).any(|y| pixels[y * width + x].r > 24);

    assert!((60..960).any(edge), "the title is drawn");
    assert!(!(990..1024).any(edge), "the title runs into the margin");
}

fn flat(brightness: u8) -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(480, 270);

    pixels
        .make_mut_slice()
        .fill(Rgba8Pixel::new(brightness, brightness, brightness, 255));

    Image::from_rgba8(pixels)
}

fn luminance(pixel: &Rgb8Pixel) -> f32 {
    let linear = |channel: u8| {
        let part = f32::from(channel) / 255.0;

        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };

    0.2126 * linear(pixel.r) + 0.7152 * linear(pixel.g) + 0.0722 * linear(pixel.b)
}

fn contrast(shots: &Shots, columns: Range<usize>, lines: Range<usize>) -> f32 {
    let pixels = shots.pump.pixels.borrow();
    let width = shots.size.width as usize;

    let (dark, light) = lines
        .flat_map(|y| columns.clone().map(move |x| y * width + x))
        .map(|at| luminance(&pixels[at]))
        .fold((1.0_f32, 0.0_f32), |(dark, light), value| {
            (dark.min(value), light.max(value))
        });

    (light + 0.05) / (dark + 0.05)
}

fn assert_second_title_readable(shots: &Shots) {
    for from in (70..1000).step_by(90) {
        let reached = contrast(shots, from..from + 90, 290..350);

        assert!(reached >= 3.0, "only {reached:.2} at {from}");
    }
}

fn long_words() -> Vec<Episode> {
    let mut titles: Vec<Episode> = words(6).into_iter().rev().collect();

    titles[1].series = titles[0].series.clone();
    titles
}

fn wear_paper(shots: &Shots) {
    let mut settings = ProfileSettings::default();

    settings.appearance.style = "big-type".into();
    appearance::choose_theme(&mut settings, "paper", &[]);
    appearance::apply(&shots.ui, &settings, &[]);
}

#[test]
fn an_unselected_title_stays_readable_over_a_white_picture() {
    let (shots, _) = stage(REGULAR, long_words());

    shots.ui.global::<HomeData>().set_banner(flat(255));
    rest(&shots);

    assert_second_title_readable(&shots);
}

#[test]
fn an_unselected_title_stays_readable_on_paper_over_any_picture() {
    let (shots, _) = stage(REGULAR, long_words());

    wear_paper(&shots);

    for brightness in [0, 255] {
        shots.ui.global::<HomeData>().set_banner(flat(brightness));
        rest(&shots);

        assert_second_title_readable(&shots);
    }
}

#[test]
fn the_word_under_a_spotlight_is_dark_on_paper() {
    let (shots, _) = stage(REGULAR, words(3));

    wear_paper(&shots);
    shots.ui.set_page(PageKind::Libraries);
    rest(&shots);

    let word = labelled(&shots.ui, "Browse library");
    let columns = word.origin.x as usize..(word.origin.x + word.size.width) as usize;
    let lines = word.origin.y as usize..(word.origin.y + word.size.height) as usize;

    let reached = contrast(&shots, columns, lines);

    assert!(reached >= 4.5, "only {reached:.2}");
}

#[test]
fn the_picture_behind_the_libraries_fades_without_an_edge() {
    let (shots, _) = stage(REGULAR, words(3));

    shots.ui.global::<LibrariesData>().set_banner(flat(255));
    shots.ui.set_page(PageKind::Libraries);
    rest(&shots);

    let pixels = shots.pump.pixels.borrow();
    let width = REGULAR.width as usize;

    let shades: Vec<u8> = (100..890).map(|y| pixels[y * width + 10].g).collect();

    assert!(shades.iter().any(|&shade| shade > 10), "no picture");

    for (line, pair) in shades.windows(2).enumerate() {
        assert!(pair[0].abs_diff(pair[1]) <= 8, "{pair:?} at {}", line + 100);
    }
}

fn brightest(shots: &Shots) -> u8 {
    let pixels = shots.pump.pixels.borrow();
    let width = shots.size.width as usize;

    (200..260)
        .flat_map(|y| (1150..1250).map(move |x| y * width + x))
        .map(|at| pixels[at].g)
        .max()
        .unwrap_or_default()
}

fn assert_picture(shots: &Shots, seen: bool) {
    shots.ui.global::<HomeData>().set_banner(flat(255));
    rest(shots);

    let home = brightest(shots);

    open_menu(shots);

    let menu = brightest(shots);

    shots.ui.global::<NavState>().set_more_open(false);
    rest(shots);

    assert_eq!((home > 40, menu > 40), (seen, seen), "{home} {menu}");
}

#[test]
fn a_hidden_title_does_not_show_its_picture() {
    let (shots, followed) = stage(REGULAR, words(3));
    let menu = shots.ui.global::<TitleMenu>();

    assert_picture(&shots, true);

    followed.borrow_mut().clear();
    menu.on_hidden(|_, _, _, _| true);
    menu.set_revision(menu.get_revision() + 1);
    assert_picture(&shots, false);

    assert!(followed.borrow().is_empty());

    menu.on_hidden(|_, _, _, _| false);
    menu.set_revision(menu.get_revision() + 1);
    rest(&shots);
    assert_picture(&shots, true);
}

#[test]
fn an_unwatched_episode_does_not_show_its_picture_while_spoilers_are_hidden() {
    let mut titles = words(3);

    for title in &mut titles {
        title.unseen = true;
    }

    let (shots, _) = stage(REGULAR, titles);

    assert_picture(&shots, true);

    shots
        .ui
        .global::<SettingsData>()
        .set_hide_spoiler_thumbnails(true);
    assert_picture(&shots, false);
}

fn open_menu(shots: &Shots) {
    click(shots, 80.0, 43.0);
    rest(shots);

    assert!(shots.ui.global::<NavState>().get_more_open());
}

#[test]
fn the_word_keeps_the_name_of_the_page_while_a_panel_is_open() {
    let (shots, _) = stage(REGULAR, words(3));

    shots.ui.set_rail_current(NOTIFICATIONS);
    rest(&shots);

    let word = labelled(&shots.ui, "Home");

    assert!(word.origin.x < 80.0 && word.origin.y < 60.0, "{word:?}");
}

#[test]
fn the_word_at_the_top_opens_the_menu_and_a_place_leaves_it() {
    let (shots, _) = stage(REGULAR, words(3));
    let nav = shots.ui.global::<NavState>();
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let log = chosen.clone();

    shots.ui.on_navigate(move |key| log.borrow_mut().push(key));
    open_menu(&shots);

    assert_eq!(nav.get_more_focus(), 0);

    let library_line = (110..500).step_by(6).find(|&y| {
        point(&shots, 90.0, y as f32);
        nav.get_more_focus() == LIBRARIES
    });

    click(
        &shots,
        90.0,
        library_line.expect("Libraries is drawn") as f32,
    );

    assert_eq!(*chosen.borrow(), [LIBRARIES]);
    assert!(!nav.get_more_open());
}

#[test]
fn an_open_menu_rests_and_a_click_beside_it_closes_it() {
    let (shots, _) = stage(REGULAR, words(3));

    open_menu(&shots);

    assert!(!shots.ui.window().has_active_animations());
    assert_eq!(frames_while_waiting(&shots), 0);

    click(&shots, 720.0, 300.0);
    rest(&shots);

    assert!(!shots.ui.global::<NavState>().get_more_open());
}

#[test]
fn the_menu_ends_above_the_small_music_player() {
    let (shots, _) = stage(REGULAR, words(3));
    let music = shots.ui.global::<MusicData>();

    music.set_visible(true);
    music.set_video(false);
    open_menu(&shots);

    let profile = shots.ui.global::<Navigation>().get_profile().name;
    let last = if profile.is_empty() {
        labelled(&shots.ui, "Profile")
    } else {
        labelled(&shots.ui, &profile)
    };
    let player = labelled(&shots.ui, "Open now playing");

    assert!(
        last.origin.y + last.size.height <= player.origin.y,
        "{last:?} {player:?}"
    );
}

#[test]
fn a_very_narrow_window_keeps_its_tools_in_the_menu() {
    let folded = |size| {
        let (shots, _) = stage(size, words(3));

        shots.ui.global::<Navigation>().get_tools_in_menu()
    };

    assert!(folded(PhysicalSize::new(384, 216)));
    assert!(!folded(REGULAR));
}
