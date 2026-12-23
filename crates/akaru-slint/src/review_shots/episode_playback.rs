//! Exercise the real title, release browser, and marketplace controllers with a
//! throwaway offline profile. No public provider, live profile, or account needed.
//!
//! To include the signed, cross-crate fixtures, run from the workspace root:
//! ```text
//! export AKARU_REVIEW_SHOTS="$(mktemp -d)"
//! bash scripts/test-headless-linux.sh --isolate-network --offline -p akaru-app --lib -- --ignored create_signed_playback_review_profile
//! bash scripts/test-headless-linux.sh --isolate-network --offline -p akaru-slint -- --include-ignored --test-threads=1 review_shots::episode_playback::
//! ```
//! Only use the newly generated synthetic profile. Each viewport opens a fresh
//! copy; the fixture contains no playable remote links or real account data.
use akaru_app::{AniListId, ExtensionsTab, TitleKey};
use slint::platform::Key;

use super::*;
use crate::{StreamingData, navigation::PlayRequest, router::Video};

// The model bridge posts through Slint's process-wide event-loop proxy. A
// thread-local review_window can't receive those updates, so give each real
// controller flow its own global software platform and fresh test process.
fn isolated(name: &str) -> bool {
    const CHILD: &str = "AKARU_EPISODE_REVIEW_CHILD";
    let path = format!("screenshot::review_shots::episode_playback::{name}");
    let test = path.as_str();
    if std::env::var(CHILD).ok().as_deref() == Some(test) {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--include-ignored", "--nocapture"])
        .env(CHILD, test)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed;"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

fn offline(width: u32, height: u32) -> Options {
    Options::parse(
        [
            "--offline".into(),
            "--size".into(),
            format!("{width}x{height}"),
        ]
        .into_iter(),
    )
    .unwrap()
}

fn wait_for(pump: &Pump, what: &str, ready: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        pump.step();
        if ready() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "Timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(12));
    }
}

fn capture(pump: &Pump, name: &str) {
    let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let width = pump.width as u32;
    let height = (pump.pixels.borrow().len() / pump.width) as u32;
    pump.clock
        .set(pump.clock.get() + Duration::from_millis(350));
    pump.window.request_redraw();
    pump.step();
    save(
        &dir.join(format!("episode-playback-{width}-{name}.png")),
        pump,
        PhysicalSize::new(width, height),
    )
    .unwrap();
}

fn marketplace(width: u32, height: u32) {
    let options = offline(width, height);
    let (pump, ui, _context) = review_window(width, height);
    let session = crate::start_session(&ui, &options, Video::Still).unwrap();
    session
        .router
        .start(Page::Extensions(ExtensionsTab::Installed));
    ui.global::<ShellLayout>().set_reduced_motion(true);
    let data = ui.global::<ExtensionsData>();
    wait_for(&pump, "Installed extensions", || !session.router.loading());
    data.invoke_tab_selected(1);
    assert_eq!(data.get_tab(), 1);
    for (name, domain) in [
        ("Mangapill", "mangapill.com"),
        ("AnimeWorld", "www.animeworld.ac"),
    ] {
        data.invoke_search_edited(name.into());
        pump.step();
        let card = data
            .get_groups()
            .iter()
            .find_map(|group| group.cards.iter().find(|card| card.name == name))
            .unwrap_or_else(|| panic!("{name} missing from bundled marketplace"));
        assert!(!card.installed);
        data.invoke_open_detail(card.key, false);
        pump.step();
        capture(&pump, name);
        assert!(data.get_detail_open());
        assert_eq!(data.get_detail().name, name);
        assert!(
            data.get_permissions()
                .iter()
                .any(|note| note.text.contains(domain))
        );
        assert!(data.get_can_install(), "{name} still shows Unavailable");
        assert!(!data.get_detail_installed() && !data.get_busy());
        assert!(
            data.get_modal().is_empty(),
            "details must not imply consent"
        );
        data.invoke_close_detail();
        pump.step();
        assert!(!data.get_detail_open());
    }
}

#[test]
fn marketplace_offers_compatible_providers_compact() {
    marketplace(1024, 640);
}

#[test]
fn marketplace_offers_compatible_providers_wide() {
    marketplace(1440, 900);
}

fn press(ui: &AppWindow, pump: &Pump, text: slint::SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    pump.step();
}

fn browser(width: u32, height: u32) {
    let options = offline(width, height);
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, Video::Still).unwrap();
    session.router.start(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    ui.global::<ShellLayout>().set_reduced_motion(true);
    pump.step();
    let card = ui.get_trending().row_data(1).expect("sample series");
    let page = Page::Title(TitleKey::AniList(AniListId::new(card.id as u32)));
    ui.invoke_open_title(card.id);
    let title = ui.global::<TitleData>();
    let browser = ui.global::<StreamingData>();
    wait_for(&pump, "Discover → episode grid", || {
        session.router.current() == page && title.get_episodes().row_count() >= 5
    });
    let second = title.get_episodes().row_data(1).unwrap();
    let fifth = title.get_episodes().row_data(4).unwrap();
    assert_eq!((second.number, fifth.number), (2, 5));
    assert_ne!(second.key, fifth.key);
    capture(&pump, "title");
    let check_episode = |number| {
        assert_eq!(session.router.current(), page);
        assert!(title.get_source_drawer() && browser.get_available());
        assert_eq!(browser.get_episode_number(), number);
        assert_eq!(
            title.get_source_label().as_str(),
            format!("Episode {number}")
        );
        assert!(
            browser
                .get_episode_caption()
                .starts_with(&format!("Episode {number}"))
        );
        assert_eq!(title.get_source_rows().row_count(), 0);
        assert_eq!(browser.get_rows().row_count(), 0);
        assert!(!browser.get_file_picker() && !browser.get_busy());
    };

    // Disable only the UI's demo-clip shortcut for this click. The app still has
    // an offline catalog, an empty provider registry, and a private tempdir.
    let demo = &session.router.context().offline;
    assert!(demo.replace(false));
    if width == 1024 {
        // Click the second visible Up next thumbnail, including its real rail
        // hit target and opaque episode-key translation.
        assert_eq!(title.get_up_next().row_data(1).unwrap().key, second.key);
        let position = LogicalPosition::new(768., 546.);
        let button = slint::platform::PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
    } else {
        title.invoke_play_episode(second.key);
    }
    demo.set(true);
    pump.step();
    capture(&pump, "initial");
    check_episode(2);
    assert_ne!(browser.get_tab(), 0, "don't start on a known-empty Library");

    for (tab, name) in [(0, "library"), (1, "online"), (2, "torrent"), (3, "debrid")] {
        browser.invoke_select(tab);
        pump.step();
        capture(&pump, name);
        check_episode(2);
        assert_eq!(browser.get_tab(), tab);
        assert_eq!(browser.get_needs_provider(), tab != 0, "{name}");
        assert_eq!(browser.get_needs_account(), tab == 3, "{name}");
        if tab != 0 {
            assert!(
                !browser.get_message().is_empty(),
                "{name} needs a setup explanation"
            );
        }
    }

    // Inspect both the visible context and the selected episode after rapidly
    // changing the target. No stale Library copy may survive a change either.
    browser.invoke_select(2);
    browser.invoke_episode(5);
    browser.invoke_episode(2);
    browser.invoke_episode(5);
    pump.step();
    check_episode(5);
    assert_eq!(browser.get_tab(), 2);
    assert!(!browser.get_message().is_empty());
    capture(&pump, "fifth");
    press(&ui, &pump, Key::Escape.into());
    assert!(!title.get_source_drawer());
    assert_eq!(session.router.current(), page);

    // A provider can disappear before a queued episode reaches the player.
    // Retry must return to the same episode, not restart the title's default.
    demo.set(false);
    assert!(!session.app.is_offline_mode());
    let episode = akaru_app::EpisodeCard {
        title_key: TitleKey::AniList(AniListId::new(card.id as u32)),
        reference: akaru_app::EpisodeRef::Main { number: 5 },
        title: "Episode 5".into(),
        overview: String::new(),
        thumbnail: None,
        duration: None,
        availability: vec![],
    };
    session.router.open(Page::Player(PlayRequest::Streaming {
        episode: Box::new(episode),
        series: "Fixture".into(),
        selection: crate::navigation::StreamingPlay::new(
            akaru_app::streaming::StreamSelection::Automatic(
                akaru_app::streaming::StreamingSource::Online,
            ),
            Default::default(),
        ),
    }));
    let failed = ui.global::<crate::PlaybackFailure>();
    wait_for(&pump, "no-provider preflight", || {
        failed.get_visible() && !session.router.loading()
    });
    capture(&pump, "retry");
    assert!(failed.get_choose_source());
    if width == 1024 {
        press(&ui, &pump, Key::Return.into());
    } else {
        failed.invoke_retry();
        pump.step();
    }
    check_episode(5);
    assert_eq!(browser.get_tab(), 1);
    assert!(!failed.get_visible());
    browser.invoke_close_browser();
    demo.set(true);
    pump.step();

    let settings = ui.global::<SettingsData>();
    settings.set_hide_spoiler_titles(true);
    settings.set_hide_spoiler_thumbnails(true);
    title.invoke_play_from(fifth.key);
    browser.invoke_select(2);
    pump.step();
    check_episode(5);
    assert!(title.get_source_unseen());
    assert!(browser.get_episode_image_url().is_empty());
    assert!(browser.get_episode_image().size().width == 0);
    capture(&pump, "spoilers");
    let frame = pump.pixels.borrow().clone();
    // Simulate a late still or metadata result after masking. The view itself
    // must protect the selected episode, not just its initial Rust assignment.
    browser.set_episode_name("The hidden ending".into());
    browser.set_episode_image(still(126));
    title.set_source_episode("Another hidden ending".into());
    pump.window.request_redraw();
    pump.step();
    assert!(frame == *pump.pixels.borrow(), "a late spoiler was drawn");
    settings.set_hide_spoiler_titles(false);
    settings.set_hide_spoiler_thumbnails(false);
    pump.window.request_redraw();
    pump.step();
    assert!(
        frame != *pump.pixels.borrow(),
        "unmasking should display the episode"
    );
    capture(&pump, "revealed");
    browser.invoke_close_browser();
    pump.step();
    assert!(!title.get_source_drawer());
    assert!(browser.get_episode_image_url().is_empty());
    assert_eq!(browser.get_episode_image().size().width, 0);

    // Re-enter by keyboard, then follow the no-provider recovery action.
    press(&ui, &pump, "p".into());
    assert!(title.get_source_drawer() && browser.get_available());
    browser.invoke_select(1);
    browser.invoke_extensions();
    wait_for(&pump, "Online → Marketplace", || {
        session.router.current() == Page::Extensions(ExtensionsTab::Marketplace)
    });
    assert_eq!(ui.global::<ExtensionsData>().get_tab(), 1);
    assert!(!title.get_source_drawer());
    assert!(!browser.get_busy());
    assert_eq!(browser.get_rows().row_count(), 0);
}

#[test]
fn discover_episode_browser_compact() {
    if !isolated("discover_episode_browser_compact") {
        return;
    }
    browser(1024, 640);
}

#[test]
fn discover_episode_browser_wide() {
    if !isolated("discover_episode_browser_wide") {
        return;
    }
    browser(1440, 900);
}

#[test]
fn bundled_episode_stays_on_its_local_copy() {
    if !isolated("bundled_episode_stays_on_its_local_copy") {
        return;
    }
    let options = offline(1024, 640);
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, Video::Headless).unwrap();
    let key = crate::synthetic_key("1");
    session.router.start(Page::Title(key.clone()));
    let title = ui.global::<TitleData>();
    wait_for(&pump, "local series", || {
        title.get_episodes().row_count() > 0
    });
    assert_eq!(title.get_header().title, "Orbit of Ash");
    let row = title.get_episodes().row_data(0).unwrap();
    assert_eq!(row.number, 1);
    title.invoke_play_from(row.key);
    pump.step();
    assert!(title.get_source_drawer());
    // The standard demo episode deliberately has both a local and server
    // version. Keep its original, server-oriented copy chooser.
    let stream = ui.global::<StreamingData>();
    assert!(!stream.get_local_only() && !stream.get_available());
    assert!(title.get_source_rows().iter().any(|copy| copy.local));
    assert!(title.get_source_rows().iter().any(|copy| !copy.local));
    capture(&pump, "mixed-copies");
    title.invoke_close_sources();

    // Import the same bundled clip under an independent local-only title.
    // Do not exercise the demo fallback, even if a future fixture changes.
    let key = TitleKey::Custom {
        source: akaru_app::ExtensionId::new("local-fixture"),
        item: akaru_app::CustomItemId::new("pilot-sky"),
    };
    let library = tempfile::tempdir().unwrap();
    let clip =
        include_bytes!("../../../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4");
    std::fs::write(library.path().join("Pilot Sky - 01 [360p H264].mp4"), clip).unwrap();
    session
        .app
        .replace_library_candidates(vec![akaru_app::Candidate::new(key.clone(), "Pilot Sky")]);
    session
        .runtime
        .block_on(session.app.add_library_root(library.path().to_owned()))
        .unwrap();
    session.router.open(Page::Title(key.clone()));
    wait_for(&pump, "local-only series", || {
        title.get_header().title == "Pilot Sky" && title.get_episodes().row_count() == 1
    });
    let row = title.get_episodes().row_data(0).unwrap();
    title.invoke_play_from(row.key);
    pump.step();
    assert!(title.get_source_drawer());
    assert!(stream.get_available() && stream.get_local_only());
    assert_eq!(stream.get_tab(), 0);
    assert_eq!(title.get_source_rows().row_count(), 1);
    assert!(title.get_source_rows().row_data(0).unwrap().local);
    capture(&pump, "local-copies");
    stream.invoke_select(2);
    assert_eq!(stream.get_tab(), 0);
    title.invoke_close_sources();
    title.invoke_play_episode(row.key);
    let video = ui.global::<VideoData>();
    wait_for(&pump, "bundled local playback", || {
        matches!(session.router.current(), Page::Player(_)) && video.get_progress() > 0.
    });
    let Page::Player(PlayRequest::Catalog { episode, .. }) = session.router.current() else {
        panic!("direct local play must not launch a demo or external stream")
    };
    assert_eq!(episode.title_key, key);
    assert_eq!(episode.reference, akaru_app::EpisodeRef::Main { number: 1 });
    assert!(!title.get_source_drawer());
    assert_eq!(video.get_series_title(), "Pilot Sky");
    capture(&pump, "local-player");
}

