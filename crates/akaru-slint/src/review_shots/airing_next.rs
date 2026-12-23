//! Native Home → Airing Next. Each child owns its Slint platform and disposable
//! XDG cache. The test never opens a real profile or connects to a provider.
use std::{fs, path::Path, process::Command, time::SystemTime};

use akaru_app::{AniListId, HomeSection, TitleKey, TodayRow};
use serde_json::json;
use slint::platform::PointerEventButton;

use super::*;

const CHILD: &str = "AKARU_AIRING_REVIEW_CASE";
const FIRST: u32 = 87_001;
const ZONE_OFFSET: i64 = 9 * 3600;

fn write_schedule(path: &Path, case: &str, next: i64) {
    if matches!(case, "missing" | "recovery") {
        return;
    }
    let cover = path.join("poster.png");
    image::RgbImage::from_pixel(120, 180, image::Rgb([52, 94, 132]))
        .save(&cover)
        .unwrap();
    let cover = url::Url::from_file_path(cover).unwrap();
    let row = |id: u32, title: &str, episode: u32, at: i64| {
        json!({
            "episode": episode, "airingAt": at,
            "media": {"id": id, "type":"ANIME", "countryOfOrigin":"JP", "format":"TV",
                "title": {"userPreferred": title}, "coverImage":{"large":cover.as_str()}}
        })
    };
    let mut rows = vec![row(FIRST + 2, "Already aired", 1, next - 86_400)];
    if case != "empty" {
        rows.extend([
            row(FIRST + 1, "The late show", 3, next + 86_400),
            row(FIRST, "The early show", 8, next + 86_400 * 7),
            row(FIRST, "The early show", 7, next),
            row(FIRST, "The early show", 7, next),
        ]);
    }
    let body = json!({"data":{
        "trending":{"media":[]}, "aired":{"airingSchedules":[]},
        "airing1":{"airingSchedules":rows}
    }});
    let cache = path.join("akaru/interface");
    fs::create_dir_all(&cache).unwrap();
    let file = cache.join("anilist-discover-v4.json");
    fs::write(&file, body.to_string()).unwrap();
    if case == "stale" {
        fs::File::open(file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(8 * 3600))
            .unwrap();
    }
}

fn wait(pump: &Pump, what: &str, ready: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        pump.step();
        if ready() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "Timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(12));
    }
}

fn launch(case: &str) {
    let root = tempfile::tempdir().unwrap();
    let next = crate::catalog::now_seconds() + 7200;
    write_schedule(root.path(), case, next);
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "screenshot::review_shots::airing_next::native_home_schedule",
            "--nocapture",
        ])
        .env(CHILD, case)
        .env("XDG_CACHE_HOME", root.path())
        .env("XDG_DATA_HOME", root.path().join("data"))
        .env("TZ", "Asia/Tokyo")
        .env("AKARU_AIRING_REVIEW_TIME", next.to_string())
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && log.contains("1 passed;"),
        "Home {case}: {log}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[ignore = "use scripts/test-headless-linux.sh --isolate-network (only loopback)"]
fn failed_fetch_then_discover_refresh() {
    launch("recovery");
    launch("startup");
}

