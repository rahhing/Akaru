use std::time::Duration;

use slint::{ComponentHandle, Model, private_unstable_api::re_exports::LogicalRect};

use super::{home_mosaic::Board, idle::labels, profile};
use crate::{
    HomeData, Ids, Motion, NavItem, NavState, Navigation, PageKind, ProfilesData, ShellLayout,
};

const STATS: i32 = 35;
const TOUCHING: f32 = 0.5;

struct Dock {
    board: Board,
}

impl Dock {
    fn new(width: u32, height: u32) -> Self {
        let board = Board::new(width, height);
        let opened = board.opened.clone();

        board
            .shots
            .ui
            .on_navigate(move |key| opened.borrow_mut().push(format!("page {key}")));

        Self { board }
    }

    fn links(&self) -> Vec<NavItem> {
        let model = self.board.shots.ui.global::<Navigation>();

        model
            .get_places()
            .iter()
            .chain([model.get_more()])
            .chain(model.get_tools().iter())
            .filter(|link| !link.hidden)
            .collect()
    }

    fn tile(&self, label: &str) -> LogicalRect {
        let bar = self.board.shots.ui.global::<NavState>().get_bar_top();

        labels(&self.board.shots)
            .into_iter()
            .find(|(name, area)| name == label && area.min_y() >= bar - TOUCHING)
            .unwrap_or_else(|| panic!("the dock has no tile for {label}"))
            .1
    }

    fn press(&self, label: &str) -> Vec<String> {
        let middle = self.tile(label).center();

        self.board.click(middle.x, middle.y)
    }

    fn go(&self, page: PageKind, key: i32) {
        self.board.shots.ui.set_page(page);
        self.board.shots.ui.set_rail_current(key);
    }
}

fn every_tile_opens_its_page(width: u32, height: u32) {
    let dock = Dock::new(width, height);
    let ui = &dock.board.shots.ui;
    let more = ui.global::<Ids>().get_more();

    for link in dock.links().iter().filter(|link| link.key != more) {
        assert_eq!(dock.press(&link.label), [format!("page {}", link.key)]);
    }

    assert!(dock.press("More").is_empty());
    assert!(ui.global::<NavState>().get_more_open());

    let tile = dock.tile("More");
    let middle = ui.global::<NavState>().get_more_anchor();

    assert!((tile.center().x - middle).abs() < 1.0);

    ui.global::<NavState>().set_more_open(false);
    dock.board.rest();

    let profile = ui.global::<ProfilesData>().get_current().name;

    dock.press(if profile.is_empty() {
        "Profile"
    } else {
        &profile
    });

    assert!(ui.global::<ProfilesData>().get_menu_open());
}

#[test]
fn every_dock_tile_opens_its_page_in_a_compact_window() {
    every_tile_opens_its_page(1024, 640);
}

#[test]
fn every_dock_tile_opens_its_page_in_a_regular_window() {
    every_tile_opens_its_page(1440, 900);
}

fn stands_free(width: u32, height: u32) {
    let dock = Dock::new(width, height);
    let room = dock.board.shots.ui.global::<ShellLayout>().get_room();
    let tiles: Vec<_> = dock
        .links()
        .iter()
        .map(|link| dock.tile(&link.label))
        .collect();
    let top = tiles
        .iter()
        .map(LogicalRect::min_y)
        .fold(f32::MAX, f32::min);

    assert!(tiles[0].min_x() > 0.0);
    assert!(tiles[tiles.len() - 1].max_x() < width as f32);
    assert!(
        tiles
            .windows(2)
            .all(|pair| pair[0].max_x() < pair[1].min_x())
    );
    assert!(tiles.iter().all(|tile| tile.max_y() < height as f32));
    assert!(height as f32 - top < room.bottom);
}

#[test]
fn the_dock_fits_and_pages_end_above_it_in_a_compact_window() {
    stands_free(1024, 640);
}

#[test]
fn the_dock_fits_and_pages_end_above_it_in_a_wide_window() {
    stands_free(1920, 1080);
}

#[test]
fn only_the_tile_of_the_open_page_shows_its_name() {
    let dock = Dock::new(1440, 900);
    let named = || -> Vec<String> {
        let folded = dock.tile("Settings").width();

        dock.links()
            .iter()
            .filter(|link| dock.tile(&link.label).width() > folded + TOUCHING)
            .map(|link| link.label.to_string())
            .collect()
    };

    assert_eq!(named(), ["Home"]);

    dock.go(PageKind::Discover, 6);
    dock.board.rest();

    assert_eq!(named(), ["Discover"]);

    dock.go(PageKind::Stats, STATS);
    dock.board.rest();

    assert_eq!(named(), ["More"]);
}

#[test]
fn the_profile_tile_wears_the_colour_of_its_profile() {
    let dock = Dock::new(1440, 900);
    let profiles = dock.board.shots.ui.global::<ProfilesData>();

    let corner_of = |hue: i32| {
        profiles.set_current(profile(1, "Alex", hue, false, true));
        dock.board.rest();

        let tile = dock.tile("Alex");
        let pump = &dock.board.shots.pump;
        let row = (tile.max_y() - 8.0) as usize;

        let pixel = pump.pixels.borrow()[row * pump.width + tile.center().x as usize];

        (pixel.r, pixel.g, pixel.b)
    };

    assert_eq!(corner_of(0), (0x6f, 0x5f, 0xb3));
    assert_eq!(corner_of(2), (0x2a, 0x7d, 0x5e));
}

#[test]
fn the_dock_changes_at_once_without_motion() {
    let dock = Dock::new(1440, 900);
    let ui = &dock.board.shots.ui;

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.global::<Motion>().set_live(true);
    dock.board.rest();
    ui.set_rail_current(6);
    dock.board.shots.advance(Duration::from_millis(40));

    let landed = dock.tile("Discover").width();

    dock.board.rest();

    assert_eq!(dock.tile("Discover").width(), landed);
}

#[test]
fn a_click_between_two_tiles_reaches_the_page() {
    let dock = Dock::new(1440, 900);
    let feature = dock.board.layout().feature;
    let (left, top) = dock.board.origin();
    let tiles: Vec<_> = dock
        .links()
        .iter()
        .map(|link| dock.tile(&link.label))
        .collect();

    let inside = left + feature.x..left + feature.x + feature.width;
    let gap = tiles
        .windows(2)
        .map(|pair| f32::midpoint(pair[0].max_x(), pair[1].min_x()))
        .find(|x| inside.contains(x))
        .expect("the featured title reaches below the dock");
    let row = tiles[tiles.len() - 1].center().y;
    let scroll = (top + feature.y + feature.height * 0.3 - row).max(0.0);

    dock.board.shots.ui.global::<HomeData>().set_scroll(-scroll);
    dock.board.rest();

    assert_eq!(dock.board.click(gap, row), ["title 1"]);
}
