use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel,
    platform::{PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::SlintContext,
};

use super::{
    Shots,
    browse::{episodes, feature, picture, posters, slides},
    rail, reading_art, review_window, still,
};
use crate::{
    AppWindow, BackdropSpotlightData, FocusState, HomeData, HomeRail, Ids, MosaicData, MosaicPlace,
    MosaicReading, Motion, MusicCardData, MusicData, NavigationEdge, PageKind, ShellLayout, styles,
};

const AIRING: i32 = 41;
const LONG: &str = "The Extraordinarily Long Chronicle of the Lighthouse Keepers and the Forty Harbors They Left Behind One Winter";

pub(super) struct Board {
    pub(super) shots: Shots,
    _context: SlintContext,
    pub(super) opened: Rc<RefCell<Vec<String>>>,
}

fn covers(row: i32, title: &str, count: usize) -> HomeRail {
    HomeRail {
        kind: 3,
        row,
        title: title.into(),
        posters: ModelRc::new(VecModel::from(posters(count))),
        ..Default::default()
    }
}

fn airing(count: usize) -> HomeRail {
    let mut upcoming = posters(count);

    for (index, poster) in upcoming.iter_mut().enumerate() {
        poster.status_label = format!("Episode {}", index + 3).into();
        poster.format_line = ["Today, 18:30", "Tomorrow, 01:00", "Fri, 17:00"][index % 3].into();
    }

    HomeRail {
        row: AIRING,
        title: "Airing next".into(),
        posters: ModelRc::new(VecModel::from(upcoming)),
        ..Default::default()
    }
}

fn waiting(row: i32, title: &str) -> HomeRail {
    HomeRail {
        row,
        title: title.into(),
        loading: true,
        ..Default::default()
    }
}

fn show_rails(ui: &AppWindow, rails: Vec<HomeRail>) {
    ui.global::<HomeData>()
        .set_rails(ModelRc::new(VecModel::from(rails)));
}

pub(super) fn show_everything(ui: &AppWindow) {
    let data = ui.global::<MosaicData>();
    let music = ui.global::<MusicData>();
    let mut later = episodes();

    later.rotate_left(5);
    show_rails(
        ui,
        vec![
            rail(1, 1, "Continue watching", episodes()),
            airing(8),
            rail(1, 2, "Next up", later),
            covers(3, "Recently added", 14),
            covers(4, "Trending", 14),
            covers(5, "Movies", 14),
            covers(6, "Shows", 9),
        ],
    );
    feature(ui, &slides(), 0);
    data.set_week_total(32);
    data.set_week_days(ModelRc::from([0.35, 0.6, 0.25, 0.8, 1.0, 0.5, 0.12]));
    data.set_reading(MosaicReading {
        title: "The Paper Garden".into(),
        detail: "Chapter 42 of 80".into(),
        cover: picture("p0", || reading_art(20)),
        progress: 0.52,
    });
    music.set_current(MusicCardData {
        title: "Night Train".into(),
        subtitle: "Harbor Lights".into(),
        image: picture("p13", || still(180)),
        ..Default::default()
    });
    music.set_visible(true);
}

fn choose(ui: &AppWindow) {
    styles::offer(ui);
    styles::apply(ui, styles::of("mosaic"));
    ui.global::<HomeData>().set_managed_layout(true);
    ui.global::<HomeData>().set_backdrop_enabled(true);
    ui.set_page(PageKind::Home);
    ui.set_rail_current(0);
}

fn dock(ui: &AppWindow) {
    let shell = ui.global::<ShellLayout>();

    shell.set_edge(NavigationEdge::Bottom);
    shell.set_look("mosaic".into());
}

pub(super) fn at_rest(shots: &Shots) {
    choose(&shots.ui);
    dock(&shots.ui);
    show_everything(&shots.ui);
    shots.take("mosaic");

    show_rails(
        &shots.ui,
        vec![waiting(1, "Recently added"), waiting(AIRING, "Airing next")],
    );
    shots.take("mosaic-waiting");

    shots.ui.global::<HomeData>().set_no_sources(true);
    show_rails(&shots.ui, Vec::new());
    shots.take("mosaic-empty");
}

impl Board {
    pub(super) fn new(width: u32, height: u32) -> Self {
        let board = Self::with_bar(NavigationEdge::Bottom, width, height);

        dock(&board.shots.ui);
        board.rest();
        board
    }

    fn with_bar(edge: NavigationEdge, width: u32, height: u32) -> Self {
        let (pump, ui, context) = review_window(width, height);
        let opened = Rc::new(RefCell::new(Vec::new()));
        let home = ui.global::<HomeData>();
        let note = |name: &'static str| {
            let opened = opened.clone();

            move |id: i32| opened.borrow_mut().push(format!("{name} {id}"))
        };

