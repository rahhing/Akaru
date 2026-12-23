use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use akaru_app::ProfileSettings;
use akaru_focus::Focus;
use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    VecModel,
    platform::{PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::SlintContext,
};

use super::{
    Shots, browse::picture, lockers, motion::motion_shots, rail, reading_art, review_window, still,
    strings, wide,
};
use crate::{
    AppWindow, BackdropSpotlightData, Episode, FocusState, HomeData, HomeRail, Ids, Motion,
    NavigationEdge, PageKind, PagePlace, Poster, ShellLayout, Slide, Styles, focus,
};

const SIZE: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const ROW: f32 = 432.0;
const FIRST: f32 = 300.0;
const SECOND: f32 = 840.0;
const THIRD: f32 = 1100.0;
const SHELF: f32 = 340.0;
const SHOWS: [(&str, &str, f32); 6] = [
    ("Glass Harbor", "Golden Light", 0.52),
    ("Night Train", "The Day the Line Stood Still", 0.3),
    ("Our Planet", "Fresh Water", 0.0),
    ("The Last Gate", "The Older Brother's Wish", 0.0),
    ("Return of Kings", "Recapture of the Fortress", 0.7),
    ("Sea of Stars", "Whisper, Chant, Prayer, Awaken", 0.38),
];

struct Stage {
    shots: Shots,
    _context: SlintContext,
    opened: Rc<Cell<i32>>,
    resting: Rc<RefCell<Vec<(i32, i32, bool)>>>,
    followed: Rc<Cell<i32>>,
}

fn episodes() -> Vec<Episode> {
    SHOWS
        .iter()
        .zip([1, 8, 5, 6, 7, 0])
        .enumerate()
        .map(|(index, ((series, title, progress), art))| {
            let id = index as i32 + 1;

            Episode {
                thumbnail: picture(&format!("s{art}"), || still(index as u8 * 40)),
                length: "24m".into(),
                backdrop_url: format!("episode-{id}").into(),
                ..wide(id, series, 1, id + 1, title, *progress)
            }
        })
        .collect()
}

fn posters(count: usize) -> Vec<Poster> {
    (0..count)
        .map(|index| Poster {
            id: index as i32 + 101,
            title: SHOWS[(index + 1) % SHOWS.len()].0.into(),
            format_line: "2024 · Show".into(),
            action: "Play".into(),
            banner_url: format!("poster-{}", index + 101).into(),
            has_banner: true,
            cover_url: format!("cover-{}", index + 101).into(),
            cover: picture(&format!("p{}", (index + 10) % 14), || {
                reading_art((index * 67 % 255) as u8)
            }),
            ..Default::default()
        })
        .collect()
}

fn poster_shelf(row: i32, title: &str, posters: Vec<Poster>) -> HomeRail {
    HomeRail {
        kind: 3,
        row,
        title: title.into(),
        posters: ModelRc::new(VecModel::from(posters)),
        ..Default::default()
    }
}

fn shelves(rails: Vec<HomeRail>) -> ModelRc<HomeRail> {
    ModelRc::new(VecModel::from(rails))
}

fn fill(ui: &AppWindow) {
    let home = ui.global::<HomeData>();

    ui.global::<Styles>().set_key("stage".into());
    home.set_managed_layout(true);
    home.set_banner(picture("h2", lockers));
    home.set_rails(shelves(vec![
        rail(1, 1, "Continue watching", episodes()),
        poster_shelf(2, "Recently added", posters(14)),
        poster_shelf(3, "Popular", posters(9)),
        HomeRail {
            row: 4,
            title: "Trending".into(),
            loading: true,
            ..Default::default()
        },
        HomeRail {
            row: 5,
            title: "Watchlist".into(),
            empty: "Titles you save for later show up here.".into(),
            ..Default::default()
        },
    ]));
    ui.set_page(PageKind::Home);
}

fn tell(ui: &AppWindow, id: i32, title: &str) {
    let home = ui.global::<HomeData>();

    home.set_play_id(id);
    home.set_play_label("Play".into());
    ui.global::<BackdropSpotlightData>().set_item(Slide {
        id,
        title: title.into(),
        genres: strings(&["Adventure", "Mystery"]),
        synopsis: "For one quiet harbor town, and at least forty other places along the coast, the light in the tower comes back on as the strangest surprise of the year. Nobody remembers who used to climb the stairs.".into(),
        ..Default::default()
    });
}

