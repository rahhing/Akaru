use std::{path::PathBuf, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, Rgba8Pixel, SharedPixelBuffer,
    VecModel, Weak,
    platform::{PointerEventButton, WindowEvent},
};

use super::{Shots, motion::motion_shots, rail, reading_art, review_window, still, strings, wide};
use crate::{
    AppWindow, BackdropSpotlightData, Episode, HomeData, HomeRail, Ids, LibrariesData, LibraryData,
    LibraryTile, Motion, NavigationEdge, PageKind, Poster, ShellLayout, Slide,
};

const SHOWS: [(&str, i32, i32, &str, f32); 6] = [
    ("Glass Harbor", 2, 2, "Golden Light", 0.38),
    ("Night Train", 1, 15, "Bogus Booty", 0.34),
    ("The Last Gate", 1, 6, "Loud Night", 0.5),
    ("Return of Kings", 2, 7, "Kickdown", 0.3),
    (
        "Fantasy and Ash",
        1,
        1,
        "Whisper, Chant, Prayer, Awaken",
        0.63,
    ),
    ("Our Planet", 1, 7, "Fresh Water", 0.0),
];

pub(super) fn picture(name: &str, fallback: impl FnOnce() -> Image) -> Image {
    let Some(folder) = std::env::var_os("AKARU_REVIEW_ART") else {
        return fallback();
    };
    let art = image::open(PathBuf::from(folder).join(format!("{name}.jpg")))
        .unwrap()
        .into_rgba8();

    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        art.as_raw(),
        art.width(),
        art.height(),
    ))
}

pub(super) fn slides() -> Vec<Slide> {
    ["Glass Harbor", "Night Train", "The Last Gate"]
        .iter()
        .enumerate()
        .map(|(index, title)| Slide {
            id: index as i32 + 1,
            title: (*title).into(),
            banner: picture(&format!("h{index}"), || still(index as u8 * 80 + 30)),
            cover: picture(&format!("p{index}"), || reading_art(index as u8 * 80 + 30)),
            has_banner: true,
            episodes: "2016 · 2 seasons".into(),
            genres: strings(&["Action", "Horror", "Mystery"]),
            synopsis: "For one quiet harbor town, and at least forty other places along the coast, the light in the tower comes back on as the strangest surprise of the year.".into(),
            ..Default::default()
        })
        .collect()
}

pub(super) fn posters(count: usize) -> Vec<Poster> {
    (0..count)
        .map(|index| Poster {
            id: index as i32 + 1,
            title: SHOWS[index % SHOWS.len()].0.into(),
            format_line: "2024 · Show".into(),
            cover: picture(&format!("p{}", index % 14), || {
                reading_art((index * 67 % 255) as u8)
            }),
            ..Default::default()
        })
        .collect()
}

pub(super) fn episodes() -> Vec<Episode> {
    SHOWS
        .iter()
        .enumerate()
        .map(|(index, (series, season, episode, title, progress))| {
            let id = index as i32 + 1;

            Episode {
                thumbnail: picture(&format!("s{index}"), || still(index as u8 * 40)),
                ..wide(id, series, *season, *episode, title, *progress)
            }
        })
        .collect()
}

pub(super) fn feature(ui: &AppWindow, slides: &[Slide], index: usize) {
    let home = ui.global::<HomeData>();
    let spotlight = ui.global::<BackdropSpotlightData>();
    let near = |step: usize| slides[(index + step) % slides.len()].banner.clone();

    home.set_play_label(["Resume S1 E4", "Play", "Resume episode 9"][index % 3].into());
    home.set_banner(slides[index].banner.clone());
    spotlight.set_count(slides.len() as i32);
    spotlight.set_index(index as i32);
    if slides.len() > 1 {
        home.set_previous_banner(near(slides.len() - 1));
        home.set_next_banner(near(1));
    }
    spotlight.set_item(slides[index].clone());
}

