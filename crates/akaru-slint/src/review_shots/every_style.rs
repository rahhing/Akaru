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

use super::{super::Shots, SETTLE_STEP, pages, settle, watch, window};
use crate::{
    PageKind, appearance,
    styles::{self, STYLES},
};

const COLUMNS: u32 = 6;
const THUMBNAIL_WIDTH: u32 = 480;
const GAP: u32 = 12;
const PAPER: Rgb<u8> = Rgb([72, 72, 72]);
const AT_REST_FOR: Duration = Duration::from_secs(1);
const REDUCED_MOTION_REST: Duration = Duration::from_millis(320);
const EDGE_TOLERANCE: f32 = 1.0;
const AT_ONCE: usize = 3;
const REGULAR: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const COMPACT: PhysicalSize = PhysicalSize {
    width: 1024,
    height: 640,
};

struct Page {
    kind: PageKind,
    name: &'static str,
    state: &'static str,
    show: fn(&Shots),
    moves: bool,
}

struct Visit {
    style: &'static str,
    wanted: &'static str,
    seen: Option<Seen>,
}

struct Seen {
    picture: RgbImage,
    moves_when_reduced: bool,
    settled: bool,
    redraws: usize,
    outside: BTreeSet<String>,
}

struct Walk {
    style: &'static str,
    size: PhysicalSize,
    pages: Vec<(&'static Page, Seen)>,
}

thread_local! {
    static VISIT: RefCell<Option<Visit>> = const { RefCell::new(None) };
}

macro_rules! pages {
    ($($kind:ident $name:literal: $show:path => $state:literal $($moves:ident)?;)*) => {
        const PAGES: &[Page] = &[$(Page {
            kind: PageKind::$kind,
            name: $name,
            state: $state,
            show: $show,
            moves: pages!(@moves $($moves)?),
        }),*];
    };
    (@moves) => { false };
    (@moves moves) => { true };
}

pages! {
    Home "home": pages::home => "home";
    Libraries "libraries": pages::libraries => "libraries";
    Library "library": pages::library => "library";
    Discover "discover": pages::discover => "discover-anime" moves;
    Schedule "schedule": super::super::review_schedule => "25-schedule";
    MyLists "my-lists": pages::my_lists => "my-lists";
    Title "title": pages::title => "title";
    Title "title-scrolled": pages::title => "title-scrolled";
    Search "search": super::super::review_search => "71-search-results" moves;
    Manga "manga": super::super::review_manga => "50-manga-home";
    MangaTitle "manga-title": pages::manga_title => "manga-title";
    MangaReader "manga-reader": pages::manga_reader => "manga-reader";
    Novels "novels": pages::novels => "novels";
    Novels "novel": pages::novels => "novels-entry";
    Books "books": pages::books => "books";
    BookReader "book-reader": super::super::review_books => "55-book-dark";
    Music "music": super::super::review_music => "42-music-home";
    Music "music-playing": super::super::review_music => "42-music-now-playing";
    LiveTv "live-tv": super::super::review_live_tv => "80-live-tv-guide";
    Player "player": super::super::review_player => "22-player";
    Downloads "downloads": super::super::review_downloads => "29-downloads";
    Stats "stats": pages::stats => "stats";
    Extensions "extensions": super::super::review_extensions => "36-extensions-marketplace";
    AutoDownloader "auto-downloader": super::super::review_auto_downloader => "90-auto-downloader-rules";
    MatchInbox "match-inbox": pages::match_inbox => "match-inbox";
    Accounts "accounts": pages::accounts => "accounts";
    Settings "settings": super::super::review_settings => "43-settings-appearance";
    SettingsServerSignIn "server-sign-in": pages::settings_server_sign_in => "settings-server-sign-in";
    Profiles "profiles": pages::profiles => "profiles";
    Onboarding "onboarding": pages::onboarding => "onboarding-0";
    SignIn "sign-in": pages::sign_in => "sign-in-choose";
    Home "more-menu": pages::pop_outs => "more-menu";
    Home "profile-menu": pages::pop_outs => "profile-menu";
    Home "notifications": pages::pop_outs => "notices";
    Home "spotlight": pages::pop_outs => "spotlight" moves;
    Home "playback-failure": pages::pop_outs => "playback-failure";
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

        if visit.seen.is_none() && state.trim_end_matches(".png") == visit.wanted {
            visit.seen = Some(look_at(shots, visit.style));
        }

        true
    })
}