impl Stage {
    fn new() -> Self {
        let (pump, ui, context) = review_window(SIZE.width, SIZE.height);
        let opened = Rc::new(Cell::new(0));
        let resting = Rc::new(RefCell::new(Vec::new()));
        let followed = Rc::new(Cell::new(0));
        let home = ui.global::<HomeData>();

        ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
        home.on_open_episode({
            let opened = opened.clone();
            move |id| opened.set(id)
        });
        home.on_open_title({
            let opened = opened.clone();
            move |id| opened.set(id)
        });
        home.on_resting_on({
            let resting = resting.clone();
            move |row, index, pointed| resting.borrow_mut().push((row, index, pointed))
        });
        home.on_follow({
            let followed = followed.clone();
            move |id| followed.set(id)
        });
        fill(&ui);

        let stage = Self {
            shots: Shots {
                pump,
                ui,
                output: PathBuf::new(),
                size: SIZE,
            },
            _context: context,
            opened,
            resting,
            followed,
        };

        stage.ticks(4);
        stage
    }

    fn moving() -> Self {
        let stage = Self::new();

        stage.shots.ui.global::<Motion>().set_live(true);
        stage.ticks(4);
        stage
    }

    fn ticks(&self, count: u32) {
        for _ in 0..count {
            self.shots.pump.step();
        }
    }

    fn rest(&self) {
        for _ in 0..40 {
            self.shots.advance(Duration::from_millis(48));
        }
    }

    fn top_of_green(&self) -> i32 {
        let width = SIZE.width as usize;

        self.shots
            .pump
            .pixels
            .borrow()
            .chunks(width)
            .position(|line| {
                let pixel = line[FIRST as usize - 100];
                let half_green = pixel.g / 2;

                pixel.g > 40 && half_green > pixel.r && half_green > pixel.b
            })
            .map_or(SIZE.height as i32, |top| top as i32)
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

    fn click(&self, x: f32, y: f32) -> i32 {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        self.point(x, y);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        self.opened.replace(0)
    }

    fn wheel(&self, delta: f32) {
        self.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(THIRD, ROW),
            delta_x: 0.0,
            delta_y: delta,
        });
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

    fn shelf(&self) -> i32 {
        (-self.shots.ui.global::<HomeData>().get_scroll() / SHELF).round() as i32
    }

    fn frame(&self) -> Vec<Rgb8Pixel> {
        self.shots.pump.pixels.borrow().clone()
    }

    fn last_resting(&self) -> Option<(i32, i32, bool)> {
        self.resting.borrow().last().copied()
    }
}

fn difference(left: &[Rgb8Pixel], right: &[Rgb8Pixel]) -> f64 {
    let total: u64 = left
        .iter()
        .zip(right)
        .map(|(left, right)| {
            u64::from(left.r.abs_diff(right.r))
                + u64::from(left.g.abs_diff(right.g))
                + u64::from(left.b.abs_diff(right.b))
        })
        .sum();

    total as f64 / left.len() as f64
}

#[test]
fn a_click_opens_the_card_under_the_pointer_at_once() {
    let stage = Stage::new();

    assert_eq!(stage.click(FIRST, ROW), 1);
    assert_eq!(stage.click(SECOND, ROW), 2);
    assert_eq!(stage.click(THIRD, ROW), 3);
}

#[test]
fn resting_the_pointer_opens_a_card_that_stays_under_it() {
    let stage = Stage::moving();

    stage.point(THIRD, ROW);
    stage.ticks(3);

    assert_eq!(stage.followed.get(), 1);

    for _ in 0..60 {
        stage.ticks(1);

        assert_ne!(stage.last_resting(), Some((1, 1, true)));
    }

    assert_eq!(stage.followed.get(), 3);
    assert_eq!(stage.last_resting(), Some((1, 2, true)));
    assert_eq!(stage.click(700.0, ROW), 3);
    assert_eq!(stage.click(1200.0, ROW), 3);
}

