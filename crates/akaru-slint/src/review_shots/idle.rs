use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, PhysicalSize, Rgb8Pixel,
    platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    private_unstable_api::re_exports::SlintContext,
};

use super::{
    super::{CapturePlatform, FRAME, Pump},
    Shots,
};
use crate::{
    AppWindow, BackdropSpotlightData, LibraryData, Motion, NavigationEdge, PageKind, ShellLayout,
    styles,
};

#[path = "access.rs"]
mod access;
#[path = "cost.rs"]
mod cost;
#[path = "idle_dense.rs"]
mod dense;
#[path = "every_style.rs"]
pub(super) mod every_style;
#[path = "hidden_titles.rs"]
mod hidden_titles;
#[path = "keyboard_session.rs"]
mod keyboard;
#[path = "idle_pages.rs"]
mod pages;
#[path = "idle_session.rs"]
pub(super) mod session;
#[path = "still.rs"]
mod still;
#[path = "touch_walk.rs"]
mod touch_walk;

pub(super) use every_style::labels;

const SIZE: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const SETTLE_STEP: Duration = Duration::from_millis(48);
const QUIET: Duration = Duration::from_millis(400);
const SETTLE_LIMIT: Duration = Duration::from_secs(4);
const WATCHED_FOR: Duration = Duration::from_secs(13);
const ONE_HERO_SLIDE: usize = 135;
const TWO_SHELF_STEPS: usize = 70;
const CARET_BLINKS: usize = 27;
const PULSE_BEATS: usize = 85;

thread_local! {
    static READINGS: RefCell<Option<Vec<Reading>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Work {
    redraws: usize,
    painted: u64,
}

#[derive(Clone, Debug)]
struct Reading {
    state: String,
    settled: bool,
    idle: Work,
}

#[derive(Clone, Copy, Debug)]
enum Moving {
    HeroSlide,
    ShelfAdvance,
    TextCaret,
    WaitingPulse,
}

#[derive(Clone, Copy, Debug)]
struct Allowance {
    state: &'static str,
    moving: Moving,
    redraws: usize,
}

fn window(size: PhysicalSize) -> (Pump, AppWindow, SlintContext) {
    let (sender, events) = std::sync::mpsc::channel();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    let clock = Rc::new(std::cell::Cell::new(Duration::ZERO));

    let context = SlintContext::new(Box::new(CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }));
    let pump = Pump {
        clock,
        events,
        window: window.clone(),
        pixels: RefCell::new(vec![
            Rgb8Pixel::default();
            size.width as usize * size.height as usize
        ]),
        width: size.width as usize,
    };
    let ui = AppWindow::new().unwrap();

    window.set_size(size);
    ui.set_window_buttons(true);
    crate::drawing::connect(&ui, crate::drawing::Placing::AtOnce);
    styles::apply(&ui, styles::of("floating"));
    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.show().unwrap();

    (pump, ui, context)
}

fn step(pump: &Pump, by: Duration) -> Work {
    while let Ok(event) = pump.events.try_recv() {
        event();
    }

    pump.clock.set(pump.clock.get() + by);
    slint::platform::update_timers_and_animations();

    let mut painted = 0;

    let drew = pump.window.draw_if_needed(|renderer| {
        let region = renderer.render(&mut pump.pixels.borrow_mut(), pump.width);
        let size = region.bounding_box_size();

        painted = u64::from(size.width) * u64::from(size.height);

        if std::env::var_os("AKARU_IDLE_TRACE").is_some() {
            let origin = region.bounding_box_origin();

            println!(
                "{:?}: {}x{} at {},{}",
                pump.clock.get(),
                size.width,
                size.height,
                origin.x,
                origin.y
            );
        }
    });

    Work {
        redraws: usize::from(drew || pump.window.has_active_animations()),
        painted,
    }
}

fn settle(pump: &Pump, step_by: Duration) -> Option<(Duration, Work)> {
    let mut total = Work::default();
    let mut elapsed = Duration::ZERO;
    let mut last_busy = Duration::ZERO;

    while elapsed < SETTLE_LIMIT {
        let work = step(pump, step_by);

        elapsed += step_by;
        total.redraws += work.redraws;
        total.painted += work.painted;

        if work.redraws > 0 {
            last_busy = elapsed;
        } else if elapsed - last_busy >= QUIET {
            return Some((last_busy, total));
        }
    }

    None
}

fn watch(pump: &Pump, length: Duration) -> Work {
    let steps = length.as_millis() / FRAME.as_millis();

    (0..steps).fold(Work::default(), |total, _| {
        let work = step(pump, FRAME);

        Work {
            redraws: total.redraws + work.redraws,
            painted: total.painted + work.painted,
        }
    })
}