fn look_at(shots: &Shots, style: &str) -> Seen {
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

fn outside_the_window(shots: &Shots) -> BTreeSet<String> {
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
        .map(|(label, area)| format!("{label} at {area:?}"))
        .collect()
}

fn walk(style: &'static str, size: PhysicalSize) -> Walk {
    let (pump, ui, _context) = window(size);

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
                wanted: page.state,
                seen: None,
            }));
            (page.show)(&shots);

            let seen = VISIT
                .take()
                .and_then(|visit| visit.seen)
                .unwrap_or_else(|| panic!("{} never shows {}", page.name, page.state));

            (page, seen)
        })
        .collect();

    Walk { style, size, pages }
}

fn flat(picture: &RgbImage) -> bool {
    let first = picture.get_pixel(0, 0);

    picture.pixels().all(|pixel| pixel == first)
}

fn faults(walk: &Walk) -> Vec<String> {
    let place = |page: &Page| {
        format!(
            "{} {} at {}x{}",
            walk.style, page.name, walk.size.width, walk.size.height
        )
    };

    walk.pages
        .iter()
        .flat_map(|(page, seen)| {
            let mut found = Vec::new();

            if flat(&seen.picture) {
                found.push(format!("{}: nothing is drawn", place(page)));
            }
            if !page.moves && (!seen.settled || seen.redraws > 0) {
                found.push(format!("{}: {} redraws at rest", place(page), seen.redraws));
            }
            if !page.moves && seen.moves_when_reduced {
                found.push(format!("{}: moves with reduced motion", place(page)));
            }
            found.extend(
                seen.outside
                    .iter()
                    .map(|label| format!("{}: outside the window: {label}", place(page))),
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
        let thumbnail = imageops::thumbnail(&seen.picture, THUMBNAIL_WIDTH, height);
        let x = GAP + index % COLUMNS * (THUMBNAIL_WIDTH + GAP);
        let y = GAP + index / COLUMNS * (height + GAP);

        imageops::replace(&mut sheet, &thumbnail, x.into(), y.into());
    }

    sheet
}

fn write(walk: &Walk, output: &Path) {
    let name = format!("{}-{}", walk.style, walk.size.width);
    let pages = output.join(&name);

    fs::create_dir_all(&pages).unwrap();
    for (index, (page, seen)) in walk.pages.iter().enumerate() {
        seen.picture
            .save(pages.join(format!("{:02}-{}.png", index + 1, page.name)))
            .unwrap();
    }
    contact_sheet(walk)
        .save(output.join(format!("{name}.png")))
        .unwrap();
}

fn chosen_styles() -> Vec<&'static str> {
    let only = std::env::var("AKARU_REVIEW_STYLE").ok();

    STYLES
        .iter()
        .map(|style| style.key)
        .filter(|key| {
            only.as_deref()
                .is_none_or(|only| only.split(',').any(|name| name == *key))
        })
        .collect()
}

fn every_walk<T: Send>(size: PhysicalSize, judge: impl Fn(&Walk) -> T + Sync) -> Vec<T> {
    let judge = &judge;
    let styles = chosen_styles();

    assert!(!styles.is_empty(), "no style has that key");

    styles
        .chunks(AT_ONCE)
        .flat_map(|together| {
            std::thread::scope(|scope| {
                together
                    .iter()
                    .map(|&style| scope.spawn(move || judge(&walk(style, size))))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|running| running.join().expect("the walk finishes"))
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn draws_every_page(size: PhysicalSize) {
    let found: Vec<_> = every_walk(size, faults).into_iter().flatten().collect();

    assert!(found.is_empty(), "{}", found.join("\n"));
}

fn sheets(size: PhysicalSize) {
    let output = PathBuf::from(
        std::env::var_os("AKARU_SHEETS").expect("AKARU_SHEETS names the folder for the sheets"),
    );

    for found in every_walk(size, |walk| {
        write(walk, &output);
        faults(walk)
    }) {
        found.iter().for_each(|fault| println!("{fault}"));
    }
}

#[test]
fn every_style_draws_every_page_regular() {
    draws_every_page(REGULAR);
}

#[test]
fn every_style_draws_every_page_compact() {
    draws_every_page(COMPACT);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_regular() {
    sheets(REGULAR);
}

#[test]
#[ignore = "writes one contact sheet per style into AKARU_SHEETS"]
fn every_style_sheets_compact() {
    sheets(COMPACT);
}
