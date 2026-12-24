use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use akaru_app::settings::{MotionPreference, ProfileSettings};
use image::{Rgb, RgbImage, imageops};
use slint::{
    ComponentHandle, PhysicalSize,
    private_unstable_api::re_exports::{
        AccessibleStringProperty, Flickable, ItemRc, LogicalRect, WindowInner,
    },
};

use super::{
    super::{Shots, browse::episodes, home_mosaic::show_everything, reading_shots::show_books},
    SETTLE_STEP, dense, pages, settle, step, watch, window,
};
use crate::{
    AppWindow, Form, HomeData, MusicData, NavState, PageKind, SafeEdges, appearance, form,
    navigation::Place, screenshot::Pump, styles,
};

const COLUMNS: u32 = 6;
const THUMBNAIL_WIDTH: u32 = 480;
const GAP: u32 = 12;
const PAPER: Rgb<u8> = Rgb([72, 72, 72]);
const AT_REST_FOR: Duration = Duration::from_secs(1);
const REDUCED_MOTION_REST: Duration = Duration::from_millis(900);
const EDGE_TOLERANCE: f32 = 1.0;
const PEEKING_STYLE: &str = "stage";
const SHELF_PAGES: [&str; 3] = ["home", "manga", "novels"];
const AT_ONCE: usize = 3;
const REGULAR: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const VAST: PhysicalSize = PhysicalSize {
    width: 2000,
    height: 1125,
};
const COMPACT: PhysicalSize = PhysicalSize {
    width: 1024,
    height: 640,
};
const PHONE: PhysicalSize = PhysicalSize {
    width: 390,
    height: 844,
};
const SMALL_PHONE: PhysicalSize = PhysicalSize {
    width: 360,
    height: 640,
};
const PHONE_SIDEWAYS: PhysicalSize = PhysicalSize {
    width: 844,
    height: 390,
};
const TABLET: PhysicalSize = PhysicalSize {
    width: 834,
    height: 1194,
};
const TABLET_SIDEWAYS: PhysicalSize = PhysicalSize {
    width: 1194,
    height: 834,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Allowed {
    Motion,
    Cut,
}

struct Page {
    kind: PageKind,
    name: &'static str,
    state: &'static str,
    show: fn(&Shots),
    allows: &'static [Allowed],
}

struct Visit {
    style: &'static str,
    page: &'static Page,
    seen: Option<Seen>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Outside {
    area: String,
    label: String,
}

struct Seen {
    picture: RgbImage,
    moves_when_reduced: bool,
    settled: bool,
    redraws: usize,
    outside: BTreeSet<Outside>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hands {
    Pointer,
    Touch,
}

struct Walk {
    hands: Hands,
    style: &'static str,
    size: PhysicalSize,
    pages: Vec<(&'static Page, Option<Seen>)>,
}

thread_local! {
    static VISIT: RefCell<Option<Visit>> = const { RefCell::new(None) };
}

const PAGES: &[Page] = &[
    page(PageKind::Home, "home", home, "home", &[]),
    page(
        PageKind::Libraries,
        "libraries",
        pages::libraries,
        "libraries",
        &[],
    ),
    page(PageKind::Library, "library", pages::library, "library", &[]),
    page(
        PageKind::Discover,
        "discover",
        pages::discover,
        "discover-anime",
        &[Allowed::Motion],
    ),
    page(
        PageKind::Schedule,
        "schedule",
        super::super::review_schedule,
        "25-schedule",
        &[],
    ),
    page(
        PageKind::MyLists,
        "my-lists",
        pages::my_lists,
        "my-lists",
        &[],
    ),
    page(PageKind::Title, "title", pages::title, "title", &[]),
    page(
        PageKind::Title,
        "title-scrolled",
        pages::title,
        "title-scrolled",
        &[],
    ),
    page(
        PageKind::Search,
        "search",
        super::super::review_search,
        "71-search-results",
        &[Allowed::Motion],
    ),
    page(
        PageKind::Manga,
        "manga",
        super::super::review_manga,
        "50-manga-home",
        &[],
    ),
    page(
        PageKind::MangaTitle,
        "manga-title",
        pages::manga_title,
        "manga-title",
        &[],
    ),
    page(
        PageKind::MangaReader,
        "manga-reader",
        pages::manga_reader,
        "manga-reader",
        &[],
    ),
    page(PageKind::Novels, "novels", pages::novels, "novels", &[]),
    page(
        PageKind::Novels,
        "novel",
        pages::novels,
        "novels-entry",
        &[],
    ),
    page(PageKind::Books, "books", books, "books", &[]),
    page(
        PageKind::BookReader,
        "book-reader",
        super::super::review_books,
        "55-book-dark",
        &[],
    ),
    page(
        PageKind::Music,
        "music",
        super::super::review_music,
        "42-music-home",
        &[],
    ),
    page(
        PageKind::Music,
        "music-playing",
        super::super::review_music,
        "42-music-now-playing",
        &[],
    ),
    page(
        PageKind::LiveTv,
        "live-tv",
        super::super::review_live_tv,
        "80-live-tv-guide",
        &[Allowed::Cut],
    ),
    page(
        PageKind::Player,
        "player",
        super::super::review_player,
        "22-player",
        &[],
    ),
    page(
        PageKind::Downloads,
        "downloads",
        super::super::review_downloads,
        "29-downloads",
        &[],
    ),
    page(PageKind::Stats, "stats", pages::stats, "stats", &[]),
    page(
        PageKind::Extensions,
        "extensions",
        super::super::review_extensions,
        "36-extensions-marketplace",
        &[],
    ),
    page(
        PageKind::AutoDownloader,
        "auto-downloader",
        super::super::review_auto_downloader,
        "90-auto-downloader-rules",
        &[],
    ),
    page(
        PageKind::MatchInbox,
        "match-inbox",
        pages::match_inbox,
        "match-inbox",
        &[],
    ),
    page(
        PageKind::Accounts,
        "accounts",
        pages::accounts,
        "accounts",
        &[],
    ),
    page(
        PageKind::Settings,
        "settings",
        super::super::review_settings,
        "43-settings-appearance",
        &[],
    ),
    page(
        PageKind::SettingsServerSignIn,
        "server-sign-in",
        pages::settings_server_sign_in,
        "settings-server-sign-in",
        &[Allowed::Motion],
    ),
    page(
        PageKind::Profiles,
        "profiles",
        pages::profiles,
        "profiles",
        &[],
    ),
    page(
        PageKind::Onboarding,
        "onboarding",
        pages::onboarding,
        "onboarding-0",
        &[],
    ),
    page(
        PageKind::SignIn,
        "sign-in",
        pages::sign_in,
        "sign-in-choose",
        &[],
    ),
    page(PageKind::Home, "more-menu", more_menu, "more-menu", &[]),
    page(
        PageKind::Home,
        "profile-menu",
        pages::pop_outs,
        "profile-menu",
        &[],
    ),
    page(
        PageKind::Home,
        "notifications",
        pages::pop_outs,
        "notices",
        &[],
    ),
    page(
        PageKind::Home,
        "spotlight",
        pages::pop_outs,
        "spotlight",
        &[Allowed::Motion],
    ),
    page(
        PageKind::Home,
        "playback-failure",
        pages::pop_outs,
        "playback-failure",
        &[],
    ),
];

const fn page(
    kind: PageKind,
    name: &'static str,
    show: fn(&Shots),
    state: &'static str,
    allows: &'static [Allowed],
) -> Page {
    Page {
        kind,
        name,
        state,
        show,
        allows,
    }
}

fn place_in_bar(kind: PageKind) -> i32 {
    match kind {
        PageKind::Home | PageKind::Title => Place::Home.key(),
        PageKind::Libraries | PageKind::Library => Place::Libraries.key(),
        PageKind::Discover => Place::Discover.key(),
        PageKind::Schedule => Place::Schedule.key(),
        PageKind::MyLists => Place::Lists.key(),
        PageKind::Stats => Place::Stats.key(),
        PageKind::Search => Place::Search.key(),
        PageKind::Manga | PageKind::MangaTitle | PageKind::Books => Place::Manga.key(),
        PageKind::Novels => Place::Novels.key(),
        PageKind::Music => Place::Music.key(),
        PageKind::LiveTv => Place::LiveTv.key(),
        PageKind::Downloads => Place::Downloads.key(),
        PageKind::Extensions => Place::Extensions.key(),
        PageKind::AutoDownloader => Place::AutoDownloader.key(),
        PageKind::MatchInbox => Place::MatchInbox.key(),
        PageKind::Accounts
        | PageKind::Settings
        | PageKind::SettingsServerSignIn
        | PageKind::SignIn => Place::Settings.key(),
        PageKind::Player
        | PageKind::MangaReader
        | PageKind::BookReader
        | PageKind::Profiles
        | PageKind::Onboarding => -1,
    }
}

fn furnish_home(shots: &Shots) {
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();

    styles::offer(ui);
    ui.set_page(PageKind::Home);
    home.set_managed_layout(true);
    home.set_lead_continue(true);
    home.set_no_sources(false);
    home.set_continue_watching(pages::rows(episodes()));
    show_everything(ui);
    ui.global::<MusicData>().set_visible(false);
    dense::show_day(shots);
    settle(&shots.pump, SETTLE_STEP);
}

fn home(shots: &Shots) {
    furnish_home(shots);
    shots.take("home");
}

fn more_menu(shots: &Shots) {
    furnish_home(shots);
    shots.ui.global::<NavState>().set_more_open(true);
    shots.take("more-menu");
    shots.ui.global::<NavState>().set_more_open(false);
}

fn books(shots: &Shots) {
    show_books(&shots.ui);
    shots.take("books");
}

fn put_on(shots: &Shots, style: &str, motion: MotionPreference) {
    let mut settings = ProfileSettings::default();

    settings.appearance.style = style.into();
    settings.interface.accessibility.motion = motion;
    appearance::apply(&shots.ui, &settings, &[]);
}

pub(super) fn sees(shots: &Shots, state: &str) -> bool {
    VISIT.with_borrow_mut(|visit| {
        let Some(visit) = visit else {
            return false;
        };

        if visit.seen.is_none() && state.trim_end_matches(".png") == visit.page.state {
            visit.seen = Some(look_at(shots, visit.style, visit.page));
        }

        true
    })
}

fn look_at(shots: &Shots, style: &str, page: &Page) -> Seen {
    shots.ui.set_rail_current(place_in_bar(page.kind));
    put_on(shots, style, MotionPreference::Reduce);
    watch(&shots.pump, REDUCED_MOTION_REST);

    let moves_when_reduced = shots.pump.window.has_active_animations();

    put_on(shots, style, MotionPreference::Full);

    let settled = settle(&shots.pump, SETTLE_STEP).is_some();
    let redraws = watch(&shots.pump, AT_REST_FOR).redraws;
    let bytes = shots
        .pump
        .pixels
        .borrow()
        .iter()
        .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect();

    Seen {
        picture: RgbImage::from_raw(shots.size.width, shots.size.height, bytes)
            .expect("the pixel buffer matches the window size"),
        moves_when_reduced,
        settled,
        redraws,
        outside: outside_the_window(shots),
    }
}

fn frame(item: &ItemRc) -> LogicalRect {
    let geometry = item.geometry();

    LogicalRect::new(item.map_to_window(geometry.origin), geometry.size)
}

fn labelled_areas(
    item: &ItemRc,
    view: Option<LogicalRect>,
    found: &mut Vec<(String, LogicalRect)>,
) {
    let label = item
        .accessible_string_property(AccessibleStringProperty::Label)
        .filter(|label| !label.is_empty() && item.is_visible());
    let view = view.or_else(|| item.downcast::<Flickable>().map(|_| frame(item)));

    if let Some(label) = label {
        found.push((label.into(), view.unwrap_or_else(|| frame(item))));
    }

    let mut child = item.first_child();

    while let Some(next) = child {
        labelled_areas(&next, view, found);
        child = next.next_sibling();
    }
}

pub(crate) fn labels(shots: &Shots) -> Vec<(String, LogicalRect)> {
    let root = WindowInner::from_pub(shots.ui.window())
        .window_item_rc()
        .expect("the window has a root item");
    let mut areas = Vec::new();

    labelled_areas(&root, None, &mut areas);
    areas
}

fn outside_the_window(shots: &Shots) -> BTreeSet<Outside> {
    let (width, height) = (shots.size.width as f32, shots.size.height as f32);

    labels(shots)
        .into_iter()
        .filter(|(_, area)| {
            area.width() > 0.0
                && (area.min_x() < -EDGE_TOLERANCE
                    || area.min_y() < -EDGE_TOLERANCE
                    || area.max_x() > width + EDGE_TOLERANCE
                    || area.max_y() > height + EDGE_TOLERANCE)
        })
        .map(|(label, area)| Outside {
            area: format!("{area:?}"),
            label,
        })
        .collect()
}

fn notch(size: PhysicalSize) -> SafeEdges {
    let upright = size.height > size.width;
    let tablet = size.width.min(size.height) >= 600;

    if tablet {
        SafeEdges {
            top: 24.0,
            bottom: 20.0,
            ..Default::default()
        }
    } else if upright {
        SafeEdges {
            top: 47.0,
            bottom: 34.0,
            ..Default::default()
        }
    } else {
        SafeEdges {
            left: 47.0,
            right: 47.0,
            bottom: 21.0,
            top: 0.0,
        }
    }
}

pub(in crate::screenshot::review_shots) fn hold_in_hand(
    pump: &Pump,
    ui: &AppWindow,
    size: PhysicalSize,
) {
    form::connect(ui, true);
    step(pump, SETTLE_STEP);
    ui.global::<Form>().set_safe(notch(size));
}

fn walk(style: &'static str, size: PhysicalSize, hands: Hands) -> Walk {
    let (pump, ui, _context) = window(size);

    if hands == Hands::Touch {
        hold_in_hand(&pump, &ui, size);
    }

    styles::offer(&ui);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };
    let pages = PAGES
        .iter()
        .map(|page| {
            put_on(&shots, style, MotionPreference::Reduce);
            VISIT.set(Some(Visit {
                style,
                page,
                seen: None,
            }));
            (page.show)(&shots);

            (page, VISIT.take().and_then(|visit| visit.seen))
        })
        .collect();

    Walk {
        hands,
        style,
        size,
        pages,
    }
}

fn flat(picture: &RgbImage) -> bool {
    let first = picture.get_pixel(0, 0);

    picture.pixels().all(|pixel| pixel == first)
}

fn shelves_beyond_the_edge(walk: &Walk) -> BTreeSet<&str> {
    walk.pages
        .iter()
        .filter(|(page, _)| walk.style == PEEKING_STYLE && SHELF_PAGES.contains(&page.name))
        .filter_map(|(_, seen)| seen.as_ref())
        .flat_map(|seen| seen.outside.iter().map(|outside| outside.area.as_str()))
        .collect()
}

fn faults(walk: &Walk) -> Vec<String> {
    let place = |page: &Page| {
        format!(
            "{} {} at {}x{}",
            walk.style, page.name, walk.size.width, walk.size.height
        )
    };

    let peeking = shelves_beyond_the_edge(walk);

    walk.pages
        .iter()
        .flat_map(|(page, seen)| {
            let Some(seen) = seen else {
                return vec![format!("{} never shows {}", place(page), page.state)];
            };
            let mut found = Vec::new();

            if flat(&seen.picture) {
                found.push(format!("{}: nothing is drawn", place(page)));
            }
            if !page.allows.contains(&Allowed::Motion) && (!seen.settled || seen.redraws > 0) {
                found.push(format!("{}: {} redraws at rest", place(page), seen.redraws));
            }
            if !page.allows.contains(&Allowed::Motion) && seen.moves_when_reduced {
                found.push(format!("{}: moves with reduced motion", place(page)));
            }
            found.extend(
                seen.outside
                    .iter()
                    .filter(|outside| {
                        !page.allows.contains(&Allowed::Cut)
                            && !peeking.contains(outside.area.as_str())
                    })
                    .map(|Outside { area, label }| {
                        format!("{}: outside the window: {label} at {area}", place(page))
                    }),
            );

            found
        })
        .collect()
}

fn contact_sheet(walk: &Walk) -> RgbImage {
    let height = THUMBNAIL_WIDTH * walk.size.height / walk.size.width;
    let rows = u32::try_from(walk.pages.len())
        .expect("a few dozen pages")
        .div_ceil(COLUMNS);

    let mut sheet = RgbImage::from_pixel(
        COLUMNS * (THUMBNAIL_WIDTH + GAP) + GAP,
        rows * (height + GAP) + GAP,
        PAPER,
    );

    for (index, (_, seen)) in (0u32..).zip(&walk.pages) {
        let Some(seen) = seen else {
            continue;
        };
        let thumbnail = imageops::thumbnail(&seen.picture, THUMBNAIL_WIDTH, height);
        let x = GAP + index % COLUMNS * (THUMBNAIL_WIDTH + GAP);
        let y = GAP + index / COLUMNS * (height + GAP);

        imageops::replace(&mut sheet, &thumbnail, x.into(), y.into());
    }

    sheet
}

fn write(walk: &Walk, output: &Path) {
    let hands = match walk.hands {
        Hands::Pointer => "",
        Hands::Touch => "touch-",
    };
    let name = format!("{hands}{}-{}", walk.style, walk.size.width);
    let pages = output.join(&name);

    fs::create_dir_all(&pages).unwrap();
    for (index, (page, seen)) in walk.pages.iter().enumerate() {
        let Some(seen) = seen else {
            continue;
        };

        seen.picture
            .save(pages.join(format!("{:02}-{}.png", index + 1, page.name)))
            .unwrap();
    }
    contact_sheet(walk)
        .save(output.join(format!("{name}.png")))
        .unwrap();
}

fn chosen_styles(size: PhysicalSize, hands: Hands) -> Vec<&'static str> {
    let only = std::env::var("AKARU_REVIEW_STYLE").ok();

    let upright = hands == Hands::Touch && (size.height > size.width || size.height < 500);

    styles::offered(upright)
        .map(|style| style.key)
        .filter(|key| {
            only.as_deref()
                .is_none_or(|only| only.split(',').any(|name| name == *key))
        })
        .collect()
}

fn every_walk<T: Send>(
    size: PhysicalSize,
    hands: Hands,
    judge: impl Fn(&Walk) -> T + Sync,
) -> Vec<T> {
    let judge = &judge;
    let styles = chosen_styles(size, hands);

    assert!(!styles.is_empty(), "no style has that key");

    styles
        .chunks(AT_ONCE)
        .flat_map(|together| {
            std::thread::scope(|scope| {
                together
                    .iter()
                    .map(|&style| scope.spawn(move || judge(&walk(style, size, hands))))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|running| running.join().expect("the walk finishes"))
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn draws_every_page(size: PhysicalSize, hands: Hands) {
    let found: Vec<_> = every_walk(size, hands, faults)
        .into_iter()
        .flatten()
        .collect();

    assert!(found.is_empty(), "{}", found.join("\n"));
}

fn sheets(size: PhysicalSize, hands: Hands) {
    let output = PathBuf::from(
        std::env::var_os("AKARU_SHEETS").expect("AKARU_SHEETS names the folder for the sheets"),
    );

    for found in every_walk(size, hands, |walk| {
        write(walk, &output);
        faults(walk)
    }) {
        found.iter().for_each(|fault| println!("{fault}"));
    }
}

#[test]
fn every_style_draws_every_page_regular() {
    draws_every_page(REGULAR, Hands::Pointer);
}

#[test]
fn every_style_draws_every_page_compact() {
    draws_every_page(COMPACT, Hands::Pointer);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_regular() {
    sheets(REGULAR, Hands::Pointer);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_compact() {
    sheets(COMPACT, Hands::Pointer);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_vast() {
    sheets(VAST, Hands::Pointer);
}

#[test]
fn every_style_draws_every_page_on_a_phone() {
    draws_every_page(PHONE, Hands::Touch);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_phone() {
    sheets(PHONE, Hands::Touch);
}

#[test]
fn every_style_draws_every_page_on_a_small_phone() {
    draws_every_page(SMALL_PHONE, Hands::Touch);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_small_phone() {
    sheets(SMALL_PHONE, Hands::Touch);
}

#[test]
fn every_style_draws_every_page_on_a_phone_sideways() {
    draws_every_page(PHONE_SIDEWAYS, Hands::Touch);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_phone_sideways() {
    sheets(PHONE_SIDEWAYS, Hands::Touch);
}

#[test]
fn every_style_draws_every_page_on_a_tablet() {
    draws_every_page(TABLET, Hands::Touch);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_tablet() {
    sheets(TABLET, Hands::Touch);
}

#[test]
fn every_style_draws_every_page_on_a_tablet_sideways() {
    draws_every_page(TABLET_SIDEWAYS, Hands::Touch);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_tablet_sideways() {
    sheets(TABLET_SIDEWAYS, Hands::Touch);
}