#[test]
fn a_click_counts_while_its_card_starts_to_open() {
    let stage = Stage::moving();
    let position = LogicalPosition::new(THIRD, ROW);
    let button = PointerEventButton::Left;

    stage.point(THIRD, ROW);
    stage.send(WindowEvent::PointerPressed { position, button });
    stage.ticks(20);

    assert_eq!(stage.followed.get(), 3);

    stage.send(WindowEvent::PointerReleased { position, button });

    assert_eq!(stage.opened.get(), 3);
}

#[test]
fn a_dragged_shelf_comes_to_rest_with_a_whole_card_open() {
    let stage = Stage::moving();
    let button = PointerEventButton::Left;
    let at = |x| LogicalPosition::new(x, ROW);

    stage.point(SECOND, ROW);
    stage.rest();

    assert_eq!(stage.followed.get(), 2);

    stage.send(WindowEvent::PointerPressed {
        position: at(SECOND),
        button,
    });
    for step in 1..=27 {
        stage.point(SECOND - step as f32 * 20.0, ROW);
    }
    stage.ticks(20);
    stage.send(WindowEvent::PointerReleased {
        position: at(FIRST),
        button,
    });
    stage.rest();

    let opened = stage.followed.get();

    assert!(opened >= 3, "{opened} is cut off at the edge");
    assert_eq!(stage.click(FIRST, ROW), opened);
}

#[test]
fn the_wheel_and_the_waiting_shelf_change_one_shelf_at_a_time() {
    let stage = Stage::moving();

    stage.wheel(-60.0);
    stage.wheel(-60.0);

    assert_eq!(stage.shelf(), 1);

    stage.rest();
    stage.wheel(60.0);

    assert_eq!(stage.shelf(), 0);

    stage.rest();
    stage.wheel(60.0);

    assert_eq!(stage.shelf(), 0);

    stage.rest();

    assert_eq!(stage.click(THIRD, 860.0), 0);
    assert_eq!(stage.shelf(), 1);

    stage.rest();

    assert_eq!(stage.followed.get(), 101);
    assert_eq!(stage.click(FIRST, 300.0), 101);
}

#[test]
fn the_entry_of_the_open_page_brings_back_the_first_shelf() {
    let stage = Stage::new();

    stage.wheel(-60.0);
    stage.rest();
    stage.wheel(-60.0);
    stage.rest();

    assert_eq!(stage.shelf(), 2);

    stage.shots.ui.global::<PagePlace>().invoke_return_to_top();
    stage.rest();

    assert_eq!(stage.shelf(), 0);
}

#[test]
fn focus_opens_the_card_and_brings_its_shelf() {
    let stage = Stage::moving();

    stage.focus(1, 3);
    stage.rest();

    assert_eq!(stage.shelf(), 0);
    assert_eq!(stage.followed.get(), 4);
    assert_eq!(stage.click(FIRST, ROW), 4);

    stage.focus(2, 0);
    stage.rest();
    stage.focus(3, 2);
    stage.rest();

    assert_eq!(stage.shelf(), 2);
    assert_eq!(stage.followed.get(), 103);
    assert_eq!(stage.click(FIRST, 300.0), 103);
}

#[test]
fn turning_around_halfway_never_jumps() {
    let stage = Stage::moving();
    let home = stage.shots.ui.global::<HomeData>();
    let green = Image::from_rgb8(SharedPixelBuffer::clone_from_slice(
        &[0, 255, 0].repeat(16),
        4,
        4,
    ));

    home.set_backdrop_enabled(false);
    home.set_rails(shelves(vec![
        rail(1, 1, "Continue watching", episodes()),
        poster_shelf(
            2,
            "Recently added",
            posters(6)
                .into_iter()
                .map(|poster| Poster {
                    cover: green.clone(),
                    ..poster
                })
                .collect(),
        ),
    ]));
    stage.rest();

    let waiting = stage.top_of_green();
    let mut fastest = 0;
    let mut top = waiting;

    home.set_scroll(-SHELF);
    for _ in 0..8 {
        stage.ticks(1);

        let now = stage.top_of_green();

        fastest = fastest.max(top - now);
        top = now;
    }

    assert!(top < waiting - 40, "the shelf was on its way: {top}");

    home.set_scroll(0.0);
    for _ in 0..40 {
        stage.ticks(1);

        let now = stage.top_of_green();

        assert!(
            (now - top).abs() <= fastest * 2,
            "one frame moved from {top} to {now}, {fastest} is the usual step"
        );

        top = now;
    }
    stage.rest();

    assert_eq!(stage.top_of_green(), waiting);
}