pub(super) fn records(shots: &Shots, state: &str) -> bool {
    if access::audits(shots, state) || every_style::sees(shots, state) || still::sees(shots, state)
    {
        return true;
    }

    let recording = READINGS.with_borrow(Option::is_some);

    if recording {
        if let Some(folder) = std::env::var_os("AKARU_IDLE_SHOTS") {
            super::save(
                &PathBuf::from(folder).join(format!("{}.png", state.trim_end_matches(".png"))),
                &shots.pump,
                shots.size,
            )
            .unwrap();
        }

        let settled = settle(&shots.pump, SETTLE_STEP).is_some();
        let idle = watch(&shots.pump, WATCHED_FOR);

        READINGS.with_borrow_mut(|readings| {
            readings.get_or_insert_default().push(Reading {
                state: state.to_owned(),
                settled,
                idle,
            });
        });
    }

    recording
}

fn readings(fixture: impl FnOnce(&Shots)) -> Vec<Reading> {
    let (pump, ui, _context) = window(SIZE);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: SIZE,
    };

    READINGS.set(Some(Vec::new()));
    fixture(&shots);

    READINGS.take().unwrap_or_default()
}

fn stays_idle(allowed: &[Allowance], fixture: impl FnOnce(&Shots)) {
    let readings = readings(fixture);
    let limit = |state: &str| {
        allowed
            .iter()
            .find(|allowance| state.starts_with(allowance.state))
            .map_or(0, |allowance| allowance.redraws)
    };
    let restless: Vec<_> = readings
        .iter()
        .filter(|reading| {
            let limit = limit(&reading.state);

            reading.idle.redraws > limit || (!reading.settled && limit == 0)
        })
        .collect();

    for reading in &readings {
        let reason = allowed
            .iter()
            .find(|allowance| reading.state.starts_with(allowance.state))
            .map_or(String::new(), |allowance| {
                format!(", allowed for {:?}", allowance.moving)
            });

        println!(
            "{}: {} redraws, {} pixels while idle{reason}",
            reading.state, reading.idle.redraws, reading.idle.painted
        );
    }

    assert!(!readings.is_empty(), "the fixture shows no state to watch");
    assert!(
        restless.is_empty(),
        "these states keep redrawing in {WATCHED_FOR:?} with nothing happening: {restless:#?}\nallowed: {allowed:?}"
    );
}

macro_rules! idle_pages {
    ($($page:ident => $test:ident, $fixture:path, [$($allowance:expr),* $(,)?];)*) => {
        const fn has_an_idle_test(page: PageKind) -> bool {
            match page {
                $(PageKind::$page => true,)*
            }
        }

        const PAGES: &[still::Fixture] = &[$((stringify!($page), |shots| {
            $fixture(shots);
        })),*];

        $(
            #[test]
            fn $test() {
                assert!(has_an_idle_test(PageKind::$page));
                stays_idle(&[$($allowance),*], |shots| {
                    $fixture(shots);
                });
            }
        )*
    };
}

const fn allow(state: &'static str, moving: Moving, redraws: usize) -> Allowance {
    Allowance {
        state,
        moving,
        redraws,
    }
}

idle_pages! {
    Home => home_is_idle, pages::home, [];
    Libraries => libraries_is_idle, pages::libraries, [];
    Library => library_is_idle, pages::library, [];
    Discover => discover_is_idle, pages::discover, [allow("discover-anime", Moving::HeroSlide, ONE_HERO_SLIDE)];
    Title => title_is_idle, pages::title, [];
    Player => player_is_idle, super::review_player, [];
    SignIn => sign_in_is_idle, pages::sign_in, [allow("sign-in-waiting", Moving::WaitingPulse, PULSE_BEATS), allow("sign-in-server", Moving::TextCaret, CARET_BLINKS)];
    MatchInbox => match_inbox_is_idle, pages::match_inbox, [];
    Accounts => accounts_is_idle, pages::accounts, [allow("accounts-waiting", Moving::WaitingPulse, PULSE_BEATS)];
    MyLists => my_lists_is_idle, pages::my_lists, [];
    Stats => stats_is_idle, pages::stats, [];
    Profiles => profiles_is_idle, pages::profiles, [allow("profiles-pin", Moving::TextCaret, CARET_BLINKS)];
    Onboarding => onboarding_is_idle, pages::onboarding, [allow("onboarding-waiting", Moving::WaitingPulse, PULSE_BEATS), allow("onboarding-1", Moving::TextCaret, CARET_BLINKS)];
    Schedule => schedule_is_idle, super::review_schedule, [];
    Downloads => downloads_is_idle, super::review_downloads, [];
    Extensions => extensions_is_idle, super::review_extensions, [];
    Music => music_is_idle, super::review_music, [];
    Settings => settings_is_idle, super::review_settings, [];
    SettingsServerSignIn => settings_server_sign_in_is_idle, pages::settings_server_sign_in, [allow("settings-server-sign-in", Moving::TextCaret, CARET_BLINKS)];
    Search => search_is_idle, super::review_search, [allow("78-spotlight-link-waiting", Moving::WaitingPulse, PULSE_BEATS + CARET_BLINKS), allow("7", Moving::TextCaret, CARET_BLINKS)];
    LiveTv => live_tv_is_idle, super::review_live_tv, [];
    AutoDownloader => auto_downloader_is_idle, super::review_auto_downloader, [];
    Manga => manga_is_idle, super::review_manga, [];
    MangaTitle => manga_title_is_idle, pages::manga_title, [];
    MangaReader => manga_reader_is_idle, pages::manga_reader, [];
    Novels => novels_is_idle, pages::novels, [allow("novels-picker", Moving::TextCaret, CARET_BLINKS)];
    Books => books_is_idle, pages::books, [];
    BookReader => book_reader_is_idle, super::review_books, [];
}