pub(super) fn show_features(ui: &AppWindow, slides: Vec<Slide>) {
    let slides = Rc::new(slides);
    let spotlight = ui.global::<BackdropSpotlightData>();
    let weak: Weak<AppWindow> = ui.as_weak();
    let shown = slides.clone();

    spotlight.on_choose(move |index| {
        feature(&weak.unwrap(), &shown, index as usize);
    });

    let weak = ui.as_weak();
    let shown = slides.clone();

    spotlight.on_advance(move || {
        let ui = weak.unwrap();
        let index = ui.global::<BackdropSpotlightData>().get_index() as usize;

        feature(&ui, &shown, (index + 1) % shown.len());
    });
    feature(ui, &slides, 0);
}

pub(super) fn fill_home(ui: &AppWindow) {
    let ids = ui.global::<Ids>();
    let home = ui.global::<HomeData>();

    home.set_managed_layout(true);
    home.set_lead_continue(true);
    home.set_continue_watching(ModelRc::new(VecModel::from(episodes())));
    home.set_rails(ModelRc::new(VecModel::from(vec![
        rail(
            1,
            ids.get_home_continue_row(),
            "Continue watching",
            episodes(),
        ),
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
    ])));
    show_features(ui, slides());
}

fn fill_libraries(ui: &AppWindow) {
    let libraries = ui.global::<LibrariesData>();
    let library = ui.global::<LibraryData>();
    let names = ["Movies", "TV Shows", "Anime", "Documentaries", "Family"];
    let tiles = names.iter().enumerate().map(|(index, name)| LibraryTile {
        key: index as i32,
        name: (*name).into(),
        detail: format!("{} titles", (index + 1) * 24).into(),
        source: "Living room".into(),
        artwork: picture(&format!("s{index}"), || still(index as u8 * 40)),
        ..Default::default()
    });

    libraries.set_heading("Libraries".into());
    libraries.set_tiles(ModelRc::new(VecModel::from(tiles.collect::<Vec<_>>())));
    library.set_name("Movies".into());
    library.set_count("60 titles".into());
    library.set_searchable(true);
    library.set_sorts(strings(&["Title", "Recently added", "Release year"]));
    library.set_posters(ModelRc::new(VecModel::from(posters(60))));
}

pub(super) fn fill_discover(ui: &AppWindow) {
    ui.set_slides(ModelRc::new(VecModel::from(slides())));
    ui.set_genres(strings(&[
        "All",
        "Action",
        "Adventure",
        "Comedy",
        "Drama",
        "Fantasy",
        "Mystery",
    ]));
    ui.set_trending(ModelRc::new(VecModel::from(posters(14))));
    ui.set_aired(ModelRc::new(VecModel::from(episodes())));
}

pub(super) fn settled(shots: &Shots, name: &str) {
    for _ in 0..6 {
        shots.advance(Duration::from_millis(350));
    }
    shots.take(name);
}

fn home_shots(size: PhysicalSize) {
    let shots = motion_shots(&format!("browse-{}", size.width), size).unwrap();
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();

    crate::smart_backdrop::bind(ui);
    ui.set_page(PageKind::Home);
    fill_home(ui);
    shots.strip("home-enter", 14);
    settled(&shots, "home.png");

    ui.global::<BackdropSpotlightData>().invoke_choose(1);
    shots.strip("home-slide", 14);
    settled(&shots, "home-second.png");

    home.set_actions_open(true);
    shots.strip("tools-open", 8);
    settled(&shots, "home-tools.png");
    home.set_actions_open(false);
    shots.strip("tools-close", 5);

    home.set_scroll(-(size.height as f32) * 0.62);
    settled(&shots, "home-scrolled.png");
    home.set_scroll(0.);

    home.set_panel(2);
    home.set_panel_rows(ModelRc::new(VecModel::from(vec![
        crate::MenuRow {
            label: "Weekend films".into(),
            ..Default::default()
        };
        4
    ])));
    shots.strip("panel-open", 8);
    settled(&shots, "home-panel.png");
    home.set_panel(0);
    shots.strip("panel-close", 5);
}