        home.on_open_episode(note("episode"));
        home.on_open_title(note("title"));
        home.on_open_library(note("library"));

        let week = note("week");
        let reading = note("reading");

        ui.global::<MosaicData>().on_open_week(move || week(0));
        ui.global::<MosaicData>()
            .on_open_reading(move || reading(0));
        ui.global::<ShellLayout>().set_edge(edge);
        choose(&ui);
        show_everything(&ui);

        let board = Self {
            shots: Shots {
                pump,
                ui,
                output: PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap_or_default()),
                size: PhysicalSize::new(width, height),
            },
            _context: context,
            opened,
        };

        board.rest();
        board
    }

    pub(super) fn rest(&self) {
        for _ in 0..8 {
            self.shots.advance(Duration::from_millis(180));
        }
    }

    pub(super) fn layout(&self) -> crate::MosaicBoard {
        let shell = self.shots.ui.global::<ShellLayout>();

        self.shots.ui.global::<MosaicData>().invoke_arrange(
            self.shots.ui.get_browsing_content_width(),
            self.shots.size.height as f32,
            shell.get_media_card_scale(),
        )
    }

    pub(super) fn origin(&self) -> (f32, f32) {
        let content = self.shots.ui.get_browsing_content_width();

        (
            (self.shots.size.width as f32 - content) / 2.0,
            self.shots.ui.global::<ShellLayout>().get_page_top() + 8.0,
        )
    }

    fn send(&self, event: WindowEvent) {
        self.shots.ui.window().dispatch_event(event);
        self.shots.pump.step();
    }

    fn point(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    }

    pub(super) fn click(&self, x: f32, y: f32) -> Vec<String> {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        self.point(x, y);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        self.opened.take()
    }

    fn open(&self, place: &MosaicPlace, across: f32, down: f32) -> Vec<String> {
        let (left, top) = self.origin();
        let home = self.shots.ui.global::<HomeData>();
        let scroll = (place.y - 40.0).max(0.0);

        home.set_scroll(-scroll);
        self.rest();
        self.click(
            left + place.x + place.width * across,
            top + place.y + place.height * down + home.get_scroll(),
        )
    }

    fn focus(&self, row: i32, index: i32) {
        let focus = self.shots.ui.global::<FocusState>();

        focus.set_section(self.shots.ui.global::<Ids>().get_home());
        focus.set_index(index);
        focus.set_item(index);
        focus.set_row(row);
        focus.set_visible(true);
        self.shots.pump.step();
    }
}

fn every_tile_opens_what_it_shows(width: u32, height: u32) {
    let board = Board::new(width, height);
    let layout = board.layout();
    let shelf = |index: usize| slint::Model::row_data(&layout.shelves, index).unwrap();

    assert_eq!(board.open(&shelf(0), 0.3, 0.3), ["episode 1"]);
    assert_eq!(board.open(&shelf(1), 0.6, 0.3).len(), 1);
    assert_eq!(board.open(&shelf(2), 0.5, 0.4), ["episode 6"]);
    assert_eq!(board.open(&layout.week, 0.5, 0.3), ["week 0"]);
    assert_eq!(board.open(&layout.reading, 0.7, 0.3), ["reading 0"]);
    assert_eq!(board.open(&layout.feature, 0.6, 0.3), ["title 1"]);

    board.open(&layout.music, 0.5, 0.5);

    assert!(board.shots.ui.global::<MusicData>().get_expanded());
}

#[test]
fn every_tile_opens_in_a_compact_window() {
    every_tile_opens_what_it_shows(1024, 640);
}

#[test]
fn every_tile_opens_in_a_regular_window() {
    every_tile_opens_what_it_shows(1440, 900);
}

#[test]
fn every_tile_opens_in_a_wide_window() {
    every_tile_opens_what_it_shows(1920, 1080);
}

#[test]
fn covers_reach_the_right_edge_of_their_mosaic_tile() {
    let board = Board::new(1440, 900);
    let layout = board.layout();
    let tiles: Vec<_> = slint::Model::iter(&layout.shelves)
        .skip(3)
        .filter(|tile| tile.cards > 1)
        .collect();

    assert!(!tiles.is_empty());

    for tile in tiles {
        let opened = board.open(&tile, 1.0 - 28.0 / tile.width, 76.0 / tile.height);

        assert_eq!(opened, [format!("title {}", tile.cards)]);
    }
}