#[test]
fn native_home_schedule() {
    let Ok(case) = std::env::var(CHILD) else {
        for case in ["fresh", "stale", "empty", "missing"] {
            launch(case);
        }
        return;
    };
    if matches!(case.as_str(), "recovery" | "startup") {
        let net = fs::read_to_string("/proc/net/dev").unwrap();
        assert!(
            net.lines()
                .skip(2)
                .all(|s| s.trim_start().starts_with("lo:")),
            "this test requires an isolated network namespace"
        );
    }
    let compact = matches!(case.as_str(), "fresh" | "missing");
    let dimensions = if compact { "1024x640" } else { "1440x900" };
    let options =
        Options::parse(["--offline".into(), "--size".into(), dimensions.into()].into_iter())
            .unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();
    let profile = session.app.active_profile().unwrap().id;
    let mut layout = session.app.home_page_layout().unwrap();
    let airing = layout
        .items()
        .iter()
        .position(|item| item.section == HomeSection::Today(TodayRow::AiringNext))
        .unwrap();
    layout.move_row(airing, 0);
    layout.backdrop = false;
    session
        .runtime
        .block_on(
            session
                .app
                .set_home_page_layout(profile.clone(), layout.clone()),
        )
        .unwrap();

    session.router.start(Page::Home);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    let home = ui.global::<HomeData>();
    let rail = || home.get_rails().row_data(0).expect("Home rails");
    if case == "startup" {
        // Same initial Discover request and cache as the desktop app. The
        // synthetic profile has an offline calendar and only a local test root.
        session.router.context().offline.set(false);
        session.shell.load_discover(
            session.runtime.handle(),
            crate::loader::Source::AniList,
            false,
        );
    }
    let populated = matches!(case.as_str(), "fresh" | "stale" | "startup");
    wait(&pump, "Home schedule", || {
        home.get_rails().row_data(0).is_some_and(|row| {
            row.title == "Airing next"
                && if populated {
                    row.posters.row_count() > 0
                } else {
                    !row.empty.is_empty() && !row.empty.contains("Loading")
                }
        })
    });
    if case == "startup" {
        wait(&pump, "visible poster artwork", || {
            rail()
                .posters
                .row_data(0)
                .is_some_and(|p| p.cover.size().width > 0)
        });
    }
    pump.run_for(Duration::from_millis(220));
    if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS").map(PathBuf::from) {
        fs::create_dir_all(&dir).unwrap();
        save(
            &dir.join(format!("home-airing-{case}-{dimensions}.png")),
            &pump,
            PhysicalSize::new(options.width, options.height),
        )
        .unwrap();
    }
    let row = rail();

    assert_eq!(row.title, "Airing next");

    if !populated {
        assert_eq!(row.posters.row_count(), 0);
        let message = row.empty.to_lowercase();
        assert_ne!(
            message,
            "no upcoming episodes. anilist schedule data is unavailable."
        );
        if case == "empty" {
            assert!(
                message.contains("no upcoming") && !message.contains("unavailable"),
                "{message}"
            );
        } else {
            assert!(message.contains("offline"), "{message}");
            if case == "recovery" {
                // Check the normal UI (not the demo shortcut) without allowing
                // any request to leave the machine. Keep fake app/user data.
                session.router.context().offline.set(false);
                home.invoke_schedule_updated();
                wait(&pump, "failed public refresh offers a retry", || {
                    rail().kind == 2
                });
                home.invoke_retry_airing();
                // A newly published Discover schedule must win over an older failed fetch.
                session.shell.install_catalog(crate::catalog::synthetic());
                wait(&pump, "Discover → Home recovery", || {
                    rail().posters.row_count() > 0
                });
                pump.run_for(Duration::from_millis(450));
                assert_eq!(rail().kind, 0);
                assert!(rail().posters.row_count() > 0);
            }
        }
        session.router.leave();
        return;
    }
    assert_eq!(row.kind, 0);
    assert_eq!(row.posters.row_count(), 2);
    let first = row.posters.row_data(0).unwrap();
    assert_eq!(first.title, "The early show");
    assert_eq!(row.posters.row_data(1).unwrap().title, "The late show");
    assert!(first.status_label.contains('7'), "{}", first.status_label);
    let local = std::env::var("AKARU_AIRING_REVIEW_TIME")
        .unwrap()
        .parse::<i64>()
        .unwrap()
        + ZONE_OFFSET;
    let clock = format!("{:02}:{:02}", local / 3600 % 24, local / 60 % 60);
    assert!(first.season.contains(&clock), "{} vs {clock}", first.season);
    let key = TitleKey::AniList(AniListId::new(FIRST));
    assert_eq!(
        session.router.context().cards.key(first.id),
        Some(key.clone())
    );

    // Exercise the real poster hit area and ensure the card opens a title, not a player.
    let position = LogicalPosition::new(175., 275.);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
    wait(&pump, "Home → title", || {
        session.router.current() == Page::Title(key.clone()) && !session.router.loading()
    });
    assert_eq!(ui.global::<TitleData>().get_header().title, first.title);
    assert!(session.router.back());
    wait(&pump, "Back → Home", || {
        session.router.current() == Page::Home && rail().posters.row_count() == 2
    });

    layout.set_visible(0, false);
    session
        .runtime
        .block_on(session.app.set_home_page_layout(profile, layout))
        .unwrap();
    session.router.reset(Page::Home);
    pump.run_for(Duration::from_millis(220));
    assert!(
        home.get_rails()
            .iter()
            .all(|rail| rail.title != "Airing next")
    );
    session.router.leave();
}