fn largest_step(stage: &Stage, frames: u32) -> f64 {
    let mut before = stage.frame();
    let mut largest = 0.0_f64;

    for _ in 0..frames {
        stage.ticks(1);

        let now = stage.frame();

        largest = largest.max(difference(&before, &now));
        before = now;
    }

    largest
}

#[test]
fn a_new_picture_in_the_middle_of_a_fade_never_flashes() {
    let stage = Stage::moving();
    let home = stage.shots.ui.global::<HomeData>();

    home.set_rails(ModelRc::default());
    home.set_banner(still(250));
    stage.rest();
    home.set_banner(still(20));

    let undisturbed = largest_step(&stage, 45);

    stage.rest();
    home.set_banner(still(250));
    stage.ticks(6);
    home.set_banner(still(20));
    stage.ticks(6);
    home.set_banner(still(250));

    let disturbed = largest_step(&stage, 60);

    assert!(undisturbed > 0.0, "the picture fades");
    assert!(
        disturbed <= undisturbed * 1.2,
        "one frame changed by {disturbed}, {undisturbed} is the usual step"
    );
}

#[test]
fn reduced_motion_shows_only_the_end() {
    let stage = Stage::moving();
    let home = stage.shots.ui.global::<HomeData>();

    stage
        .shots
        .ui
        .global::<ShellLayout>()
        .set_reduced_motion(true);
    stage.rest();

    for (row, index, shelf) in [(1, 2, 0), (2, 4, 1), (3, 0, 2)] {
        stage.focus(row, index);
        stage.ticks(3);

        let soon = stage.frame();

        assert_eq!(stage.shelf(), shelf);

        stage.rest();

        assert!(difference(&soon, &stage.frame()) < 0.01, "shelf {shelf}");
    }

    home.set_banner(still(200));
    stage.ticks(3);

    let soon = stage.frame();

    stage.rest();

    assert!(difference(&soon, &stage.frame()) < 0.01);
}

#[test]
fn one_title_with_a_very_long_name_still_opens() {
    let stage = Stage::new();
    let home = stage.shots.ui.global::<HomeData>();
    let name = "The Quiet Librarian from the End of the World Who Was Called Back Again ".repeat(3);

    home.set_rails(shelves(vec![poster_shelf(
        2,
        &name,
        vec![Poster {
            title: name.as_str().into(),
            ..posters(1).remove(0)
        }],
    )]));
    tell(&stage.shots.ui, 101, &name);
    stage.rest();

    assert_eq!(stage.click(FIRST - 150.0, ROW), 101);
    assert_eq!(stage.click(FIRST + 100.0, ROW), 101);
    assert_eq!(stage.click(FIRST + 700.0, ROW), 0);

    stage.wheel(-60.0);

    assert_eq!(stage.shelf(), 0);
}

#[test]
fn enter_plays_only_the_title_whose_play_button_is_shown() {
    let stage = Stage::new();
    let ui = &stage.shots.ui;
    let played = Rc::new(Cell::new(0));

    ui.global::<HomeData>().on_play({
        let played = played.clone();
        move || played.set(played.get() + 1)
    });
    tell(ui, 101, "Night Train");

    let press = |row, index| {
        (crate::styles::shown(ui).activate)(
            ui,
            Focus {
                section: focus::section(ui.global::<Ids>().get_home()),
                row: focus::row(row),
                item: focus::key(index),
            },
        )
    };

    assert!(press(2, 0));
    assert_eq!(played.get(), 1);

    assert!(!press(2, 1));
    assert!(!press(1, 0));
    assert!(!press(4, 0));
    assert_eq!(played.get(), 1);
}