#[test]
fn every_page_changes_at_once_with_reduced_motion() {
    still::change_at_once(PAGES);
}

#[test]
fn every_style_menu_and_sheet_changes_at_once_with_reduced_motion() {
    still::change_at_once(&[
        ("styles", pages::styles),
        ("menus and sheets", pages::pop_outs),
        ("mosaic", super::home_mosaic::at_rest),
        ("link", super::review_link),
        ("metadata", super::review_metadata),
        ("requests", |shots| {
            super::review_seerr(shots);
        }),
    ]);
}

#[test]
fn every_style_is_idle() {
    stays_idle(&[], pages::styles);
}

#[test]
fn menus_and_sheets_are_idle() {
    stays_idle(
        &[allow("spotlight", Moving::TextCaret, CARET_BLINKS)],
        pages::pop_outs,
    );
}

#[test]
fn mosaic_home_is_idle() {
    stays_idle(&[], super::home_mosaic::at_rest);
}

#[test]
fn link_is_idle() {
    stays_idle(&[], super::review_link);
}

#[test]
fn metadata_sheets_are_idle() {
    stays_idle(&[], super::review_metadata);
}

#[test]
fn requests_are_idle() {
    stays_idle(
        &[
            allow("112-", Moving::ShelfAdvance, TWO_SHELF_STEPS),
            allow("113-", Moving::ShelfAdvance, TWO_SHELF_STEPS),
            allow("114-", Moving::ShelfAdvance, TWO_SHELF_STEPS),
            allow("115-", Moving::TextCaret, CARET_BLINKS),
        ],
        super::review_seerr,
    );
}

#[test]
fn a_hero_and_the_pulse_rest_while_nobody_sees_them() {
    let readings = readings(|shots| {
        let motion = shots.ui.global::<Motion>();
        let sign_in = shots.ui.global::<crate::SignInData>();

        pages::show_discover(shots);
        shots.take("hero");
        motion.set_seen(false);
        shots.take("hero unseen");
        motion.set_seen(true);
        shots.take("hero seen again");

        sign_in.set_step(crate::SignInStep::QuickConnect);
        sign_in.set_code("1".into());
        shots.ui.set_page(PageKind::SignIn);
        shots.take("pulse");
        motion.set_seen(false);
        shots.take("pulse unseen");
        motion.set_seen(true);

        shots.ui.global::<ShellLayout>().set_reduced_motion(true);
        shots.take("pulse without motion");
        pages::show_discover(shots);
        shots.take("hero without motion");
    });
    let redraws = |state: &str| {
        readings
            .iter()
            .find(|reading| reading.state == state)
            .map(|reading| reading.idle.redraws)
            .unwrap()
    };

    assert!(redraws("hero") > 0, "{readings:?}");
    assert_eq!(redraws("hero unseen"), 0, "{readings:?}");
    assert!(redraws("hero seen again") > 0, "{readings:?}");

    assert!(redraws("pulse") > 0, "{readings:?}");
    assert_eq!(redraws("pulse unseen"), 0, "{readings:?}");
    assert_eq!(redraws("pulse without motion"), 0, "{readings:?}");
    assert_eq!(redraws("hero without motion"), 0, "{readings:?}");
}

#[test]
fn the_featured_title_waits_while_its_page_is_scrolled_down() {
    let advances = Rc::new(std::cell::Cell::new(0));
    let counted = advances.clone();
    let taken = |shots: &Shots, state: &str| {
        advances.set(0);
        shots.take(state);
        advances.get()
    };

    readings(|shots| {
        let library = shots.ui.global::<LibraryData>();

        pages::show_featured(shots);
        shots
            .ui
            .global::<BackdropSpotlightData>()
            .on_advance(move || counted.set(counted.get() + 1));

        pages::show_library(shots);

        assert!(taken(shots, "library on top") > 0);

        library.set_scroll(-900.0);

        assert_eq!(taken(shots, "library scrolled"), 0);

        library.set_scroll(0.0);

        assert!(taken(shots, "library on top again") > 0);
    });
}

#[test]
fn a_restless_state_is_caught() {
    let readings = readings(|shots| {
        shots.ui.set_page(PageKind::SignIn);
        shots
            .ui
            .global::<crate::SignInData>()
            .set_step(crate::SignInStep::QuickConnect);
        shots.ui.global::<crate::SignInData>().set_code("1".into());
        shots.take("pulse");
    });

    assert!(readings[0].idle.redraws > 0, "{readings:?}");
}