#[test]
fn player_restores_the_window_mode_it_borrowed() {
    if !isolated("player_restores_the_window_mode_it_borrowed") {
        return;
    }
    let mut options = offline(1024, 640);
    options.clip = Some(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4"),
    );
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, Video::Headless).unwrap();
    crate::connect_window_controls(&ui);
    let page = Page::Title(crate::synthetic_key("1"));
    session.router.start(page.clone());
    ui.global::<ShellLayout>().set_reduced_motion(true);
    let title = ui.global::<TitleData>();
    let video = ui.global::<VideoData>();
    let window = ui.window();
    let play = || {
        wait_for(&pump, "episode list", || {
            session.router.current() == page && title.get_episodes().row_count() > 0
        });
        title.invoke_play_episode(title.get_episodes().row_data(0).unwrap().key);
        wait_for(&pump, "episode playing", || {
            matches!(session.router.current(), Page::Player(_)) && video.get_progress() > 0.
        });
    };
    let returned = |maximized: bool, fullscreen: bool| {
        wait_for(&pump, "return to title", || {
            session.router.current() == page
        });
        assert_eq!(window.is_maximized(), maximized);
        assert_eq!(ui.get_is_maximized(), maximized);
        assert_eq!(window.is_fullscreen(), fullscreen);
        assert_eq!(video.get_fullscreen(), fullscreen);
    };

    // Player-only fullscreen still consumes the first Escape.
    play();
    video.invoke_toggle_fullscreen();
    press(&ui, &pump, Key::Escape.into());
    assert!(matches!(session.router.current(), Page::Player(_)));
    assert!(!window.is_fullscreen());
    press(&ui, &pump, Key::Escape.into());
    returned(false, false);

    ui.invoke_toggle_maximize();
    play();
    video.invoke_toggle_fullscreen();
    // Simulate a compositor dropping maximization on entry to fullscreen.
    window.set_maximized(false);
    ui.set_is_maximized(false);
    video.invoke_back();
    returned(true, false);

    ui.invoke_toggle_maximize();
    window.set_fullscreen(true);
    play();
    press(&ui, &pump, Key::Escape.into());
    returned(false, true);

    play();
    video.invoke_toggle_fullscreen();
    assert!(!window.is_fullscreen());
    video.invoke_back();
    returned(false, true);
}