#[test]
fn a_title_without_a_cover_has_a_card_of_its_own() {
    let stage = Stage::new();
    let ui = &stage.shots.ui;
    let bare = || Poster {
        cover: Image::default(),
        cover_url: "".into(),
        ..posters(1).remove(0)
    };

    ui.global::<HomeData>().set_banner(still(255));
    ui.global::<HomeData>().set_rails(shelves(vec![poster_shelf(
        2,
        "Added",
        vec![bare(), bare()],
    )]));
    stage.rest();

    let frame = stage.frame();
    let start = 380 * SIZE.width as usize + SECOND as usize;

    let card = &frame[start..start + 40];

    assert!(card.iter().all(|pixel| *pixel == card[0]));
}

#[test]
fn the_column_closes_after_a_click_and_when_the_pointer_leaves() {
    let stage = Stage::moving();
    let ui = &stage.shots.ui;
    let mut profile = ProfileSettings::default();
    let search = LogicalPosition::new(38.0, 97.0);
    let button = PointerEventButton::Left;

    profile.appearance.style = "stage".into();
    crate::appearance::apply(ui, &profile, &[]);
    stage.point(1300.0, 60.0);
    stage.rest();

    let word = || {
        let frame = stage.frame();
        let width = SIZE.width as usize;

        (85..110)
            .flat_map(|y| frame[y * width + 72..y * width + 160].to_vec())
            .filter(|pixel| pixel.r > 110 && pixel.g > 110 && pixel.b > 110)
            .count()
    };
    let closed = word();

    let open = || word() != closed;

    stage.point(search.x, search.y);
    stage.rest();

    assert!(open(), "resting the pointer on the column opens it");

    stage.send(WindowEvent::PointerPressed {
        position: search,
        button,
    });
    stage.send(WindowEvent::PointerReleased {
        position: search,
        button,
    });
    stage.rest();

    assert!(!open(), "it closes after a click and stays closed");

    stage.point(1300.0, 60.0);
    stage.point(search.x, search.y);
    stage.rest();

    assert!(open(), "it opens again for the next visit");

    stage.send(WindowEvent::PointerExited);
    stage.rest();

    assert!(!open(), "it closes when the pointer leaves the window");
}

fn stage_shots(size: PhysicalSize, edge: NavigationEdge) {
    let side = if edge == NavigationEdge::Left {
        "-left"
    } else {
        ""
    };
    let shots = motion_shots(&format!("stage-{}{side}", size.width), size).unwrap();
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();
    let focus = ui.global::<FocusState>();

    let look = |row: i32, index: i32| {
        focus.set_section(ui.global::<Ids>().get_home());
        focus.set_row(row);
        focus.set_index(index);
        focus.set_visible(true);
    };

    crate::smart_backdrop::bind(ui);
    ui.global::<ShellLayout>().set_edge(edge);
    fill(ui);
    home.set_banner(picture("h1", lockers));
    shots.take("full.png");
    if edge == NavigationEdge::Left {
        return;
    }

    home.set_banner(picture("h2", lockers));
    tell(ui, 101, "Night Train");
    home.set_scroll(-SHELF);
    shots.strip("shelf", 12);
    shots.take("poster.png");

    look(2, 3);
    shots.strip("open", 10);
    shots.take("focus.png");

    look(home.get_actions_row(), 0);
    home.set_actions_open(true);
    shots.take("menu.png");
    home.set_actions_open(false);
    focus.set_visible(false);

    home.set_scroll(-3.0 * SHELF);
    shots.take("loading.png");
    home.set_scroll(-4.0 * SHELF);
    shots.take("empty.png");

    home.set_scroll(0.0);
    home.set_no_sources(true);
    home.set_rails(ModelRc::default());
    home.set_banner(Image::default());
    shots.take("first-steps.png");
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_wide() {
    stage_shots(PhysicalSize::new(1920, 1080), NavigationEdge::Top);
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_regular() {
    stage_shots(SIZE, NavigationEdge::Top);
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_compact() {
    stage_shots(PhysicalSize::new(1024, 640), NavigationEdge::Top);
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_left_wide() {
    stage_shots(PhysicalSize::new(1920, 1080), NavigationEdge::Left);
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_left_regular() {
    stage_shots(SIZE, NavigationEdge::Left);
}

#[test]
#[ignore = "renders the Stage style into AKARU_REVIEW_SHOTS"]
fn review_stage_left_compact() {
    stage_shots(PhysicalSize::new(1024, 640), NavigationEdge::Left);
}