fn list_shots(size: PhysicalSize) {
    let shots = motion_shots(&format!("browse-{}", size.width), size).unwrap();
    let ui = &shots.ui;

    crate::smart_backdrop::bind(ui);
    show_features(ui, slides());
    feature(ui, &slides(), 1);
    fill_libraries(ui);
    ui.global::<LibrariesData>()
        .set_banner(slides()[1].banner.clone());
    ui.global::<LibraryData>()
        .set_banner(slides()[1].banner.clone());
    ui.set_page(PageKind::Libraries);
    settled(&shots, "libraries.png");
    ui.set_page(PageKind::Library);
    shots.strip("library-enter", 10);
    settled(&shots, "library.png");
    ui.global::<LibraryData>().set_scroll(-420.);
    settled(&shots, "library-scrolled.png");

    fill_discover(ui);
    ui.set_page(PageKind::Discover);
    settled(&shots, "discover.png");
    ui.set_tab(1);
    settled(&shots, "discover-schedule.png");
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_home_wide() {
    home_shots(PhysicalSize::new(1920, 1080));
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_home_regular() {
    home_shots(PhysicalSize::new(1440, 900));
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_home_compact() {
    home_shots(PhysicalSize::new(1024, 640));
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_list_wide() {
    list_shots(PhysicalSize::new(1920, 1080));
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_list_regular() {
    list_shots(PhysicalSize::new(1440, 900));
}

#[test]
#[ignore = "renders the browsing pages into AKARU_REVIEW_SHOTS"]
fn review_browse_list_compact() {
    list_shots(PhysicalSize::new(1024, 640));
}

#[test]
#[ignore = "renders Home beside every navigation edge into AKARU_REVIEW_SHOTS"]
fn review_browse_edges() {
    let shots = motion_shots("browse-edges", PhysicalSize::new(1440, 900)).unwrap();
    let ui = &shots.ui;

    crate::smart_backdrop::bind(ui);
    ui.set_page(PageKind::Home);
    fill_home(ui);
    for (edge, name) in [
        (NavigationEdge::Left, "home-left.png"),
        (NavigationEdge::Right, "home-right.png"),
        (NavigationEdge::Bottom, "home-bottom.png"),
    ] {
        ui.global::<ShellLayout>().set_edge(edge);
        settled(&shots, name);
    }
}

#[test]
#[ignore = "renders Home in a very wide window into AKARU_REVIEW_SHOTS"]
fn review_browse_home_large() {
    let shots = motion_shots("browse-2560", PhysicalSize::new(2560, 1440)).unwrap();

    crate::smart_backdrop::bind(&shots.ui);
    shots.ui.set_page(PageKind::Home);
    fill_home(&shots.ui);
    settled(&shots, "home.png");
}

#[test]
#[ignore = "renders quiet Home states into AKARU_REVIEW_SHOTS"]
fn review_home_without_artwork() {
    let size = PhysicalSize::new(1440, 900);
    let shots = motion_shots("browse-1440", size).unwrap();
    let ui = &shots.ui;

    ui.set_page(PageKind::Home);
    fill_home(ui);
    show_features(
        ui,
        vec![Slide {
            banner: Image::default(),
            ..slides()[0].clone()
        }],
    );
    shots.take("home-cover-only.png");
    show_features(
        ui,
        vec![Slide {
            banner: Image::default(),
            cover: Image::default(),
            ..slides()[0].clone()
        }],
    );
    shots.take("home-no-artwork.png");
    show_features(ui, vec![Slide::default()]);
    shots.take("home-no-feature.png");
    ui.global::<HomeData>().set_no_sources(true);
    ui.global::<HomeData>()
        .set_rails(ModelRc::new(VecModel::default()));
    shots.take("home-first-steps.png");
}

pub(super) fn click(shots: &Shots, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        shots.ui.window().dispatch_event(event);
        shots.pump.step();
    }
}

fn stage() -> Shots {
    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.set_page(PageKind::Home);
    fill_home(&ui);
    pump.step();
    pump.step();

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };

    shots.advance(Duration::from_secs(2));
    shots
}

fn slide_index(shots: &Shots) -> i32 {
    shots.ui.global::<BackdropSpotlightData>().get_index()
}

#[test]
fn home_slides_turn_by_edge_click_drag_and_timer() {
    let shots = stage();

    click(&shots, 1425., 300.);

    assert_eq!(slide_index(&shots), 1);

    shots.advance(Duration::from_secs(1));
    click(&shots, 15., 300.);

    assert_eq!(slide_index(&shots), 0);

    shots.advance(Duration::from_secs(1));

    let button = PointerEventButton::Left;
    let at = |x| LogicalPosition::new(x, 300.);

    for event in [
        WindowEvent::PointerPressed {
            position: at(900.),
            button,
        },
        WindowEvent::PointerMoved { position: at(760.) },
        WindowEvent::PointerReleased {
            position: at(700.),
            button,
        },
    ] {
        shots.ui.window().dispatch_event(event);
        shots.pump.step();
    }

    assert_eq!(slide_index(&shots), 1);

    shots.advance(Duration::from_secs(10));

    assert_eq!(slide_index(&shots), 1, "a hovered slide stays");

    shots.ui.window().dispatch_event(WindowEvent::PointerExited);
    shots.pump.step();
    shots.advance(Duration::from_secs(10));

    assert_eq!(slide_index(&shots), 2);

    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    shots.pump.step();
    shots.advance(Duration::from_secs(10));

    assert_eq!(slide_index(&shots), 2, "reduced motion stops the timer");
}

#[test]
fn home_slide_buttons_play_and_open_the_shown_title() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();
    let played = Rc::new(std::cell::Cell::new(0));
    let opened = Rc::new(std::cell::Cell::new(0));
    let plays = played.clone();
    let opens = opened.clone();

    home.on_play(move || plays.set(plays.get() + 1));
    home.on_open_title(move |id| opens.set(id));
    click(&shots, 140., 405.);

    assert_eq!((played.get(), opened.get()), (1, 0));

    click(&shots, 320., 405.);

    assert_eq!((played.get(), opened.get()), (1, 1));
}

#[test]
fn home_tools_open_from_one_button_and_close_outside() {
    let shots = stage();
    let home = shots.ui.global::<HomeData>();
    let panel = Rc::new(std::cell::Cell::new(0));
    let picked = panel.clone();

    home.on_open_panel(move |index| picked.set(index));
    click(&shots, 1364., 502.);

    assert!(home.get_actions_open());

    shots.advance(Duration::from_secs(1));
    click(&shots, 400., 700.);

    assert!(!home.get_actions_open());
    assert_eq!(panel.get(), 0);

    shots.advance(Duration::from_secs(1));
    click(&shots, 1364., 502.);
    shots.advance(Duration::from_secs(1));
    click(&shots, 1300., 550.);

    assert_eq!(panel.get(), 5);
    assert!(!home.get_actions_open());
}

#[test]
fn an_idle_home_only_redraws_for_its_slides() {
    let shots = stage();

    shots.advance(Duration::from_secs(2));
    shots.pump.step();

    assert!(!shots.ui.window().has_active_animations());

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

    assert_eq!(frames, 0, "Home redrew while nothing changed");
}

#[test]
fn the_caption_under_an_episode_opens_it_like_the_picture() {
    let shots = stage();
    let opened = Rc::new(std::cell::Cell::new(0));
    let opens = opened.clone();

    shots
        .ui
        .global::<HomeData>()
        .on_open_episode(move |id| opens.set(id));
    for y in [600., 728., 748.] {
        opened.set(0);
        click(&shots, 160., y);

        assert_eq!(opened.get(), 1, "the card at {y} did not open");
    }
}

#[test]
fn a_slide_without_a_cover_leaves_no_empty_box() {
    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);
    let spotlight = ui.global::<BackdropSpotlightData>();
    let red = {
        let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(80, 120);

        art.make_mut_slice().fill(Rgba8Pixel::new(240, 20, 20, 255));
        Image::from_rgba8(art)
    };
    let slide = |cover| Slide {
        id: 1,
        title: "Glass Harbor".into(),
        cover,
        ..Default::default()
    };

    let lit = || {
        let pixels = pump.pixels.borrow();
        let left = (size.width as f32 - ui.get_browsing_content_width()) as usize / 2;

        (110..400)
            .filter(|y| {
                let pixel = pixels[y * size.width as usize + left + 4];

                pixel.r > 12
            })
            .count()
    };

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.set_page(PageKind::Libraries);
    spotlight.set_item(slide(red));
    pump.run_for(Duration::from_millis(200));

    assert!(lit() > 100);

    spotlight.set_item(slide(Image::default()));
    pump.run_for(Duration::from_millis(200));

    assert!(lit() < 60, "an empty cover box is still drawn");
}