fn signed_manga_provider(pump: &Pump, ui: &AppWindow) {
    let manga = ui.global::<crate::MangaData>();
    wait_for(pump, "signed manga provider", || {
        manga.get_title_page() && manga.get_providers().row_count() == 1
    });
    assert_eq!(manga.get_providers().row_data(0).unwrap(), "Archive");
    manga.set_query("Comet".into());
    manga.invoke_search(manga.get_query());
    wait_for(pump, "synthetic manga search result", || {
        manga.get_matches().row_count() == 1
    });
    let hit = manga.get_matches().row_data(0).unwrap();
    assert_eq!(hit.label, "Comet");
    manga.invoke_match_selected(hit.index);
    wait_for(pump, "signed manga provider chapter", || {
        manga.get_can_read() && manga.get_rows().row_count() == 1
    });
    assert_eq!(manga.get_rows().row_data(0).unwrap().label, "Chapter 1");
    assert_eq!(manga.get_matches().row_count(), 0);
    capture(pump, "manga-chapters");
    // Stop at chapter selection. The fixture never fetches a real page.
}

// The matching app-unit-test fixture is created by create_signed_playback_review_profile.
// Keep the signed, disposable DB immutable so both viewports start from the same state.
fn signed_browser(width: u32, height: u32) {
    use std::sync::Arc;

    use akaru_app::{App, MemorySecretStore, StartConfig};

    let seed = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap())
        .join("fixture-profile/synthetic.redb");
    let offline_dir = tempfile::tempdir().unwrap();
    let database_path = offline_dir.path().join("temporary.redb");
    std::fs::copy(seed, &database_path).unwrap();
    let runtime = crate::ui_runtime().unwrap();
    let app = runtime.block_on(async {
        let app = App::start(
            StartConfig {
                database_path,
                synthetic_catalog: true,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();
        crate::prepare_profile(&app).await.unwrap();
        Arc::new(app)
    });
    let options = offline(width, height);
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::bind_session(
        &ui,
        &options,
        Video::Still,
        runtime,
        app.clone(),
        Some(offline_dir),
    )
    .unwrap();
    session
        .router
        .start(Page::Extensions(ExtensionsTab::Installed));
    ui.global::<ShellLayout>().set_reduced_motion(true);
    let ext = ui.global::<ExtensionsData>();
    wait_for(&pump, "installed inline fixture", || {
        !session.router.loading()
    });
    let archive = || {
        ext.get_groups()
            .iter()
            .find_map(|group| group.cards.iter().find(|row| row.name == "Archive"))
            .expect("installed Archive provider")
            .key
    };
    assert_eq!(app.manga_providers().unwrap().len(), 1);
    ext.invoke_open_detail(archive(), false);
    assert!(ext.get_detail_enabled() && ext.get_detail_installed());
    wait_for(&pump, "installed provider options", || {
        !ext.get_settings_loading()
    });

    assert_eq!(ext.get_provider_summary(), "Several languages");

    capture(&pump, "installed");
    ext.invoke_toggle();
    wait_for(&pump, "Archive disabled", || {
        !ext.get_busy() && !ext.get_detail_enabled()
    });
    assert!(app.manga_providers().unwrap().is_empty());
    ext.invoke_toggle();
    ext.invoke_close_detail();
    pump.run_for(Duration::from_millis(100));
    assert!(!ext.get_busy() && !ext.get_detail_open() && ext.get_modal().is_empty());
    assert!(app.manga_providers().unwrap().is_empty());
    ext.invoke_open_detail(archive(), false);
    ext.invoke_toggle();
    wait_for(&pump, "Archive explicit review", || {
        ext.get_modal() == "consent"
    });

    assert_eq!(ext.get_modal_action(), "Turn on");
    assert!(!ext.get_detail_enabled());
    capture(&pump, "consent");
    ext.invoke_approve();
    wait_for(&pump, "Archive restored", || {
        !ext.get_busy() && ext.get_detail_enabled()
    });
    assert_eq!(app.manga_providers().unwrap().len(), 1);
    ext.invoke_close_detail();

    session
        .router
        .open(Page::MangaTitle(AniListId::new(700007)));
    signed_manga_provider(&pump, &ui);

    session.router.open(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    pump.step();
    let card = ui.get_trending().row_data(1).unwrap();
    ui.invoke_open_title(card.id);
    let title = ui.global::<TitleData>();
    let browser = ui.global::<StreamingData>();
    wait_for(&pump, "fixture Discover → Title", || {
        title.get_episodes().row_count() >= 5
    });
    let row = title.get_episodes().row_data(1).unwrap();
    let demo = &session.router.context().offline;
    assert!(demo.replace(false));
    title.invoke_play_episode(row.key);
    let check = |n| {
        wait_for(&pump, "synthetic release results", || !browser.get_busy());
        let rows = browser.get_release_facts();
        assert_eq!(browser.get_tab(), 2);
        assert_eq!(browser.get_episode_number(), n);
        assert_eq!(rows.row_count(), 3, "{}", browser.get_message());
        assert_eq!(browser.get_rows().row_count(), 3);
        assert_eq!(browser.get_release_labels().row_count(), 3);
        assert!(rows.iter().all(|row| row.provider == "North"));
        assert!(
            browser
                .get_release_labels()
                .iter()
                .all(|label| label.as_str() == format!("Episode {n}"))
        );
    };
    check(2);
    capture(&pump, "signed-results");
    browser.invoke_search();
    check(2);
    browser.invoke_episode(9999);
    pump.step();
    check(2);
    assert!(
        !browser.get_message().is_empty(),
        "invalid episode should be explained"
    );
    let id = AniListId::new(card.id as u32);
    let pinned = || app.title_torrent_providers(id).unwrap();
    assert!(pinned().is_empty());
    browser.invoke_prefer_source();
    wait_for(&pump, "save series preference", || !browser.get_busy());
    assert!(browser.get_preferred());
    assert_eq!(pinned(), vec!["fixture.north".to_string()]);
    browser.invoke_select(1);
    assert!(!browser.get_preferred());
    browser.invoke_select(2);
    check(2);
    assert!(browser.get_preferred());
    browser.invoke_prefer_source();
    wait_for(&pump, "clear series preference", || !browser.get_busy());
    assert!(!browser.get_preferred() && pinned().is_empty());

    browser.invoke_sort_releases(1);
    let first = || browser.get_release_facts().row_data(0).unwrap();
    assert_eq!(first().seeders, "14 seeders");
    assert_eq!(first().resolution, "480p");
    browser.invoke_sort_releases(1);
    assert_eq!(first().seeders, "2 seeders");
    assert_eq!(first().resolution, "1080p");
    browser.invoke_episode(4);
    browser.invoke_episode(5);
    check(5);
    capture(&pump, "signed-sorted");
    browser.invoke_refine();
    assert!(browser.get_busy());
    browser.invoke_select(3);
    assert!(browser.get_needs_account() && !browser.get_needs_provider());
    pump.run_for(Duration::from_millis(380));
    assert_eq!(browser.get_rows().row_count(), 0);
    assert_eq!(browser.get_release_facts().row_count(), 0);
    capture(&pump, "account-only");
    browser.invoke_select(2);
    check(5);
    browser.invoke_refine();
    assert!(browser.get_busy());
    browser.invoke_close_browser();
    demo.set(true);
    pump.run_for(Duration::from_millis(380));
    assert!(!title.get_source_drawer() && !browser.get_busy());
    assert_eq!(browser.get_rows().row_count(), 0);
    assert_eq!(browser.get_release_facts().row_count(), 0);
    assert!(!matches!(session.router.current(), Page::Player(_)));
}

#[test]
#[ignore = "requires the signed review profile generated by akaru-app"]
fn signed_extension_to_native_releases_compact() {
    if !isolated("signed_extension_to_native_releases_compact") {
        return;
    }
    signed_browser(1024, 640);
}

#[test]
#[ignore = "requires the signed review profile generated by akaru-app"]
fn signed_extension_to_native_releases_wide() {
    if !isolated("signed_extension_to_native_releases_wide") {
        return;
    }
    signed_browser(1440, 900);
}