#[test]
fn the_mosaic_keeps_up_with_what_home_holds() {
    let board = Board::new(1440, 900);
    let music = board.shots.ui.global::<MusicData>();
    let home = board.shots.ui.global::<HomeData>();
    let page = || {
        board.rest();
        board.shots.pump.pixels.borrow().clone()
    };
    let with_music = page();

    music.set_visible(false);

    let without_music = page();

    music.set_visible(true);

    let again = page();

    home.set_backdrop_enabled(false);
    show_rails(&board.shots.ui, vec![covers(3, "Recently added", 1)]);

    let single = page();

    assert!(with_music != without_music);
    assert!(with_music == again);
    assert!(single != again);
}

fn long_names_fit(width: u32, height: u32) {
    let board = Board::new(width, height);
    let mut episode = episodes().remove(0);
    let mut poster = airing(1);
    let mut title = posters(1).remove(0);

    episode.series = LONG.into();
    episode.title = LONG.into();
    title.title = LONG.into();
    title.status_label = "Episode 1200 · Dubbed".into();
    poster.posters = ModelRc::from([title]);
    show_rails(
        &board.shots.ui,
        vec![
            rail(1, 1, LONG, vec![episode.clone()]),
            poster,
            rail(1, 2, LONG, vec![episode]),
            covers(3, LONG, 1),
        ],
    );
    board.rest();

    if !board.shots.output.as_os_str().is_empty() {
        board.shots.take(&format!("mosaic-long-{width}.png"));
    }

    let layout = board.layout();
    let lead = slint::Model::row_data(&layout.shelves, 0).unwrap();

    assert!(lead.width <= board.shots.ui.get_browsing_content_width());
    assert_eq!(board.open(&lead, 0.3, 0.2), ["episode 1"]);
}

#[test]
fn long_names_and_single_titles_fit_a_compact_mosaic() {
    long_names_fit(1024, 640);
}

#[test]
fn long_names_and_single_titles_fit_a_wide_mosaic() {
    long_names_fit(1920, 1080);
}

#[test]
fn a_mosaic_without_motion_lands_at_once() {
    let board = Board::new(1440, 900);

    board
        .shots
        .ui
        .global::<ShellLayout>()
        .set_reduced_motion(true);
    board.shots.ui.global::<Motion>().set_live(true);
    board.rest();

    board.focus(1, 3);
    board.shots.advance(Duration::from_millis(40));
    board.shots.advance(Duration::from_millis(40));

    assert!(!board.shots.ui.window().has_active_animations());

    let landed = board.shots.pump.pixels.borrow().clone();

    board.rest();

    assert!(landed == *board.shots.pump.pixels.borrow());
}

#[test]
#[ignore = "run in an isolated test process with AKARU_REVIEW_SHOTS"]
fn review_home_mosaic() {
    let size = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let edge = std::env::var("AKARU_REVIEW_EDGE").unwrap_or_else(|_| "dock".into());
    let (width, height) = size.split_once('x').expect("a size such as 1440x900");

    let bar = match edge.as_str() {
        "left" => Some(NavigationEdge::Left),
        "right" => Some(NavigationEdge::Right),
        "bottom" => Some(NavigationEdge::Bottom),
        "top" => Some(NavigationEdge::Top),
        _ => None,
    };
    let (across, down) = (width.parse().unwrap(), height.parse().unwrap());

    let board = match bar {
        Some(bar) => Board::with_bar(bar, across, down),
        None => Board::new(across, down),
    };
    let ui = &board.shots.ui;
    let home = ui.global::<HomeData>();
    let take = |state: &str| {
        board
            .shots
            .take(&format!("mosaic-{size}-{edge}-{state}.png"));
    };

    take("full");

    board.point(width.parse::<f32>().unwrap() * 0.7, 300.0);
    take("hover");
    board.point(1.0, 1.0);

    board.focus(AIRING, 1);
    take("focus-airing");
    board.focus(ui.global::<MosaicData>().get_reading_row(), 0);
    take("focus-reading");
    ui.global::<FocusState>().set_visible(false);

    home.set_scroll(-560.0);
    take("scrolled");
    home.set_scroll(0.0);

    home.set_actions_open(true);
    take("tools");
    home.set_actions_open(false);

    ui.global::<MusicData>().set_visible(false);
    ui.global::<MosaicData>().set_week_total(0);
    ui.global::<MosaicData>()
        .set_reading(MosaicReading::default());
    ui.global::<BackdropSpotlightData>()
        .set_item(Default::default());
    show_rails(
        ui,
        vec![
            waiting(1, "Continue watching"),
            waiting(AIRING, "Airing next"),
            waiting(3, "Recently added"),
        ],
    );
    take("loading");

    home.set_no_sources(true);
    show_rails(ui, Vec::new());
    take("empty");
}
