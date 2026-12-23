use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use akaru_app::settings::{NavigationPosition, Rgb};
use akaru_focus::Target;
use akaru_player::{
    ContentKey, MediaSource, Storyboard, StoryboardStatus, StoryboardStore, Thumbnailer,
    contract::generate_clips, thumbnail::ThumbnailerOptions,
};
use slint::{
    Color, ComponentHandle, Image, LogicalPosition, Model, ModelRc, PhysicalSize, Rgba8Pixel,
    SharedPixelBuffer, VecModel,
    platform::{
        WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
    private_unstable_api::re_exports::SlintContext,
};

use super::{Pump, save, setup};
use crate::{
    AccountsData, AppWindow, CalendarCellEntry, CalendarDayCell, DownloadQueueRow, DownloadsData,
    Episode, EpisodeSourceRow, ExtensionCardData, ExtensionGroupData, ExtensionNote,
    ExtensionPreferenceData, ExtensionRepositoryData, ExtensionsData, FocusState, HomeData,
    HomeRail, HoverCard, Ids, LibraryData, ListFilter, ListRow, ListSection, MatchRow, MenuRow,
    MetadataData, MusicCardData, MusicData, MusicMode, MyListsData, OnboardingData, Options,
    PageKind, Poster, ProfileCard, ProfilesData, SavedDownloadCard, ScheduleData, SearchData,
    SeekSegment, SeerrData, SeerrRail, SeerrRequestRow, SeerrSeason, SettingRow, SettingsData,
    SettingsPanel, ShellLayout, SignInData, SignInStep, SpotlightData, StatsData, StatsDay,
    StatsMetric, SyncRuleRow, Theme, TitleData, TitleHeader, TitleMenu, TrackerCard, TrackerMark,
    VideoData, VideoMenuKind,
    navigation::Page,
    pages::{
        Context, Controller,
        libraries::Shelf,
        library::{LibraryController, Source},
        search::{Entry as SearchEntry, rows as search_rows},
    },
};

#[cfg(target_os = "linux")]
#[path = "review_shots/airing_next.rs"]
mod airing_next;
#[path = "review_shots/carousel.rs"]
mod carousel;
#[path = "review_shots/download_rings.rs"]
mod download_rings;
#[path = "review_shots/episode_playback.rs"]
mod episode_playback;
#[path = "review_shots/idle.rs"]
mod idle;
#[path = "review_shots/live_tv.rs"]
mod live_tv_shots;
#[path = "review_shots/media.rs"]
mod media;
#[path = "review_shots/motion.rs"]
mod motion;
#[path = "review_shots/pages_b.rs"]
mod pages_b;
#[path = "review_shots/player_continuation.rs"]
mod player_continuation;
#[path = "review_shots/privacy.rs"]
mod privacy;
#[path = "review_shots/read_aloud.rs"]
mod read_aloud_shots;
#[path = "review_shots/reading.rs"]
mod reading_shots;
#[path = "review_shots/season_pills.rs"]
mod season_pills;
#[path = "review_shots/settings.rs"]
mod settings_shots;
#[path = "smart_backdrop_review.rs"]
mod smart_backdrop_review;
#[path = "review_shots/source_browser.rs"]
mod source_browser;
#[path = "review_shots/spoilers.rs"]
mod spoilers;
#[path = "review_shots/up_next.rs"]
mod up_next;
#[path = "review_shots/watch_order.rs"]
mod watch_order;
#[path = "review_shots/watched_grid.rs"]
mod watched_grid;

use live_tv_shots::review_live_tv;
use reading_shots::{reading_art, review_books, review_manga};

const PLEX_CODE: &str = "DEMO-NOT-A-LOGIN";
const PLEX_LINK: &str = "https://example.test/plex-demo";

struct Shots {
    pump: Pump,
    ui: AppWindow,
    output: PathBuf,
    size: PhysicalSize,
}

impl Shots {
    fn take(&self, name: &str) {
        if idle::records(self, name) {
            return;
        }

        self.pump.run_for(Duration::from_millis(700));
        save(&self.output.join(name), &self.pump, self.size).unwrap();
    }

    fn advance(&self, duration: Duration) {
        self.pump.clock.set(self.pump.clock.get() + duration);
        self.pump.step();
    }
}

fn trackers() -> ModelRc<TrackerCard> {
    let cards: Vec<_> = [
        ("MyAnimeList", TrackerMark::Myanimelist),
        ("Trakt", TrackerMark::Trakt),
        ("Simkl", TrackerMark::Simkl),
        ("MDBList", TrackerMark::Mdblist),
    ]
    .into_iter()
    .map(|(title, mark)| TrackerCard {
        mark,
        title: title.into(),
        state: "Not set up".into(),
        connected: false,
    })
    .collect();

    ModelRc::new(VecModel::from(cards))
}

fn lockers() -> Image {
    let (width, height) = (1440, 560);

    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);

    for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = u32::try_from(index).unwrap() % width;
        let y = u32::try_from(index).unwrap() / width;

        let seam = x % 120 < 6 || y % 180 < 6;
        let vent = (x % 120 > 30 && x % 120 < 90) && (y % 180 > 30 && y % 180 < 70) && y % 8 < 3;
        let base = u8::try_from(150 + (x * 60 / width)).unwrap();

        let shade = if seam || vent { base / 3 } else { base };

        *pixel = Rgba8Pixel::new(
            shade,
            shade,
            u8::try_from(u32::from(shade) * 9 / 10).unwrap(),
            255,
        );
    }

    Image::from_rgba8(pixels)
}

fn still(hue: u8) -> Image {
    let (width, height) = (480, 270);

    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);

    for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = u32::try_from(index).unwrap() % width;
        let y = u32::try_from(index).unwrap() / width;

        let shade = u8::try_from((x + y) * 160 / (width + height)).unwrap();

        *pixel = Rgba8Pixel::new(shade / 2 + hue / 3, shade / 3, hue / 2 + shade / 2, 255);
    }

    Image::from_rgba8(pixels)
}

fn wide(id: i32, series: &str, season: i32, episode: i32, title: &str, progress: f32) -> Episode {
    Episode {
        key: id,
        id,
        series: series.into(),
        season,
        episode,
        title: title.into(),
        thumbnail: still(u8::try_from(id * 40 % 255).unwrap()),
        progress,
        left: if progress > 0.0 {
            format!("{}m left", (24.0 * (1.0 - progress)).ceil()).into()
        } else {
            "".into()
        },
        ..Default::default()
    }
}

fn profile(key: i32, name: &str, hue: i32, locked: bool, current: bool) -> ProfileCard {
    ProfileCard {
        key,
        name: name.into(),
        initial: name.chars().next().unwrap_or_default().to_string().into(),
        avatar: Image::default(),
        has_avatar: false,
        locked,
        current,
        hue,
    }
}

fn pictured(key: i32, name: &str, current: bool) -> ProfileCard {
    ProfileCard {
        avatar: still(200),
        has_avatar: true,
        ..profile(key, name, 0, false, current)
    }
}

fn rail(kind: i32, row: i32, title: &str, episodes: Vec<Episode>) -> HomeRail {
    HomeRail {
        kind,
        row,
        title: title.into(),
        episodes: ModelRc::new(VecModel::from(episodes)),
        ..Default::default()
    }
}

fn library_shots(shots: &Shots) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let app = std::sync::Arc::new(akaru_app::App::synthetic().unwrap());

    let artwork =
        crate::artwork_store::ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let cards = crate::cards::Cards::new(
        artwork.clone(),
        crate::frames::Frames::open(directory.path().join("frames")),
    );
    let ctx = Context::new(
        &shots.ui,
        app.clone(),
        runtime.handle().clone(),
        cards,
        StoryboardStore::new(directory.path().join("storyboards"), 0),
        None,
        true,
    );
    let shelf = Shelf::find("all").unwrap();
    let collection = app.library(shelf.query());
    let snapshot = collection.view().snapshot();
    let colors = [
        [52, 101, 218],
        [225, 65, 110],
        [55, 180, 130],
        [228, 145, 51],
        [99, 69, 207],
        [61, 168, 205],
    ];
    let covers = colors.map(|[r, g, b]| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(720, 400);

        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(pixels)
    });
    let initial = &covers[0];

    for (index, card) in snapshot.iter().enumerate() {
        let art = &covers[index % covers.len()];
        let poster = music_art(index, false);

        artwork.seed(card.artwork.poster.as_deref().unwrap(), &poster);
        artwork.seed(card.artwork.backdrop.as_deref().unwrap(), art);
    }

    let library =
        LibraryController::open(&ctx, &shots.ui, Source::Offline(shelf), Some(collection));
    let weak = Rc::downgrade(&library);

    artwork.set_sink(move |url, image| {
        if let Some(library) = weak.upgrade() {
            library.artwork(url, image);
        }
    });

    shots.ui.set_page(PageKind::Library);
    shots.ui.set_menu_current(1);
    shots.ui.set_rail_current(1);
    shots.pump.run_for(Duration::from_millis(300));
    shots.advance(Duration::from_millis(750));
    shots.take("13-library-continue-watching.png");

    let data = shots.ui.global::<LibraryData>();

    assert!(data.get_continue_watching().episodes.row_count() > 0);
    assert!(&data.get_banner() == initial, "initial library backdrop");

    let banner_pixel = || {
        let (width, height) = (shots.size.width as usize, shots.size.height as usize);
        shots.pump.pixels.borrow()[(height / 5) * width + (width * 9 / 10)]
    };
    let idle = banner_pixel();

    assert!(
        idle.b > idle.r.saturating_add(35),
        "idle artwork is visible"
    );

    // Exercise the backdrop transition without assuming a fixed poster hitbox.
    // The scrolled-library integration test separately dispatches pointer events.
    let backdrop = shots.ui.global::<crate::PageBackdrop>();
    let second = snapshot[1].artwork.backdrop.as_deref().unwrap();

    backdrop.invoke_hover(second.into());
    shots.advance(Duration::from_millis(160));

    assert!(
        data.get_banner() == covers[1],
        "hover switches to the second title"
    );

    shots.advance(Duration::from_millis(750));
    shots.take("13-library-hover-backdrop.png");

    let hovered = banner_pixel();

    assert!(
        hovered.r > hovered.b.saturating_add(35),
        "hover artwork is visible after the fade"
    );

    backdrop.invoke_leave();
    shots.advance(Duration::from_millis(720));

    assert!(
        &data.get_banner() == initial,
        "leaving restores the idle backdrop"
    );

    shots.advance(Duration::from_secs(9));

    assert!(data.get_banner() == covers[1], "idle backdrop rotates");

    let ids = shots.ui.global::<Ids>();
    let state = shots.ui.global::<FocusState>();
    let mut focus = library.focus().borrow_mut();

    let section = focus.content();
    // Continue Watching sits above the grid. Up from the tabs goes to the
    // top menu, which also uses row zero but belongs to a different section.
    let grid = crate::focus::row(ids.get_library_grid_row());

    focus.focus_on(Target::row(section, grid)).unwrap();
    state.set_visible(true);
    focus.sync(&shots.ui);
    focus.handle(
        &shots.ui,
        &crate::keys::Pressed::plain(crate::keys::named("up").unwrap()),
    );

    assert_eq!(state.get_section(), ids.get_library());
    assert_eq!(state.get_row(), ids.get_library_continue_row());
    assert_eq!(state.get_index(), 0);

    drop(focus);

    shots.pump.step();
    shots.advance(Duration::from_millis(160));

    assert!(
        &data.get_banner() == initial,
        "focusing the first Continue Watching card shows its artwork"
    );

    state.set_visible(false);
    shots.ui.set_page(PageKind::Home);
    shots.ui.set_menu_current(0);
    shots.ui.set_rail_current(0);

    runtime.block_on(app.shutdown());
}

#[test]
fn software_presenter_draws_video_into_the_offscreen_player() {
    let (pump, ui, _context) = offscreen_window();
    let mut profile = akaru_player::StartupProfile::render_api();

    profile.audio_output = akaru_player::profile::AudioOutput::Null;

    let session = std::sync::Arc::new(
        akaru_player::PlayerSession::start(akaru_player::SessionConfig::new(profile)).unwrap(),
    );
    let presenter = akaru_present::DesktopPresenter::attach_software(&ui, &session).unwrap();
    let clip = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4");
    let weak = ui.as_weak();

    ui.set_page(PageKind::Player);
    presenter.on_software_frame(move |image| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<VideoData>().set_still(image);
        }
    });
    presenter.set_visible(true);

    let load = session.load(akaru_player::MediaSource::new(clip.to_str().unwrap()));

    pump.settle(|| presenter.first_video_frame().is_some());

    assert!(
        presenter.first_video_frame().is_some(),
        "{:?}",
        presenter.failure()
    );
    assert!(ui.global::<VideoData>().get_still().size().width > 0);

    drop(load);
}

#[test]
#[ignore = "renders the navigation rail expanding for visual review into AKARU_REVIEW_SHOTS"]
fn review_rail() {
    let output = PathBuf::from(
        std::env::var_os("AKARU_REVIEW_SHOTS").expect("AKARU_REVIEW_SHOTS names a folder"),
    );

    std::fs::create_dir_all(&output).unwrap();

    let options = Options::parse(["--size".to_owned(), "1440x900".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);
    let size = PhysicalSize::new(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };

    shots.ui.set_page(PageKind::Home);
    review_rail_expansion(&shots);
    review_navigation_transparency(&shots);
}

fn review_navigation_transparency(shots: &Shots) {
    let layout = shots.ui.global::<ShellLayout>();
    let home = shots.ui.global::<HomeData>();

    crate::pages::home::show_banner(&home, lockers());
    shots.pump.run_for(Duration::from_secs(2));

    for (name, percent) in [
        ("13-nav-solid.png", 0.0),
        ("13-nav-default.png", 40.0),
        ("13-nav-clear-100.png", 100.0),
    ] {
        layout.set_navigation_transparency(percent);
        shots.advance(Duration::from_millis(400));
        shots.take(name);
    }

    layout.set_navigation_transparency(40.0);
    crate::pages::home::show_banner(&home, Image::default());
}

#[test]
#[ignore = "renders interface screens for visual review into AKARU_REVIEW_SHOTS"]
fn review_screens() {
    // Library bindings enqueue updates through Slint's process-wide event proxy.
    // Give this review its own process instead of sharing the proxy with other tests.
    const CHILD: &str = "AKARU_REVIEW_SCREENS_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "screenshot::review_shots::review_screens",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();

        assert!(
            status.success(),
            "visual review subprocess failed: {status}"
        );

        return;
    }

    let output = PathBuf::from(
        std::env::var_os("AKARU_REVIEW_SHOTS").expect("AKARU_REVIEW_SHOTS names a folder"),
    );

    std::fs::create_dir_all(&output).unwrap();

    let size = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".to_owned());
    let options = Options::parse(["--size".to_owned(), size].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let size = PhysicalSize::new(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let data = shots.ui.global::<SignInData>();

    shots.ui.set_page(PageKind::SignIn);
    data.set_step(SignInStep::Choose);
    shots.take("01-choose.png");

    data.set_backend("Plex".into());
    data.set_step(SignInStep::Plex);
    data.set_busy(true);
    data.set_status("Getting a sign-in link from plex.tv…".into());
    shots.take("02-plex-requesting.png");

    data.set_busy(false);
    data.set_code(PLEX_CODE.into());
    data.set_link(PLEX_LINK.into());
    data.set_status("Waiting for you to allow akaru on plex.tv".into());
    shots.take("03-plex-waiting.png");

    data.set_code("".into());
    data.set_link("".into());
    data.set_error("Plex could not be reached. Check your connection and try again.".into());
    data.set_status("Plex could not be reached. Check your connection and try again.".into());
    shots.take("04-plex-failed.png");

    data.set_error("".into());
    data.set_backend("Jellyfin".into());
    data.set_quick_connect_offered(true);
    data.set_step(SignInStep::Server);
    shots.take("05-jellyfin.png");

    data.set_server_url("https://media.example.org".into());
    data.set_username("viewer".into());
    data.set_error("The server rejected the sign-in credentials.".into());
    shots.take("06-jellyfin-error.png");

    data.set_error("".into());
    data.set_backend("Emby".into());
    data.set_quick_connect_offered(false);
    shots.take("07-emby.png");

    data.set_backend("Jellyfin".into());
    data.set_step(SignInStep::QuickConnect);
    data.set_code("482913".into());
    data.set_status("Waiting for you to approve the code".into());
    shots.take("08-quick-connect.png");

    data.set_step(SignInStep::Connected);
    data.set_status("Connected to Living Room.".into());
    shots.take("09-connected.png");

    let accounts = shots.ui.global::<AccountsData>();

    shots.ui.set_page(PageKind::Accounts);
    shots.ui.set_menu_current(-1);
    accounts.set_account_state("Local lists on this device".into());
    accounts.set_trackers(trackers());
    shots.take("10-accounts.png");

    accounts.set_flow(1);
    shots.take("11-accounts-waiting.png");

    accounts.set_flow(2);
    shots.take("11-accounts-token.png");

    accounts.set_flow(0);

    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    shots.ui.set_menu_current(0);
    home.set_rails(ModelRc::new(VecModel::from(vec![
        rail(
            1,
            1,
            "Continue Watching",
            vec![
                wide(1, "Planet Earth", 2, 4, "From Deserts to Grasslands", 0.42),
                wide(2, "Inglourious Basterds", 0, 0, "2009", 0.7),
                wide(3, "Frieren: Beyond Journey's End", 1, 15, "Episode 15", 0.1),
            ],
        ),
        rail(
            1,
            2,
            "Next Up",
            vec![
                wide(4, "Mob Psycho 100", 3, 2, "Discord ~Splitting~", 0.0),
                wide(5, "Bocchi the Rock!", 1, 6, "Flashing Before My Eyes", 0.0),
            ],
        ),
    ])));
    shots.take("12-home.png");

    crate::pages::home::show_banner(&home, lockers());
    shots.pump.run_for(Duration::from_secs(3));
    shots.take("12-home-banner.png");
    crate::pages::home::show_banner(&home, Image::default());

    review_rail_expansion(&shots);

    library_shots(&shots);

    shots.ui.set_native_frame(true);
    shots.ui.set_window_buttons(false);
    shots.take("100-native-frame-content.png");
    shots.ui.set_window_buttons(true);
    shots.ui.set_native_frame(false);

    let hover = shots.ui.global::<HoverCard>();

    hover.invoke_show(
        Poster {
            id: 9,
            title: "BLEACH".into(),
            format_line: "2004 - Anime".into(),
            cover: still(30),
            banner: still(200),
            has_banner: true,
            banner_url: "banner".into(),
            action: "Watch".into(),
            progress: 0.04,
            progress_text: "12/366".into(),
            score: 82,
            score_text: "82%".into(),
            ..Default::default()
        },
        140.0,
        330.0,
        226.0,
        410.0,
    );
    shots.take("13-hover-banner.png");

    hover.invoke_show(
        Poster {
            id: 10,
            title: "Heart of the Beast".into(),
            format_line: "2026 - Movie".into(),
            cover: still(120),
            has_banner: true,
            banner_url: "missing".into(),
            action: "Play".into(),
            ..Default::default()
        },
        140.0,
        330.0,
        226.0,
        410.0,
    );
    shots.take("14-hover-cover.png");

    hover.set_open(false);

    let title = shots.ui.global::<TitleData>();

    shots.ui.set_page(PageKind::Title);
    title.set_header(TitleHeader {
        id: 11,
        title: "Planet Earth".into(),
        kind: "show".into(),
        format_line: "2006 - Documentary".into(),
        synopsis: "A journey across the planet's habitats.".into(),
        cover: still(60),
        banner: still(240),
        banner_url: "banner".into(),
        playable: true,
        play_label: "Play".into(),
        ..Default::default()
    });
    title.set_source_episode("S2 E4".into());
    title.set_source_rows(ModelRc::new(VecModel::from(vec![
        EpisodeSourceRow {
            name: "Living Room".into(),
            quality: "2160p HDR".into(),
            place: "Plex".into(),
            local: false,
        },
        EpisodeSourceRow {
            name: "This device".into(),
            quality: "1080p".into(),
            place: "Downloads".into(),
            local: true,
        },
    ])));
    title.set_source_drawer(true);
    shots.take("15-title-sources.png");
    review_streaming_title(&shots);

    title.set_source_drawer(false);

    let profiles = shots.ui.global::<ProfilesData>();
    let everyone = vec![
        pictured(0, "Jordan", true),
        profile(1, "Sam", 2, true, false),
        profile(2, "Kids", 4, false, false),
    ];

    profiles.set_profiles(ModelRc::new(VecModel::from(everyone.clone())));
    profiles.set_current(everyone[0].clone());
    profiles.set_can_delete(true);
    shots.ui.set_page(PageKind::Profiles);
    shots.take("16-profiles.png");

    profiles.set_unlocking(1);
    profiles.set_unlocking_name("Sam".into());
    profiles.set_pin("12".into());
    shots.take("17-profiles-pin.png");

    profiles.set_unlocking(-1);
    profiles.set_pin("".into());
    shots.ui.set_page(PageKind::Home);
    profiles.set_menu_open(true);
    shots.take("18-profile-menu.png");

    profiles.set_menu_open(false);
    profiles.set_editor_name("Jordan".into());
    profiles.set_editor_open(true);
    shots.take("19-profile-editor.png");

    profiles.set_confirm_delete(true);
    shots.take("20-profile-editor-delete.png");

    profiles.set_confirm_delete(false);
    profiles.set_editor_open(false);

    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    home.set_no_sources(true);
    home.set_rails(ModelRc::new(VecModel::from(Vec::<HomeRail>::new())));
    home.set_continue_watching(ModelRc::new(VecModel::from(Vec::<Episode>::new())));
    shots.take("12-home-empty.png");

    home.set_no_sources(false);

    let onboarding = shots.ui.global::<OnboardingData>();

    onboarding.set_profile(profile(0, "Jordan", 0, false, true));
    onboarding.set_name("Jordan".into());
    shots.ui.set_page(PageKind::Onboarding);

    for step in 0..5 {
        onboarding.set_step(step);

        if step == 2 {
            onboarding.set_anilist(1);
            shots.take("21-onboarding-2-waiting.png");
            onboarding.set_anilist(2);
            onboarding.set_anilist_account("jordan".into());
        }

        if step == 3 {
            onboarding.set_servers(ModelRc::new(VecModel::from(vec![
                slint::SharedString::from("Living Room (Plex)"),
            ])));
            onboarding.set_folders(ModelRc::new(VecModel::from(vec![
                slint::SharedString::from("/home/me/Videos/Anime"),
            ])));
        }

        shots.take(&format!("21-onboarding-{step}.png"));
    }

    for (index, topic) in ["online", "torrent", "debrid"].iter().enumerate() {
        onboarding.set_guide(index as i32 + 1);
        shots.take(&format!("21-onboarding-{topic}.png"));
    }

    review_player(&shots);
    review_seek_previews(&shots);
    review_schedule(&shots);
    review_downloads(&shots);
    review_extensions(&shots);
    review_music(&shots);
    review_settings(&shots);
    review_manga(&shots);
    review_books(&shots);
    review_streaming_settings(&shots);
    review_search(&shots);
    review_seerr(&shots);
    review_live_tv(&shots);
    review_auto_downloader(&shots);
    review_link(&shots);
    review_metadata(&shots);
}

fn review_extensions(shots: &Shots) {
    let data = shots.ui.global::<ExtensionsData>();
    let lavender = slint::Color::from_argb_encoded(0xffc7c2ff);
    let green = slint::Color::from_argb_encoded(0xff8adab0);
    let amber = slint::Color::from_argb_encoded(0xfffcd34d);
    let orange = slint::Color::from_argb_encoded(0xffebad7d);
    let gray = slint::Color::from_argb_encoded(0xffb7b7bf);

    let archive = ExtensionCardData {
        key: 0,
        name: "Archive Index".into(),
        author: "Archive contributors".into(),
        version: "2.4.0".into(),
        kind: "Anime torrent".into(),
        description:
            "Search seasonal releases and browse recent uploads from the community archive.".into(),
        icon_kind: 1,
        trust: "Bundled".into(),
        trust_tone: lavender,
        status: "Update available".into(),
        status_tone: green,
        installed: true,
        update: true,
        docs: true,
        code: true,
        ..Default::default()
    };
    let subtitles = ExtensionCardData {
        key: 1,
        name: "Night Screening".into(),
        author: "Screening collective".into(),
        version: "1.1.3".into(),
        kind: "Online streaming".into(),
        description: "Stream episodes with configurable audio and subtitle preferences.".into(),
        icon_kind: 2,
        trust: "Trusted".into(),
        trust_tone: slint::Color::from_argb_encoded(0xffb8cdea),
        status: "Enabled".into(),
        status_tone: green,
        installed: true,
        ..Default::default()
    };
    let chapters = ExtensionCardData {
        key: 2,
        name: "Chapter Shelf".into(),
        author: "Shelf contributors".into(),
        version: "0.9.2".into(),
        kind: "Manga".into(),
        description: "Find chapters across community translations in multiple languages.".into(),
        icon_kind: 3,
        trust: "Unverified".into(),
        trust_tone: amber,
        status: "Invalid".into(),
        status_tone: orange,
        installed: true,
        broken: true,
        ..Default::default()
    };
    let palette = ExtensionCardData {
        key: 3,
        name: "After Dusk".into(),
        author: "Studio Meridian".into(),
        version: "1.0.0".into(),
        kind: "Palettes".into(),
        description: "A slate palette with indigo accents and warmer interface text.".into(),
        icon_kind: 9,
        trust: "Bundled".into(),
        trust_tone: lavender,
        status: "Disabled".into(),
        status_tone: gray,
        installed: true,
        ..Default::default()
    };
    let group = |title: &str, cards: Vec<ExtensionCardData>| ExtensionGroupData {
        title: title.into(),
        cards: ModelRc::new(VecModel::from(cards)),
    };
    let note = |text: &str, tone| ExtensionNote {
        text: text.into(),
        tone,
    };

    shots.ui.set_page(PageKind::Extensions);
    shots
        .ui
        .set_rail_current(crate::navigation::RAIL_EXTENSIONS);
    shots.ui.set_menu_current(-1);
    data.set_tab(0);
    data.set_groups(ModelRc::default());
    shots.take("30-extensions-empty.png");

    data.set_update_count(1);
    data.set_groups(ModelRc::new(VecModel::from(vec![
        group("Needs permissions", vec![archive.clone()]),
        group("Invalid", vec![chapters.clone()]),
        group("Disabled", vec![palette.clone()]),
        group("Online streaming", vec![subtitles.clone()]),
    ])));
    shots.take("31-extensions-installed.png");

    data.set_detail(archive.clone());
    data.set_detail_installed(true);
    data.set_detail_enabled(true);
    data.set_detail_updatable(true);
    data.set_detail_open(true);
    data.set_language("English · Multi".into());
    data.set_permissions(ModelRc::new(VecModel::from(vec![
        note("Connect to public websites", gray),
        note("Known domains · archive.example.org", gray),
        note("Save data for this extension", gray),
    ])));
    data.set_provider_summary("Smart search".into());
    data.set_preferences(ModelRc::new(VecModel::from(vec![
        ExtensionPreferenceData {
            key: "mirror".into(),
            label: "Preferred mirror".into(),
            kind: 2,
            selected: 0,
            options: ModelRc::new(VecModel::from(vec!["Primary".into(), "Secondary".into()])),
            option_values: ModelRc::new(VecModel::from(vec!["primary".into(), "secondary".into()])),
            ..Default::default()
        },
        ExtensionPreferenceData {
            key: "recent".into(),
            label: "Show recent uploads".into(),
            kind: 1,
            value: "true".into(),
            ..Default::default()
        },
        ExtensionPreferenceData {
            key: "token".into(),
            label: "Access token".into(),
            kind: 3,
            has_secret: true,
            ..Default::default()
        },
    ])));
    shots.take("32-extensions-preferences.png");

    data.set_modal("consent".into());
    data.set_modal_title("Update Archive Index?".into());
    data.set_modal_subtitle("2.4.0 → 2.5.0 · Bundled".into());
    data.set_modal_action("Update".into());
    data.set_consent_notes(ModelRc::new(VecModel::from(vec![
        note("Added domain · cdn.example.org", green),
        note("Added sensitive permission · Access app settings", amber),
        note("Removed domain · archive.example.org", gray),
        note("Requested by this version", lavender),
        note("Connect to public websites", gray),
        note("Known domains · cdn.example.org", gray),
        note("Sensitive · Access app settings", amber),
    ])));
    shots.take("33-extensions-update-consent.png");

    data.set_modal("uninstall".into());
    data.set_modal_title("Uninstall Archive Index?".into());
    data.set_modal_subtitle(
        "This removes the extension and its preferences from this profile.".into(),
    );
    data.set_modal_action("Uninstall".into());
    data.set_consent_notes(ModelRc::default());
    shots.take("34-extensions-uninstall.png");

    data.set_modal("consent".into());
    data.set_modal_title("Enable After Dusk?".into());
    data.set_modal_subtitle("1.0.0 · Bundled".into());
    data.set_modal_action("Enable".into());
    data.set_consent_notes(ModelRc::new(VecModel::from(vec![note(
        "No permissions declared",
        gray,
    )])));
    shots.take("35-extensions-enable-consent.png");

    data.set_modal("".into());
    data.set_detail_open(false);
    data.set_tab(1);

    let marketplace: Vec<_> = [archive, subtitles, chapters.clone(), palette]
        .into_iter()
        .map(|mut card| {
            card.installed = false;
            card.update = false;
            card.broken = false;
            card.status = "Compatible".into();
            card.status_tone = green;

            card
        })
        .collect();

    data.set_groups(ModelRc::new(VecModel::from(vec![group(
        "",
        marketplace.clone(),
    )])));
    shots.take("36-extensions-marketplace.png");

    data.set_kind(3);
    data.set_search("chapter".into());
    data.set_groups(ModelRc::new(VecModel::from(vec![group(
        "",
        vec![marketplace[2].clone()],
    )])));
    shots.take("37-extensions-filtered.png");

    data.set_detail(marketplace[2].clone());
    data.set_detail_installed(false);
    data.set_detail_enabled(false);
    data.set_detail_updatable(false);
    data.set_detail_open(true);
    data.set_can_install(true);
    data.set_language("English".into());
    data.set_permissions(ModelRc::new(VecModel::from(vec![note(
        "Connect to public websites",
        gray,
    )])));
    shots.take("38-extensions-marketplace-detail.png");

    data.set_modal_title("Install Chapter Shelf?".into());
    data.set_modal_subtitle("0.9.2 · Unverified".into());
    data.set_modal_action("Install".into());
    data.set_consent_notes(ModelRc::new(VecModel::from(vec![
        note(
            "The repository’s identity and publisher have not been verified.",
            amber,
        ),
        note("Connect to public websites", gray),
    ])));
    data.set_modal("consent".into());
    shots.take("39-extensions-install-consent.png");

    data.set_detail_open(false);
    data.set_modal("repository".into());
    data.set_repository_url("https://example.org/extensions/index.json".into());
    data.set_repositories(ModelRc::new(VecModel::from(vec![
        ExtensionRepositoryData {
            key: "bundled".into(),
            name: "akaru default marketplace".into(),
            address: "Included with akaru".into(),
            trust: "Bundled".into(),
            removable: false,
        },
        ExtensionRepositoryData {
            key: "preview".into(),
            name: "Community archive".into(),
            address: "https://example.org/extensions/archive.json".into(),
            trust: "Trusted".into(),
            removable: true,
        },
    ])));
    shots.take("40-extensions-add-repository.png");

    data.set_modal_notice(
        "The repository is signed with an unsupported or invalid signature".into(),
    );
    shots.take("41-extensions-repository-error.png");
}

fn review_player(shots: &Shots) {
    let video = shots.ui.global::<VideoData>();
    let regions = Rc::new(RefCell::new(Vec::new()));
    let reported = Rc::clone(&regions);
    let still = std::env::var_os("AKARU_REVIEW_VIDEO")
        .map(|path| Image::load_from_path(&PathBuf::from(path)).unwrap())
        .unwrap_or_else(|| still(130));
    let rows = [
        ("Playback", "", true),
        ("Video enhancement", "Off", false),
        ("Automatic skip", "On", false),
        ("Auto-play next episode", "On", false),
        ("Remember tracks for series", "On", false),
        ("Chapters", "3", false),
    ]
    .map(|(label, detail, heading)| MenuRow {
        label: label.into(),
        detail: detail.into(),
        heading,
        ..Default::default()
    });

    video.on_frost_changed(move |rects| {
        let visible = rects
            .iter()
            .filter(|rect| rect.width > 0.0 && rect.height > 0.0)
            .collect();

        reported.replace(visible);
    });

    shots.ui.set_page(PageKind::Player);
    video.set_series_title("Orbit of Ash".into());
    video.set_episode_title("Episode 1".into());
    video.set_time_text("00:02 / 00:06".into());
    video.set_progress(0.33);
    video.set_buffered(0.65);
    video.set_still(still);
    video.set_diagnostics("OpenGL underlay · 1440 × 900 · 60 fps".into());
    video.set_menu_rows(ModelRc::new(VecModel::from(Vec::from(rows))));
    shots.take("22-player.png");

    video.set_menu(VideoMenuKind::Settings);
    shots.take("23-player-settings.png");

    let hardware_rows = video.get_menu_rows();
    let mut software_rows = hardware_rows.iter().collect::<Vec<_>>();

    let shaders = software_rows
        .iter_mut()
        .find(|row| row.label == "Video enhancement")
        .unwrap();

    shaders.label = "Shaders".into();
    shaders.detail = "Unavailable".into();
    video.set_menu_rows(ModelRc::new(VecModel::from(software_rows)));
    video.set_diagnostics("Software video".into());
    video.set_series_title("星降る夜 · 별이 빛나는 밤 🌙".into());
    shots.take("101-software-player-settings.png");
    video.set_menu_rows(hardware_rows);
    video.set_series_title("Orbit of Ash".into());
    video.set_diagnostics("OpenGL underlay · 1440 × 900 · 60 fps".into());

    {
        let regions = regions.borrow();

        assert_eq!(regions.len(), 2);

        let menu = &regions[1];
        let diagnostics = &regions[0];

        assert_eq!((menu.width, menu.height), (320.0, 256.0));
        assert_eq!(diagnostics.x, menu.x);
        assert_eq!(diagnostics.y + diagnostics.height + 6.0, menu.y);

        println!("Player popup rectangles: {regions:?}");
    }

    if let Some(path) = std::env::var_os("AKARU_REVIEW_FROSTED_VIDEO") {
        video.set_still(Image::load_from_path(&PathBuf::from(path)).unwrap());
        shots.take("24-player-settings-frosted.png");
    }

    video.set_menu(VideoMenuKind::None);
    shots.pump.step();

    assert!(regions.borrow().is_empty());
}

fn review_rail_expansion(shots: &Shots) {
    let layout = shots.ui.global::<ShellLayout>();
    let point = |x: f32, y: f32| WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    };

    let edge = layout.get_edge();
    let labels = layout.get_navigation_labels();
    layout.set_edge(crate::NavigationEdge::Left);
    layout.set_navigation_labels(crate::NavigationLabels::OnHover);
    shots.ui.window().dispatch_event(point(40.0, 300.0));
    shots.advance(Duration::from_millis(400));
    shots.advance(Duration::from_millis(400));
    shots.take("12-rail-expanded.png");

    shots.ui.window().dispatch_event(point(30.0, 320.0));
    shots.ui.window().dispatch_event(point(700.0, 400.0));
    shots.advance(Duration::from_millis(400));
    shots.advance(Duration::from_millis(400));
    shots.take("12-rail-collapsed.png");

    layout.set_navigation_labels(crate::NavigationLabels::Always);
    shots.advance(Duration::from_millis(400));
    shots.advance(Duration::from_millis(400));
    shots.take("12-rail-pinned.png");

    layout.set_navigation_labels(labels);
    layout.set_edge(edge);
}

fn hover_seek_bar(shots: &Shots, fraction: f32) {
    let width = shots.size.width as f32;
    let height = shots.size.height as f32;

    shots.ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(24.0 + (width - 48.0) * fraction, height - 68.0),
    });
}

fn review_seek_previews(shots: &Shots) {
    let video = shots.ui.global::<VideoData>();
    let directory = tempfile::tempdir().unwrap();
    let clips = generate_clips(directory.path()).unwrap();
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("review-seek-previews"));

    let thumbnailer = Thumbnailer::open(
        MediaSource::new(clips.chaptered.display().to_string()),
        storyboard.clone(),
        ThumbnailerOptions::default(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);

    while storyboard.status() != StoryboardStatus::Complete {
        assert!(Instant::now() < deadline, "review previews never filled");

        std::thread::sleep(Duration::from_millis(20));
    }
    drop(thumbnailer);

    let preview = |seconds: u64| {
        let frame = storyboard.frame_near(Duration::from_secs(seconds)).unwrap();

        Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
            &frame.image.pixels,
            frame.image.width,
            frame.image.height,
        ))
    };
    let segments = [
        (0.0, 0.3, "Opening"),
        (0.3, 0.7, "Part A"),
        (0.7, 1.0, "Ending"),
    ]
    .map(|(start, end, title)| SeekSegment {
        cue: title != "Part A",
        start,
        end,
        title: title.into(),
    });

    video.set_menu(VideoMenuKind::None);
    video.set_segments(ModelRc::new(VecModel::from(Vec::from(segments))));
    video.set_progress(0.33);
    video.set_buffered(0.65);
    video.set_time_text("00:03 / 00:10".into());
    video.set_preview_image(preview(6));
    video.set_preview_time("00:06".into());
    video.set_preview_chapter("Part A".into());
    video.set_thumbnails_ready(true);
    shots.take("22-player.png");

    hover_seek_bar(shots, 0.6);
    shots.take("50-player-seek-preview.png");

    video.set_preview_image(preview(1));
    video.set_preview_time("00:01".into());
    video.set_preview_chapter("Opening".into());
    hover_seek_bar(shots, 0.004);
    shots.take("51-player-seek-preview-edge.png");

    video.set_thumbnails_ready(false);
    video.set_preview_chapter("".into());
    video.set_preview_time("00:06".into());
    hover_seek_bar(shots, 0.6);
    shots.take("52-player-seek-time.png");

    shots.ui.window().dispatch_event(WindowEvent::PointerExited);

    let saved_rows = video.get_menu_rows();
    let chapters = [
        ("Opening", "00:00"),
        ("Part A", "00:03"),
        ("Ending", "00:07"),
    ]
    .map(|(label, detail)| MenuRow {
        label: label.into(),
        detail: detail.into(),
        ..Default::default()
    });

    video.set_menu_rows(ModelRc::new(VecModel::from(Vec::from(chapters))));
    video.set_menu(VideoMenuKind::Chapters);
    shots.take("52a-player-chapters.png");
    video.set_menu(VideoMenuKind::None);
    video.set_menu_rows(saved_rows);
    video.set_progress(0.1);
    video.set_time_text("00:01 / 00:10".into());
    video.set_skip_label("Skip intro".into());
    shots.take("52b-player-skip.png");
    video.set_skip_label("".into());
    video.set_segments(ModelRc::default());
    shots.pump.step();
}

fn review_schedule(shots: &Shots) {
    let releases = [
        (2, "Dorohedoro", 1, "Dec 2 17:00", false, false, 1, 142),
        (4, "Frieren", 8, "Dec 4 18:00", false, false, 4, 179),
        (5, "Spy × Family", 5, "Dec 5 17:30", true, false, 5, 80),
        (8, "ONE PIECE", 1163, "Dec 8 18:00", true, false, 5, 195),
        (
            9,
            "The Detective Is Already Dead",
            8,
            "Dec 9 14:30",
            true,
            false,
            1,
            115,
        ),
        (11, "Frieren", 9, "Today 18:00", false, false, 0, 170),
        (11, "Frieren", 7, "Today 20:30", true, false, 0, 170),
        (11, "Dorohedoro", 2, "Today 21:00", false, false, 0, 142),
        (11, "Spy × Family", 6, "Today 22:30", true, true, 0, 80),
        (11, "ONE PIECE", 1167, "Today 23:00", false, false, 0, 195),
        (12, "Dr. Stone", 12, "Tomorrow 18:30", true, false, 2, 112),
        (13, "ONE PIECE", 1168, "Dec 13 16:00", false, false, 0, 195),
        (15, "ONE PIECE", 1164, "Dec 15 18:00", true, false, 0, 195),
        (16, "Dorohedoro", 3, "Dec 16 17:00", false, false, 0, 142),
        (18, "Frieren", 10, "Dec 18 18:00", false, false, 0, 170),
        (18, "Frieren", 8, "Dec 18 20:30", true, false, 0, 170),
        (19, "Spy × Family", 7, "Dec 19 17:30", true, false, 0, 80),
        (20, "ONE PIECE", 1169, "Dec 20 16:00", false, false, 0, 195),
        (22, "ONE PIECE", 1165, "Dec 22 18:00", true, false, 0, 195),
        (29, "ONE PIECE", 1166, "Dec 29 18:00", true, false, 0, 195),
    ];
    let weekdays = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let mut upcoming = Vec::new();
    let mut days = Vec::new();
    let data = shots.ui.global::<ScheduleData>();

    for index in 0..42 {
        let in_month = (1..=31).contains(&index);
        let (month, day) = match index {
            0 => ("Nov", 30),
            1..=31 => ("Dec", index),
            _ => ("Jan", index - 31),
        };
        let mut entries = Vec::new();
        let mut bg = Image::default();

        for (id, &(date, title, episode, time, dub, delayed, flags, hue)) in
            releases.iter().enumerate()
        {
            if index != date {
                continue;
            }

            let artwork = still(hue);
            let entry = CalendarCellEntry {
                id: i32::try_from(id).unwrap(),
                title: title.into(),
                episode_label: format!("Ep. {episode}").into(),
                time_label: time.into(),
                tag: if dub { "DUB" } else { "SUB" }.into(),
                release_kind: i32::from(dub),
                delayed,
                premiere: flags & 1 != 0,
                finale: flags & 2 != 0,
                watched: flags & 4 != 0,
                resolvable: true,
                artwork: artwork.clone(),
                ..CalendarCellEntry::default()
            };

            if index >= 11 {
                upcoming.push(entry.clone());
            }
            if entries.is_empty() {
                bg = artwork;
            }

            entries.push(entry);
        }

        let entry_count = i32::try_from(entries.len()).unwrap();

        days.push(CalendarDayCell {
            day_number: day.to_string().into(),
            date_label: format!("{}, {month} {day}", weekdays[index % 7]).into(),
            in_month,
            is_today: index == 11,
            entry_count,
            more_count: entry_count.saturating_sub(4),
            entries: ModelRc::new(VecModel::from(entries)),
            bg,
        });
    }

    shots.ui.set_page(PageKind::Schedule);
    shots.ui.set_rail_current(crate::navigation::RAIL_SCHEDULE);
    shots.ui.set_menu_current(Page::Schedule.menu_index());
    data.set_month_label("December 2026".into());
    data.set_status_line("20 releases this month".into());
    data.set_anilist_signed_in(true);
    data.set_upcoming(ModelRc::new(VecModel::from(upcoming)));
    data.set_day_modal_title(days[11].date_label.clone());
    data.set_day_modal_entries(days[11].entries.clone());
    data.set_week_count(5);
    data.set_days(ModelRc::new(VecModel::from(days)));
    shots.take("25-schedule.png");

    data.set_settings_open(true);
    shots.take("26-schedule-settings.png");
    data.set_settings_open(false);
    data.set_day_modal_open(true);
    shots.take("27-schedule-day.png");
    data.set_day_modal_open(false);
    data.set_scroll(-930.0);
    shots.take("28-schedule-upcoming.png");
}

fn review_downloads(shots: &Shots) {
    shots.ui.set_rail_current(crate::navigation::RAIL_DOWNLOADS);
    shots
        .ui
        .set_menu_current(Page::Downloads(Default::default()).menu_index());
    shots.ui.set_page(PageKind::Downloads);

    let downloads = shots.ui.global::<DownloadsData>();

    downloads.set_tab(0);
    downloads.set_offline_mode(false);
    downloads.set_summary("3 queued · 2 saved · 4.8 GB used".into());
    downloads.set_storage_detail("4.8 GB saved offline across 1 title".into());
    downloads.set_download_path("/home/me/Downloads/akaru".into());
    downloads.set_queue(ModelRc::new(VecModel::from(vec![
        DownloadQueueRow {
            key: "plex:living-room:204".into(),
            title: "Planet Earth · Episode 4: Caves".into(),
            subtitle: "Living Room (Plex) · 1080p".into(),
            status: "Downloading".into(),
            progress: 0.64,
            progress_text: "64% · 1.4 GB / 2.2 GB".into(),
            speed: "18.4 MB/s".into(),
            running: true,
            paused: false,
            failed: false,
            waiting: false,
            leaving: false,
            tone: Color::from_argb_u8(255, 117, 188, 160),
        },
        DownloadQueueRow {
            key: "plex:living-room:205".into(),
            title: "Planet Earth · Episode 5: Deserts".into(),
            subtitle: "Living Room (Plex) · 1080p".into(),
            status: "Waiting for Living Room (Plex)".into(),
            progress: 0.0,
            progress_text: "0% · 0 B".into(),
            speed: "".into(),
            running: false,
            paused: false,
            failed: false,
            waiting: true,
            leaving: false,
            tone: Color::from_argb_u8(255, 221, 170, 109),
        },
        DownloadQueueRow {
            key: "manga:seanime:ch12".into(),
            title: "Frieren · Chapter 12".into(),
            subtitle: "Mangafire · Original".into(),
            status: "Paused".into(),
            progress: 0.5,
            progress_text: "50% · 12/24 files".into(),
            speed: "".into(),
            running: false,
            paused: true,
            failed: false,
            waiting: false,
            leaving: false,
            tone: Color::from_argb_u8(255, 151, 165, 188),
        },
    ])));
    downloads.set_saved(ModelRc::new(VecModel::from(vec![SavedDownloadCard {
        key: "Planet Earth".into(),
        title: "Planet Earth".into(),
        detail: "2 items offline".into(),
        size: "4.8 GB".into(),
        cover: still(120),
    }])));
    downloads.set_rules(ModelRc::new(VecModel::from(vec![SyncRuleRow {
        id: 1,
        title: "Planet Earth".into(),
        summary: "Keep 3 unwatched episodes".into(),
        enabled: true,
    }])));
    shots.take("29-downloads.png");
    downloads.set_tab(3);
    downloads.set_trip_cap(1);
    downloads.set_trip_ready(true);
    downloads.set_trip_summary(
        "2 selected · estimated 2.4 GB of 5 GB · Video only, no extra files.".into(),
    );
    downloads.set_trip_items(ModelRc::new(VecModel::from(vec![
        "Planet Earth · S01E03 · 1.1 GB".into(),
        "Planet Earth · S01E04 · 1.3 GB".into(),
    ])));
    shots.take("29a-trip-mode.png");
    downloads.set_tab(4);
    downloads.set_connection_lines(ModelRc::new(VecModel::from(vec![
        "Home · Jellyfin · Reachable".into(),
        "Media room · Plex · Sign in again".into(),
        "AniList · Signed in".into(),
        "2 videos available offline".into(),
    ])));
    shots.take("29b-connections.png");
    downloads.set_tab(0);
    downloads.set_trip_ready(false);
    downloads.set_trip_items(ModelRc::default());
    downloads.set_connection_lines(ModelRc::default());
}

fn music_art(index: usize, blur: bool) -> Image {
    let palettes = [
        ([7, 23, 47], [247, 148, 106], [85, 140, 180]),
        ([28, 19, 53], [249, 159, 173], [141, 87, 136]),
        ([14, 33, 32], [241, 199, 110], [67, 144, 116]),
        ([33, 13, 31], [252, 119, 89], [119, 42, 75]),
        ([15, 31, 42], [201, 209, 250], [91, 131, 175]),
        ([25, 30, 55], [192, 154, 237], [107, 90, 163]),
    ];
    let (dark, bright, accent) = palettes[index % palettes.len()];
    let side = if blur { 32 } else { 360 };
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let mix = |left: [u8; 3], right: [u8; 3], amount: f32| -> [u8; 3] {
        std::array::from_fn(|channel| {
            (f32::from(left[channel]) * (1.0 - amount) + f32::from(right[channel]) * amount) as u8
        })
    };

    for (offset, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = (offset as u32 % side) as f32 / side as f32;
        let y = (offset as u32 / side) as f32 / side as f32;
        let horizon = 0.62
            + ((x * 8.6 + index as f32).sin() * 0.08)
            + ((x * 19.0 + index as f32).sin() * 0.025);

        let sun = ((x - 0.58).powi(2) + (y - 0.46).powi(2)).sqrt();
        let ring = (sun - 0.22).abs() < 0.003 || (sun - 0.25).abs() < 0.002;
        let noise = ((offset.wrapping_mul(40503) % 103) as f32 / 103.0) * 0.065;

        let tones = if blur {
            mix(dark, accent, (1.09 - sun * 2.0).clamp(0.0, 0.8))
        } else if y > horizon {
            mix(
                dark,
                accent,
                (1.0 - (y - horizon) * 6.0).clamp(0.0, 0.45) + noise,
            )
        } else if sun < 0.16 || ring {
            mix(bright, accent, ((y - 0.32) * 1.2 + noise).clamp(0.0, 0.6))
        } else {
            mix(dark, accent, (y * 0.8 + noise).clamp(0.0, 1.0))
        };

        *pixel = Rgba8Pixel::new(tones[0], tones[1], tones[2], 255);
    }

    Image::from_rgba8(buffer)
}

fn music_card(title: &str, subtitle: &str, index: usize) -> MusicCardData {
    MusicCardData {
        title: title.into(),
        subtitle: subtitle.into(),
        has_image: true,
        image: music_art(index, false),
        ..MusicCardData::default()
    }
}

fn music_cards(rows: &[MusicCardData]) -> ModelRc<MusicCardData> {
    ModelRc::new(VecModel::from(rows.to_vec()))
}

fn review_music(shots: &Shots) {
    let data = shots.ui.global::<MusicData>();
    let albums = [
        music_card("Low Orbit", "Night Atlas · 2024", 0),
        music_card("Glass Harbor", "Mira Vale · 2025", 1),
        music_card("Beneath the Pines", "Cedar & Coast · 2023", 2),
        music_card("Orange Street", "Soft Weather · 2025", 3),
        music_card("The Quiet Hours", "Northing · 2021", 4),
        music_card("Slow Signal", "Juniper Field · 2024", 5),
    ];
    let artists = [
        music_card("Night Atlas", "", 0),
        music_card("Mira Vale", "", 1),
        music_card("Cedar & Coast", "", 2),
        music_card("Soft Weather", "", 3),
        music_card("Northing", "", 4),
        music_card("Juniper Field", "", 5),
    ];
    let played = [
        music_card("Signal at Dusk", "Night Atlas", 0),
        music_card("Salt on the Window", "Mira Vale", 1),
        music_card("Hollow Branches", "Cedar & Coast", 2),
        music_card("Passenger Lights", "Soft Weather", 3),
        music_card("Upstream", "Northing", 4),
        music_card("A Place for Rain", "Juniper Field", 5),
    ];
    let playlists = [
        music_card("After Hours", "", 5),
        music_card("Night Drive", "", 3),
        music_card("Sunday Morning", "", 2),
    ];
    let tracks = [
        ("First Light", "2:16"),
        ("Signal at Dusk", "4:09"),
        ("Low Orbit", "5:12"),
        ("Blue Fluorescence", "3:27"),
        ("The Last Frequency", "4:45"),
        ("Southbound", "3:34"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (title, duration))| MusicCardData {
        title: title.into(),
        subtitle: "Night Atlas".into(),
        position: (index + 1).to_string().into(),
        duration: duration.into(),
        ..MusicCardData::default()
    })
    .collect::<Vec<_>>();

    shots.ui.set_page(PageKind::Music);
    shots.ui.set_rail_current(3);
    shots.ui.set_menu_current(3);
    data.set_mode(MusicMode::Library);
    data.set_status("Loading music…".into());
    shots.take("42-music-loading.png");

    data.set_status("No artists found on your connected music libraries.".into());
    shots.take("42-music-empty.png");

    data.set_status("".into());
    data.set_played(music_cards(&played));
    data.set_added(music_cards(&albums));
    data.set_cards(music_cards(&artists));
    data.set_tab(0);
    shots.take("42-music-home.png");

    data.set_tab(1);
    data.set_cards(music_cards(&albums));
    shots.take("42-music-albums.png");

    data.set_tab(2);
    data.set_cards(music_cards(&playlists));
    shots.take("42-music-playlists.png");

    data.set_tab(3);
    data.set_cards(ModelRc::default());
    data.set_tracks(music_cards(&tracks));
    shots.take("42-music-songs.png");

    data.set_scroll(0.0);
    data.set_mode(MusicMode::Artist);
    data.set_header(music_card("Night Atlas", "", 0));
    data.set_cards(music_cards(&[
        albums[0].clone(),
        music_card("Between Satellites", "Night Atlas · 2022", 4),
        music_card("Transmission", "Night Atlas · 2019", 5),
    ]));
    shots.take("42-music-artist.png");

    data.set_mode(MusicMode::Album);
    data.set_cards(ModelRc::default());
    data.set_header(albums[0].clone());
    shots.take("42-music-album.png");

    data.set_mode(MusicMode::Playlist);
    data.set_header(playlists[0].clone());
    shots.take("42-music-playlist.png");

    data.set_visible(true);
    data.set_current(played[0].clone());
    data.set_album("Low Orbit".into());
    data.set_backdrop(music_art(0, true));
    data.set_has_backdrop(true);
    data.set_volume(0.76);
    data.set_progress(0.36);
    data.set_elapsed("1:30".into());
    data.set_total("4:09".into());
    data.set_can_next(true);
    data.set_seekable(true);
    data.set_queue_index(1);
    data.set_queue(music_cards(&tracks));
    shots.take("42-music-mini-playing.png");

    data.set_mode(MusicMode::Album);
    data.set_header(albums[0].clone());
    data.set_paused(true);
    shots.take("42-music-mini-paused.png");

    data.set_paused(false);
    data.set_expanded(true);
    data.set_lyric_status("Lyrics are unavailable for this track.".into());
    shots.take("42-music-now-playing-no-lyrics.png");

    data.set_lyrics(ModelRc::new(VecModel::from(
        [
            "The windows hold the last of the day",
            "And the streetlights come on one by one",
            "Send a signal through the blue",
            "I can hear it coming back to you",
            "Somewhere past the quiet hour",
            "Count the lights along the shoreline",
            "I can hear it coming back to you",
            "Stay until the morning comes",
        ]
        .map(slint::SharedString::from)
        .to_vec(),
    )));
    data.set_lyric(2);
    shots.take("42-music-now-playing.png");

    data.set_queue_open(true);
    shots.take("42-music-queue.png");

    data.set_queue_open(false);
    data.set_expanded(false);
    data.set_visible(false);
}

fn review_settings(shots: &Shots) {
    let ui = &shots.ui;
    let data = ui.global::<SettingsData>();
    let mut settings = akaru_app::ProfileSettings::default();
    let bindings: Vec<_> = crate::shortcuts::bindings().collect();

    let show = |panel: SettingsPanel, rows: Vec<SettingRow>| {
        let (heading, description) = crate::pages::settings::heading(panel);

        data.set_panel(panel);
        data.set_heading(heading.into());
        data.set_description(description.into());
        crate::pages::settings::present(ui, panel, rows);
    };
    let restyle = |settings: &akaru_app::ProfileSettings| {
        crate::appearance::apply(ui, settings, &[]);
        crate::appearance::choices(ui, settings, &[]);
    };

    ui.set_rail_current(crate::navigation::RAIL_SETTINGS);
    ui.set_menu_current(-1);
    ui.set_page(PageKind::Settings);
    restyle(&settings);
    show(
        SettingsPanel::Appearance,
        crate::pages::settings::appearance_rows(&settings),
    );
    shots.take("43-settings-appearance.png");

    ui.global::<SettingsData>().set_accent_picker_open(true);
    ui.global::<SettingsData>().set_background_picker_open(true);
    ui.global::<SettingsData>().set_appearance_scroll(-1000.0);
    shots.take("43-settings-colour-pickers.png");
    ui.global::<SettingsData>().set_appearance_scroll(0.0);
    ui.global::<SettingsData>().set_accent_picker_open(false);
    ui.global::<SettingsData>()
        .set_background_picker_open(false);

    for (position, name) in [
        (NavigationPosition::Right, "right"),
        (NavigationPosition::Top, "top"),
        (NavigationPosition::Bottom, "bottom"),
    ] {
        settings.appearance.navigation_position = position;
        restyle(&settings);
        shots.take(&format!("43-settings-appearance-bar-{name}.png"));
    }

    for (theme, accent) in [("paper", None), ("ember", Some((0x39, 0xa7, 0x74)))] {
        crate::appearance::choose_theme(&mut settings, theme, &[]);
        settings.appearance.accent = accent.map(|(red, green, blue)| Rgb(red, green, blue));
        restyle(&settings);
        shots.take(&format!("44-settings-theme-{theme}.png"));
    }

    show(
        SettingsPanel::Sharing,
        crate::pages::settings::app_rows(Default::default()),
    );
    shots.take("45-settings-app.png");

    settings = akaru_app::ProfileSettings::default();
    restyle(&settings);
    show(
        SettingsPanel::Shortcuts,
        crate::pages::settings::shortcut_rows(&bindings, &settings),
    );
    data.set_recording("shortcut:player.ToggleMute".into());
    shots.take("46-settings-shortcuts.png");

    data.set_recording("".into());
    show(
        SettingsPanel::Player,
        crate::pages::settings::player_rows(&Default::default(), false, false),
    );
    shots.take("47-settings-player.png");

    show(
        SettingsPanel::Downloads,
        crate::pages::settings::download_rows(&Default::default()),
    );
    shots.take("48-settings-downloads.png");

    show(SettingsPanel::About, crate::pages::settings::about_rows());
    shots.take("49-settings-about.png");

    ui.set_rail_current(crate::navigation::RAIL_SCHEDULE);
    ui.set_page(PageKind::Schedule);

    for (position, name) in [
        (NavigationPosition::Right, "right"),
        (NavigationPosition::Top, "top"),
        (NavigationPosition::Bottom, "bottom"),
    ] {
        settings.appearance.navigation_position = position;
        restyle(&settings);
        shots.take(&format!("49-schedule-bar-{name}.png"));
    }

    crate::appearance::choose_theme(&mut settings, "paper", &[]);
    restyle(&settings);
    shots.take("49-schedule-bar-bottom-paper.png");

    restyle(&akaru_app::ProfileSettings::default());
}

fn review_streaming_title(shots: &Shots) {
    let title = shots.ui.global::<TitleData>();
    let data = shots.ui.global::<crate::StreamingData>();

    let original = title.get_header();
    let mut fixture = original.clone();

    fixture.title = "Skyline Festival".into();
    fixture.format_line = "2024 · Music · Anime".into();

    title.set_header(fixture);
    title.set_source_episode("Episode 7".into());
    title.set_source_drawer(true);
    data.set_available(true);
    data.set_episode_number(7);
    data.set_episode_count(12);
    data.set_needs_provider(true);

    for (tab, message, name) in [
        (
            1,
            "Install an online streaming provider to find episodes.",
            "60-streaming-online-empty.png",
        ),
        (
            2,
            "Install a torrent provider to search for releases.",
            "61-streaming-torrent-empty.png",
        ),
        (
            3,
            "Install a torrent provider to find releases for your debrid account.",
            "62-streaming-debrid-empty.png",
        ),
    ] {
        data.set_tab(tab);
        data.set_message(message.into());
        data.set_needs_account(tab == 3);
        shots.take(name);
    }

    data.set_needs_provider(false);
    data.set_needs_account(false);
    data.set_message("".into());
    data.set_providers(ModelRc::new(VecModel::from(vec![
        "Across providers".into(),
        "Sample Library".into(),
    ])));
    data.set_provider_index(1);
    data.set_tab(1);
    data.set_mapping_open(true);
    data.set_mapped_series("sample-series".into());
    data.set_episode_offset("12".into());
    data.set_rows(ModelRc::new(VecModel::from(vec![
        crate::StreamRow {
            title: "Sample Library · Main server".into(),
            detail: "1080p".into(),
            action: "Play".into(),
            secondary: "Play & prefer".into(),
            download: "".into(),
            ..Default::default()
        },
        crate::StreamRow {
            title: "Sample Library · Backup".into(),
            detail: "720p".into(),
            action: "Play".into(),
            secondary: "Play & prefer".into(),
            download: "".into(),
            ..Default::default()
        },
    ])));
    shots.take("63-streaming-online.png");

    data.set_auto_select(true);
    source_browser::set_releases(&shots.ui, 2);
    shots.take("64-streaming-torrent-search.png");
    data.set_focused_result(15);
    shots.take("64a-streaming-last-result.png");
    data.set_focused_result(-1);
    data.set_release_labels(ModelRc::default());
    data.set_release_facts(ModelRc::default());
    data.set_file_picker(true);
    data.set_rows(ModelRc::new(VecModel::from(vec![
        crate::StreamRow {
            title: "Skyline Festival – 06.mkv".into(),
            detail: "1100.0 MiB".into(),
            action: "Play".into(),
            secondary: "".into(),
            download: "Download torrent".into(),
            ..Default::default()
        },
        crate::StreamRow {
            title: "Skyline Festival – 07.mkv".into(),
            detail: "1240.0 MiB".into(),
            action: "Play".into(),
            secondary: "".into(),
            download: "Download torrent".into(),
            ..Default::default()
        },
    ])));
    shots.take("65-streaming-batch-picker.png");

    source_browser::set_releases(&shots.ui, 3);
    data.set_cached_debrid(true);
    shots.take("66-streaming-debrid.png");

    data.set_tab(0);
    data.set_available(false);
    data.set_search_open(false);
    data.set_smart_search(false);
    data.set_episode_number(0);
    data.set_episode_count(0);
    data.set_release_labels(ModelRc::default());
    data.set_release_facts(ModelRc::default());
    data.set_additional_providers(ModelRc::default());
    data.set_rows(ModelRc::default());
    title.set_header(original);
}

fn review_streaming_settings(shots: &Shots) {
    let ui = &shots.ui;
    let data = ui.global::<SettingsData>();
    let app = akaru_app::App::synthetic().unwrap();
    let settings = akaru_app::streaming::StreamingSettings {
        torrent_client: akaru_app::streaming::TorrentClient::QBittorrent,
        ..Default::default()
    };
    let (heading, description) = crate::pages::settings::heading(SettingsPanel::Streaming);

    ui.set_page(PageKind::Settings);
    ui.set_rail_current(crate::navigation::RAIL_SETTINGS);
    data.set_panel(SettingsPanel::Streaming);
    data.set_heading(heading.into());
    data.set_description(description.into());
    crate::pages::settings::present(
        ui,
        SettingsPanel::Streaming,
        crate::pages::settings::streaming_rows(&app, &settings, [true; 3], Some([false; 4])),
    );
    shots.take("67-streaming-settings.png");

    data.set_streaming_account_label("TorBox".into());
    data.set_streaming_linkable(true);
    data.set_streaming_use_key(false);
    data.set_streaming_login(true);
    shots.take("68-streaming-account.png");

    data.set_streaming_link_code("231307".into());
    data.set_streaming_link_address("tor.box/link".into());
    data.set_streaming_link_status("Waiting for you to approve it…".into());
    shots.take("68b-streaming-account-linking.png");

    data.set_streaming_link_code("".into());
    data.set_streaming_link_status("".into());
    data.set_streaming_use_key(true);
    shots.take("68c-streaming-account-key.png");

    data.set_streaming_login(false);
    data.set_streaming_use_key(false);
    data.set_search("debrid".into());
    data.set_section_hits(ModelRc::new(VecModel::from(
        (0..14).map(|index| index == 8).collect::<Vec<_>>(),
    )));
    data.set_heading("Search".into());
    data.set_description("Matching settings from every section.".into());
    shots.take("68d-settings-search.png");
    data.set_search("".into());
    data.set_heading(heading.into());
    data.set_description(description.into());

    data.set_torrent_client_label("qBittorrent".into());
    data.set_torrent_client_url("http://127.0.0.1:8080".into());
    data.set_torrent_client_edit(true);
    shots.take("69-streaming-client.png");
    data.set_torrent_client_edit(false);
}

fn strings(items: &[&str]) -> ModelRc<slint::SharedString> {
    ModelRc::new(VecModel::from(
        items
            .iter()
            .map(|item| slint::SharedString::from(*item))
            .collect::<Vec<_>>(),
    ))
}

fn seerr_card(index: u8, title: &str, subtitle: &str, badge: &str) -> Poster {
    Poster {
        id: i32::from(index),
        title: title.into(),
        season: subtitle.into(),
        format_line: subtitle.into(),
        status_label: badge.into(),
        action: "Request".into(),
        cover: still(index.wrapping_mul(37)),
        ..Default::default()
    }
}

fn seerr_request(title: &str, detail: &str, status: &str, hue: u8) -> SeerrRequestRow {
    SeerrRequestRow {
        title: title.into(),
        detail: detail.into(),
        status: status.into(),
        cancellable: status == "Pending approval",
        poster: still(hue),
        poster_url: "".into(),
    }
}

fn seerr_season(label: &str, detail: &str, selectable: bool, selected: bool) -> SeerrSeason {
    SeerrSeason {
        label: label.into(),
        detail: detail.into(),
        selectable,
        selected,
    }
}

fn seerr_rails() -> Vec<SeerrRail> {
    [("Trending", 0), ("Popular films", 8), ("Popular shows", 16)]
        .into_iter()
        .map(|(title, offset)| {
            let cards = (0..8)
                .map(|index| {
                    let number = offset + index;
                    let badge = match number % 5 {
                        0 => "Available",
                        1 => "Requested",
                        2 => "1/3 seasons",
                        3 => "Pending approval",
                        _ => "",
                    };
                    let subtitle = if number % 2 == 0 {
                        "Film · 2025"
                    } else {
                        "Show · 2024"
                    };

                    seerr_card(
                        number,
                        &format!("Sample title {}", number + 1),
                        subtitle,
                        badge,
                    )
                })
                .collect::<Vec<_>>();

            SeerrRail {
                title: title.into(),
                cards: ModelRc::new(VecModel::from(cards)),
            }
        })
        .collect()
}

fn review_seerr(shots: &Shots) {
    let ui = &shots.ui;
    let seerr = ui.global::<SeerrData>();
    let settings = ui.global::<SettingsData>();
    let (heading, description) = crate::pages::settings::heading(SettingsPanel::Requests);
    let requests = vec![
        seerr_request(
            "Skyline Festival",
            "Show · Season 2 · asked 2026-12-10",
            "Pending approval",
            40,
        ),
        seerr_request(
            "Northern Lights",
            "Film · 4K · asked 2026-12-02",
            "Approved",
            120,
        ),
        seerr_request(
            "The Quiet Harbour",
            "Film · asked 2026-11-20",
            "Available",
            200,
        ),
    ];
    let seasons = vec![
        seerr_season("Season 1", "Available", false, false),
        seerr_season("Season 2", "12 episodes", true, true),
        seerr_season("Season 3", "12 episodes", true, false),
    ];

    ui.set_page(PageKind::Settings);
    ui.set_rail_current(crate::navigation::RAIL_SETTINGS);
    settings.set_panel(SettingsPanel::Requests);
    settings.set_heading(heading.into());
    settings.set_description(description.into());
    seerr.set_connected(false);
    seerr.set_address("requests.home.arpa".into());
    seerr.set_methods(strings(&["Jellyfin account", "Seerr account"]));
    seerr.set_method(0);
    seerr.set_identity_label("Username".into());
    seerr.set_message("Found Requests (Jellyseerr). Choose how to sign in.".into());
    shots.take("110-seerr-connect.png");

    seerr.set_connected(true);
    seerr.set_message("".into());
    seerr.set_account_line("Ana on Requests".into());
    seerr.set_server_line("https://requests.home.arpa/".into());
    seerr.set_abilities_line(
        "Can request films and shows · 4K shows · chooses server, quality and folder".into(),
    );
    seerr.set_requests(ModelRc::new(VecModel::from(requests)));
    shots.take("111-seerr-requests.png");

    ui.set_page(PageKind::Discover);
    ui.set_menu_current(-1);
    ui.set_tabs(strings(&["Anime", "Schedule", "Manga", "Movies & TV"]));
    ui.set_tab(3);
    seerr.set_discover_tab(3);
    seerr.set_rails(ModelRc::new(VecModel::from(seerr_rails())));
    shots.take("112-seerr-discover.png");

    seerr.set_sheet_open(true);
    seerr.set_sheet_title("Skyline Festival".into());
    seerr.set_sheet_subtitle("Show · 2024 · 3 seasons · Animation, Drama".into());
    seerr.set_sheet_overview(
        "A summer festival on a floating city brings three friends back together.".into(),
    );
    seerr.set_sheet_poster(still(40));
    seerr.set_sheet_status("1/3 seasons".into());
    seerr.set_sheet_requestable(true);
    seerr.set_sheet_pick_seasons(true);
    seerr.set_sheet_seasons(ModelRc::new(VecModel::from(seasons)));
    seerr.set_sheet_can_4k(true);
    seerr.set_sheet_advanced(true);
    seerr.set_sheet_servers(strings(&["Sonarr"]));
    seerr.set_sheet_server("Sonarr".into());
    seerr.set_sheet_profiles(strings(&["HD-1080p", "Anime"]));
    seerr.set_sheet_profile("Anime".into());
    seerr.set_sheet_folders(strings(&["/tv", "/anime"]));
    seerr.set_sheet_folder("/anime".into());
    seerr.set_sheet_submit_label("Request 1 season".into());
    shots.take("113-seerr-request-show.png");

    seerr.set_sheet_title("Northern Lights".into());
    seerr.set_sheet_subtitle("Film · 2025 · Drama".into());
    seerr.set_sheet_overview("Two strangers chase the aurora across a frozen coast.".into());
    seerr.set_sheet_poster(still(120));
    seerr.set_sheet_status("Available".into());
    seerr.set_sheet_requestable(false);
    seerr.set_sheet_pick_seasons(false);
    seerr.set_sheet_can_4k(false);
    seerr.set_sheet_advanced(false);
    seerr.set_sheet_submit_label("Request".into());
    shots.take("114-seerr-request-film.png");

    seerr.set_sheet_open(false);
    seerr.set_discover_tab(-1);
    ui.set_tab(0);

    let search = ui.global::<SearchData>();
    let request = |title: &str, detail: &str, tmdb_id: u32| {
        SearchEntry::request(title, detail, akaru_app::seerr::MediaKind::Movie, tmdb_id)
    };
    let results = [
        SearchEntry::heading("Home media server"),
        SearchEntry::page("Orbit", "Movie · 2021", "title", Page::Home),
        SearchEntry::heading("Request with Seerr"),
        request("Orbit Line", "Film · 2025", 11),
        request("Orbital Station", "Show · 2024 · 1/3 seasons", 22),
        request("Orbit Run", "Film · 2019 · Requested", 33),
    ];

    ui.set_page(PageKind::Search);
    ui.set_rail_current(7);
    ui.set_menu_current(-1);
    search.set_sources(strings(&[
        "All sources",
        "Media servers",
        "Request with Seerr",
    ]));
    search.set_source(0);
    search.set_query("orbit".into());
    search.set_status("4 results".into());
    search.set_rows(search_rows(&results));
    search.set_selected(3);
    shots.take("115-seerr-search.png");
    search.set_rows(ModelRc::default());
    search.set_selected(-1);
}

fn offscreen_window() -> (Pump, AppWindow, SlintContext) {
    let (sender, events) = std::sync::mpsc::channel();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(std::cell::Cell::new(Duration::ZERO));

    let context = SlintContext::new(Box::new(super::CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }));
    let pump = Pump {
        clock,
        events,
        window: window.clone(),
        pixels: RefCell::new(vec![slint::Rgb8Pixel::default(); 640 * 400]),
        width: 640,
    };
    let ui = AppWindow::new().unwrap();

    window.set_size(PhysicalSize::new(640, 400));
    ui.show().unwrap();

    (pump, ui, context)
}

#[test]
fn every_bar_position_insets_the_content_on_its_own_edge() {
    let (_pump, ui, _context) = offscreen_window();
    let layout = ui.global::<ShellLayout>();
    let mut settings = akaru_app::ProfileSettings::default();

    for position in [
        NavigationPosition::Left,
        NavigationPosition::Right,
        NavigationPosition::Top,
        NavigationPosition::Bottom,
    ] {
        settings.appearance.navigation_position = position;
        crate::appearance::apply(&ui, &settings, &[]);

        let insets = [
            layout.get_left(),
            layout.get_right(),
            layout.get_page_top() - layout.get_strip_height(),
            layout.get_bottom(),
        ];
        let occupied: Vec<_> = insets.iter().map(|inset| *inset > 0.0).collect();
        let expected = match position {
            NavigationPosition::Left => [true, false, false, false],
            NavigationPosition::Right => [false, true, false, false],
            NavigationPosition::Top => [false, false, true, false],
            NavigationPosition::Bottom => [false, false, false, true],
        };

        assert_eq!(occupied, expected, "{position:?}");
        assert_eq!(layout.get_top(), 0.0);
        ui.set_window_buttons(false);
        assert_eq!(layout.get_page_top(), if position == NavigationPosition::Top { 84.0 } else { 0.0 });
        ui.set_window_buttons(true);
    }
}

#[test]
fn choosing_a_theme_restyles_the_window_without_a_restart() {
    let (_pump, ui, _context) = offscreen_window();
    let theme = ui.global::<Theme>();
    let mut settings = akaru_app::ProfileSettings::default();

    crate::appearance::apply(&ui, &settings, &[]);

    let dark = theme.get_background();

    crate::appearance::choose_theme(&mut settings, "paper", &[]);
    crate::appearance::apply(&ui, &settings, &[]);

    let light = theme.get_background();
    let brightness =
        |color: Color| u32::from(color.red()) + u32::from(color.green()) + u32::from(color.blue());

    assert_ne!(dark, light);
    assert!(brightness(light) > brightness(dark));

    settings.appearance.accent = Some(Rgb(0x39, 0xa7, 0x74));
    crate::appearance::apply(&ui, &settings, &[]);

    assert_eq!(
        ui.global::<SettingsData>().get_preview().accent,
        Color::from_rgb_u8(0x39, 0xa7, 0x74)
    );
}

fn review_search(shots: &Shots) {
    let ui = &shots.ui;
    let search = ui.global::<SearchData>();
    let palette = ui.global::<SpotlightData>();
    let navigation = Page::Home;
    let result = |title: &str, detail: &str, kind: &str| {
        SearchEntry::page(title, detail, kind, navigation.clone())
    };
    let results = [
        SearchEntry::heading("Local library"),
        result("The Last Orbit", "Anime · 2022", "title"),
        SearchEntry::heading("Home media server"),
        result("Orbit", "Movie · 2021", "title"),
        result("Orbital Station", "Show · 2024", "title"),
        SearchEntry::heading("AniList · Anime"),
        result("Orbit Breakers", "Anime · 2025", "title"),
        SearchEntry::heading("AniList · Manga"),
        result("Life in Orbit", "Manga · 2020", "manga"),
        SearchEntry::heading("Installed extensions"),
        result("Orbital Catalog", "Metadata provider", "extension"),
    ];

    ui.set_page(PageKind::Search);
    ui.global::<ExtensionsData>().set_update_count(0);
    ui.set_rail_current(7);
    ui.set_menu_current(-1);
    search.set_sources(ModelRc::new(VecModel::from(vec![
        "All sources".into(),
        "Local library".into(),
        "Media servers".into(),
        "AniList anime".into(),
        "AniList manga".into(),
    ])));
    search.set_source(0);
    search.set_query("".into());
    search.set_status("Enter a title to search your sources.".into());
    search.set_rows(ModelRc::default());
    search.set_selected(-1);
    shots.take("70-search-empty.png");

    search.set_query("orbit".into());
    search.set_status("6 results".into());
    search.set_rows(search_rows(&results));
    search.set_selected(3);
    search.set_cards(ModelRc::new(VecModel::from(
        results
            .iter()
            .filter(|entry| entry.page.is_some())
            .enumerate()
            .map(|(index, entry)| crate::SearchCard {
                row: index as i32,
                poster: Poster {
                    id: index as i32,
                    title: entry.row.title.clone(),
                    season: entry.row.detail.clone(),
                    cover: music_art(index, false),
                    ..Default::default()
                },
            })
            .collect::<Vec<_>>(),
    )));
    shots.take("71-search-results.png");

    search.set_rows(ModelRc::default());
    search.set_selected(-1);
    search.set_cards(ModelRc::default());
    search.set_status("Searching…".into());
    shots.take("72-search-loading.png");

    search.set_query("distant constellations".into());
    search.set_status("No results from the available sources.".into());
    search.set_notice("Unavailable: Home media server".into());
    shots.take("73-search-unavailable.png");

    search.set_query("orbit".into());
    search.set_status("6 results".into());
    search.set_notice("".into());
    search.set_rows(search_rows(&results));
    palette.set_open(true);
    palette.set_rows(search_rows(&[
        SearchEntry::heading("Continue watching"),
        result("The Last Orbit", "", "title"),
        SearchEntry::heading("Go to"),
        result("Search", "", "search"),
        result("Home", "", "home"),
        result("Libraries", "", "libraries"),
        result("Discover", "", "discover"),
    ]));
    palette.set_selected(1);
    shots.take("74-spotlight-navigation.png");

    palette.set_query("/".into());
    palette.set_rows(search_rows(&[
        SearchEntry::heading("Commands"),
        result("/anime", "Search AniList anime", "command"),
        result("/manga", "Search AniList manga", "command"),
        result("/library", "Search the local library", "command"),
        result("/search", "Search all sources", "command"),
        result("/magnet", "Send a magnet link", "command"),
        result("/logs", "Show recent logs", "command"),
    ]));
    palette.set_selected(2);
    palette.set_scroll(0.0);
    shots.take("75-spotlight-commands.png");

    let mut appearance = akaru_app::settings::ProfileSettings::default();

    appearance.appearance.navigation_position = NavigationPosition::Bottom;
    appearance.interface.theme.scheme = akaru_app::settings::ThemeScheme::Light;
    crate::appearance::apply(ui, &appearance, &[]);

    palette.set_query("/manga orbit".into());
    palette.set_status("1 result".into());
    palette.set_rows(search_rows(&[
        results[7].clone(),
        results[8].clone(),
        result("Open in Search", "orbit", "search"),
    ]));
    palette.set_selected(1);
    palette.set_scroll(0.0);
    shots.take("76-spotlight-results-paper.png");

    crate::appearance::apply(ui, &akaru_app::settings::ProfileSettings::default(), &[]);

    palette.set_query("/logs".into());
    palette.set_status("".into());
    palette.set_rows(search_rows(&[
        SearchEntry::heading("Recent logs"),
        result("INFO · Catalog", "Local library indexed", "log"),
        result("INFO · akaru", "Application started", "log"),
    ]));
    palette.set_selected(1);
    shots.take("77-spotlight-logs.png");

    palette
        .set_query("/magnet magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into());
    palette.set_rows(search_rows(&[result(
        "Send magnet link",
        "Use the configured torrent client",
        "command",
    )]));
    palette.set_selected(0);
    shots.take("78-spotlight-magnet.png");
    palette.set_open(false);

    let data = ui.global::<TitleData>();

    ui.set_page(PageKind::Title);
    data.set_header(TitleHeader {
        title: "Life in Orbit".into(),
        kind: "Manga".into(),
        format_line: "2020 - Manga · 28 chapters".into(),
        synopsis: "A young engineer chronicles everyday life aboard a station on the edge of the solar system.".into(),
        banner: still(145),
        cover: still(100),
        ..Default::default()
    });
    data.set_actions(ModelRc::default());
    data.set_up_next(ModelRc::default());
    data.set_episodes(ModelRc::default());
    shots.take("79-search-manga-title.png");
}

#[test]
fn seerr_rails_take_the_discover_focus_on_the_movies_tab() {
    let (_pump, ui, _context) = offscreen_window();
    let shell = crate::shell::Shell::new(&ui);
    let seerr = ui.global::<SeerrData>();
    let focus = ui.global::<crate::FocusState>();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let press = |name: &str| shell.handle_key(&crate::keys::named(name).unwrap(), false);
    let mut rows = Vec::new();

    let sink = opened.clone();

    seerr.on_open_card(move |rail, card| sink.borrow_mut().push((rail, card)));
    seerr.set_discover_tab(3);
    seerr.set_rails(ModelRc::new(VecModel::from(seerr_rails())));
    ui.set_tabs(strings(&["Anime", "Schedule", "Manga", "Movies & TV"]));
    ui.set_tab(3);
    shell.set_active(true);
    shell.refresh_discover();

    for _ in 0..6 {
        press("down");
        rows.push(focus.get_row());
    }

    press("right");
    press("enter");

    assert!(
        rows.iter().all(|row| *row == 1 || (60..=62).contains(row)),
        "{rows:?}"
    );
    assert_eq!(rows.last(), Some(&62), "{rows:?}");
    assert_eq!(focus.get_index(), 1);
    assert_eq!(opened.borrow().as_slice(), &[(2, 1)]);
}

fn review_auto_downloader(shots: &Shots) {
    use akaru_app::{
        AniListId, AutoDownloaderTab, EpisodeRef, Timestamp, TitleKey,
        autodl::{
            AutoDownloadSnapshot, Condition, ConditionMode, Configuration, Destination,
            EpisodeSelection, EvaluationContext, Failure, Feed, Filters, MatchHint,
            MatchedEpisodes, ProfileCondition, QueueItem, QueueState, Release, Rule,
            ScoringProfile, Settings, Target, Ticket, TitleComparison, evaluate,
        },
    };

    use crate::{
        AutoDownloaderData, AutoListRow,
        pages::autodl::{
            condition_fields, feed_fields, model, profile_row, queue_row, rule_fields, rule_row,
            scoring_fields, settings_fields, show_simulation,
        },
    };

    let ui = &shots.ui;
    let data = ui.global::<AutoDownloaderData>();
    let title = TitleKey::AniList(AniListId::new(9851));
    let now = Timestamp::now();
    let rule = Rule {
        id: 33,
        title: title.clone(),
        name: "Glass Harbor".to_owned(),
        cover: None,
        aliases: vec!["The Glass Harbor".to_owned()],
        comparison: TitleComparison::Likely,
        episodes: EpisodeSelection::Next,
        offset: -12,
        filters: Filters {
            groups: vec!["North".to_owned()],
            resolutions: vec![1080],
            excluded_terms: vec!["Dub".to_owned()],
            min_seeders: Some(5),
            ..Filters::default()
        },
        providers: vec!["rss:4".into()],
        profile: Some(12),
        enabled: true,
    };
    let second = Rule {
        id: 34,
        name: "Orbit of Ash".to_owned(),
        title: TitleKey::AniList(AniListId::new(9852)),
        episodes: EpisodeSelection::Range { first: 1, last: 12 },
        offset: 0,
        ..rule.clone()
    };
    let third = Rule {
        id: 35,
        name: "The Last Lantern".to_owned(),
        title: TitleKey::AniList(AniListId::new(9853)),
        episodes: EpisodeSelection::Movie,
        offset: 0,
        enabled: false,
        ..rule.clone()
    };
    let profile = ScoringProfile {
        id: 12,
        name: "Preferred 1080p".into(),
        conditions: vec![
            ProfileCondition {
                mode: ConditionMode::Required,
                condition: Condition::Resolution(1080),
                points: 15,
            },
            ProfileCondition {
                mode: ConditionMode::Score,
                condition: Condition::Group("North".into()),
                points: 10,
            },
            ProfileCondition {
                mode: ConditionMode::Blocking,
                condition: Condition::Term("dub".into()),
                points: 0,
            },
        ],
        minimum_score: 15,
        delay_minutes: 20,
    };

    let queue = QueueItem {
        id: 31,
        rule: 33,
        title: rule.name.clone(),
        release: "[North] Glass Harbor - 19 (1080p)".into(),
        provider: "rss:4".into(),
        resolution: Some(1080),
        hint: MatchHint {
            title,
            episodes: MatchedEpisodes::Single {
                episode: EpisodeRef::Main { number: 7 },
                release_number: Some(19),
            },
        },
        score: 25,
        seeders: Some(42),
        ready_at: Timestamp::from_unix_millis(now.unix_millis() + 720_000),
        added_at: now,
        updated_at: now,
        source_secret: "review-item".into(),
        destination: Destination {
            target: Target::BuiltIn,
            root: None,
            client_directory: String::new(),
        },
        state: QueueState::Queued,
    };
    let snapshot = AutoDownloadSnapshot {
        configuration: Configuration {
            rules: vec![rule.clone(), second.clone(), third.clone()],
            profiles: vec![profile.clone()],
        },
        settings: Settings {
            enabled: true,
            target: Target::QBittorrent,
            feeds: vec![Feed {
                id: 4,
                name: "North releases".into(),
            }],
            library_root: Some("review".into()),
            client_directory: "/shared/anime".into(),
        },
        queue: vec![
            queue.clone(),
            QueueItem {
                id: 32,
                title: second.name.clone(),
                release: "[North] Orbit of Ash - 04 (1080p)".into(),
                state: QueueState::Running(Ticket::Downloads(vec!["review-32".into()])),
                ..queue.clone()
            },
            QueueItem {
                id: 33,
                release: "[North] Glass Harbor - 18 (1080p)".into(),
                state: QueueState::Finished,
                ..queue.clone()
            },
            QueueItem {
                id: 34,
                title: third.name.clone(),
                release: "[North] The Last Lantern (1080p)".into(),
                state: QueueState::Failed {
                    reason: Failure::Client,
                    ticket: None,
                },
                ..queue
            },
        ],
        providers: vec![("rss:4".into(), "North releases".into())],
        library_folders: vec![("review".into(), "/Media/Anime".into())],
    };
    let rule_rows = vec![
        rule_row(&rule, still(130)),
        rule_row(&second, still(74)),
        rule_row(&third, still(205)),
    ];

    ui.set_page(PageKind::AutoDownloader);
    ui.set_rail_current(Page::AutoDownloader(AutoDownloaderTab::Rules).rail_key());
    data.set_available(true);
    data.set_pending(2);
    data.set_tab(0);
    data.set_editor(0);
    data.set_busy(false);
    data.set_notice("".into());
    data.set_rules(model(rule_rows.clone()));
    data.set_profiles(model(
        snapshot.configuration.profiles.iter().map(profile_row),
    ));
    data.set_queue(model(snapshot.queue.iter().map(queue_row)));
    shots.take("90-auto-downloader-rules.png");

    let [identity, episodes, filters, sources] =
        rule_fields(&rule, &snapshot.configuration.profiles);

    data.set_editor(1);
    data.set_editor_title("Edit Glass Harbor".into());
    data.set_editing_existing(true);
    data.set_identity(model(identity));
    data.set_episodes(model(episodes));
    data.set_filters(model(filters));
    data.set_sources(model(sources));
    data.set_providers("North releases (rss:4)".into());
    shots.take("91-auto-downloader-rule-editor.png");

    let mut release = Release::parse("rss:4", "[North] Glass Harbor - 19 (1080p)");

    release.seeders = Some(42);

    let results = evaluate(
        &rule,
        Some(&profile),
        &[release],
        EvaluationContext {
            now,
            next_episode: Some(7),
            aired_at: Some(Timestamp::from_unix_millis(now.unix_millis() - 3_600_000)),
            episode_count: Some(12),
        },
    );

    show_simulation(&data, &results);
    shots.take("92-auto-downloader-simulation.png");

    data.set_editor(0);
    data.set_tab(1);
    data.set_simulation_summary("".into());
    shots.take("93-auto-downloader-profiles.png");

    data.set_editor(2);
    data.set_editor_title("Edit Preferred 1080p".into());
    data.set_scoring(model(scoring_fields(&profile)));
    data.set_conditions(model(condition_fields(&profile.conditions)));
    data.set_condition_count(3);
    shots.take("94-auto-downloader-profile-editor.png");

    data.set_editor(0);
    data.set_tab(2);
    shots.take("95-auto-downloader-queue.png");

    data.set_tab(3);
    data.set_settings(model(settings_fields(&snapshot)));
    data.set_feed_form(model(feed_fields()));
    data.set_feeds(model([AutoListRow {
        id: "4".into(),
        title: "North releases".into(),
        detail: "rss:4".into(),
        state: "RSS feed".into(),
        ..Default::default()
    }]));
    shots.take("96-auto-downloader-settings.png");

    data.set_tab(0);
    data.set_rules(ModelRc::default());
    data.set_available(false);
    shots.take("97-auto-downloader-setup.png");

    let mut appearance = akaru_app::settings::ProfileSettings::default();

    appearance.appearance.navigation_position = NavigationPosition::Bottom;
    appearance.interface.theme.scheme = akaru_app::settings::ThemeScheme::Light;
    crate::appearance::apply(ui, &appearance, &[]);
    data.set_notice("".into());
    data.set_available(true);
    data.set_rules(model(rule_rows));
    shots.take("98-auto-downloader-rules-paper.png");

    crate::appearance::apply(ui, &akaru_app::settings::ProfileSettings::default(), &[]);

    let settings = ui.global::<SettingsData>();
    let (heading, description) = crate::pages::settings::heading(SettingsPanel::AutoDownloader);

    ui.set_page(PageKind::Settings);
    ui.set_rail_current(Page::Settings(akaru_app::SettingsTab::AutoDownloader).rail_key());
    settings.set_panel(SettingsPanel::AutoDownloader);
    settings.set_heading(heading.into());
    settings.set_description(description.into());
    crate::pages::settings::present(
        ui,
        SettingsPanel::AutoDownloader,
        crate::pages::settings::auto_download_rows(&snapshot.settings),
    );
    shots.take("99-auto-downloader-preferences.png");
}

fn review_link(shots: &Shots) {
    use akaru_app::{
        LibraryRoot, LibraryRootId,
        link::{LinkPreferences, PairQr},
        settings::ThemeScheme,
    };

    use crate::{LinkChatRow, LinkData, LinkDeviceRow, LinkFileRow, LinkPanel};

    let ui = &shots.ui;
    let data = ui.global::<LinkData>();
    let settings = ui.global::<SettingsData>();
    let video = ui.global::<VideoData>();

    crate::appearance::apply(ui, &akaru_app::ProfileSettings::default(), &[]);
    ui.set_page(PageKind::Home);
    ui.set_rail_current(crate::navigation::RAIL_HOME);
    data.set_enabled(true);
    data.set_open(true);
    shots.take("120-link-empty.png");

    data.set_connected(1);
    data.set_devices(ModelRc::new(VecModel::from(vec![
        LinkDeviceRow {
            index: 0,
            name: "Living room".into(),
            detail: "Connected · a9c721".into(),
            online: true,
            remote: true,
            approved: true,
            party: "Orbit Station · Episode 4".into(),
        },
        LinkDeviceRow {
            index: 1,
            name: "Travel laptop".into(),
            detail: "Offline · 17f333".into(),
            ..Default::default()
        },
    ])));
    shots.take("121-link-devices.png");

    let payload =
        "akaru-link:1:Zml4dHVyZS1hZGRyZXNzLWZvci1hLWRpc3BsYXktb25seS1zYXRyYS1saW5rLWludml0ZQ";
    let qr = PairQr::encode(payload).unwrap();

    data.set_panel(LinkPanel::Invite);
    data.set_invite_address(payload.into());
    data.set_invite_code("41803571".into());
    data.set_invite_qr(crate::pages::link::qr_image(qr));
    shots.take("122-link-qr-invite.png");

    data.set_panel(LinkPanel::Join);
    shots.take("123-link-join-invite.png");

    data.set_panel(LinkPanel::Confirm);
    data.set_confirm_peer("Living room · a9c721".into());
    shots.take("124-link-confirm.png");

    data.set_panel(LinkPanel::Overview);
    data.set_tab(1);
    data.set_local_library(true);
    data.set_library("Anime".into());
    data.set_files(ModelRc::new(VecModel::from(vec![
        LinkFileRow {
            index: 0,
            name: "Orbit Station · Episode 4.mkv".into(),
            size: "624.1 MB".into(),
        },
        LinkFileRow {
            index: 1,
            name: "Orbit Station · Episode 5.mkv".into(),
            size: "598.7 MB".into(),
        },
        LinkFileRow {
            index: 2,
            name: "Cloud Circuit · Episode 1.mkv".into(),
            size: "704.2 MB".into(),
        },
    ])));
    shots.take("125-link-shared-library.png");

    data.set_tab(2);
    data.set_party("Cloud Circuit · Episode 1".into());
    data.set_hosting(true);
    shots.take("126-link-watch-parties.png");

    data.set_open(false);
    data.set_chat_open(true);
    data.set_participant_label("2 participants".into());
    data.set_chat(ModelRc::new(VecModel::from(vec![
        LinkChatRow {
            sender: "Living room".into(),
            message: "Ready when you are.".into(),
        },
        LinkChatRow {
            sender: "Travel laptop".into(),
            message: "Let’s start with the opening this time.".into(),
        },
    ])));
    ui.set_page(PageKind::Player);
    video.set_series_title("Cloud Circuit".into());
    video.set_episode_title("Episode 1".into());
    video.set_time_text("08:36 / 23:40".into());
    video.set_can_advance(false);
    video.set_progress(0.36);
    video.set_buffered(0.52);
    video.set_still(still(70));
    shots.take("127-link-watch-party-chat.png");

    data.set_party("".into());
    data.set_chat_open(false);
    ui.set_page(PageKind::Settings);
    ui.set_rail_current(crate::navigation::RAIL_SETTINGS);

    let (heading, description) = crate::pages::settings::heading(SettingsPanel::Link);
    let id = LibraryRootId::new("anime");
    let preferences = LinkPreferences {
        enabled: true,
        shared_root: Some(id.clone()),
        companion_remote: true,
    };
    let roots = [LibraryRoot::new(id, "/Media/Anime")];

    let rows = crate::pages::settings::link_rows(&preferences, &roots);

    settings.set_panel(SettingsPanel::Link);
    settings.set_heading(heading.into());
    settings.set_description(description.into());
    crate::pages::settings::present(ui, SettingsPanel::Link, rows);
    shots.take("128-link-settings.png");

    let mut appearance = akaru_app::ProfileSettings::default();

    appearance.appearance.navigation_position = NavigationPosition::Bottom;
    appearance.interface.theme.scheme = ThemeScheme::Light;
    crate::appearance::apply(ui, &appearance, &[]);
    data.set_open(true);
    data.set_panel(LinkPanel::Waiting);
    shots.take("129-link-waiting-paper.png");

    data.set_open(false);
    data.set_enabled(false);
}

fn review_window(width: u32, height: u32) -> (Pump, AppWindow, SlintContext) {
    let (sender, events) = std::sync::mpsc::channel();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(std::cell::Cell::new(Duration::ZERO));

    let context = SlintContext::new(Box::new(super::CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }));
    let pump = Pump {
        clock,
        events,
        window: window.clone(),
        pixels: RefCell::new(vec![
            slint::Rgb8Pixel::default();
            width as usize * height as usize
        ]),
        width: width as usize,
    };
    let ui = AppWindow::new().unwrap();

    window.set_size(PhysicalSize::new(width, height));
    ui.set_window_buttons(true);
    ui.show().unwrap();

    (pump, ui, context)
}

#[test]
#[ignore = "renders the title menu and metadata dialogs into AKARU_REVIEW_SHOTS"]
fn review_metadata_screens() {
    let output = PathBuf::from(
        std::env::var_os("AKARU_REVIEW_SHOTS").expect("AKARU_REVIEW_SHOTS names a folder"),
    );

    std::fs::create_dir_all(&output).unwrap();

    let (pump, ui, _context) = review_window(1440, 900);

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(1440, 900),
    };

    review_metadata(&shots);
}

fn match_row(title: &str, detail: &str, overview: &str, hue: usize, current: bool) -> MatchRow {
    MatchRow {
        title: title.into(),
        detail: detail.into(),
        overview: overview.into(),
        poster: music_art(hue, false),
        poster_url: "".into(),
        current,
    }
}

fn review_metadata(shots: &Shots) {
    let ui = &shots.ui;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let app = std::sync::Arc::new(akaru_app::App::synthetic().unwrap());

    let artwork =
        crate::artwork_store::ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let cards = crate::cards::Cards::new(
        artwork.clone(),
        crate::frames::Frames::open(directory.path().join("frames")),
    );
    let ctx = Context::new(
        ui,
        app.clone(),
        runtime.handle().clone(),
        cards,
        StoryboardStore::new(directory.path().join("storyboards"), 0),
        None,
        true,
    );
    let shelf = Shelf::find("all").unwrap();
    let snapshot = app.library(shelf.query()).view().snapshot();

    let posters: Vec<Poster> = snapshot
        .iter()
        .take(15)
        .enumerate()
        .map(|(index, card)| Poster {
            cover: music_art(index, false),
            ..ctx.cards.poster(card, crate::cards::Fetch::Later)
        })
        .collect();
    let library = ui.global::<LibraryData>();
    let metadata = crate::pages::metadata::MetadataUi::new(&ctx, ui);

    library.set_name("All titles".into());
    library.set_count(format!("{} titles", snapshot.len()).into());
    library.set_tabs(strings(&["Library"]));
    library.set_sorts(strings(&["Catalog order", "Title", "Newest", "Score"]));
    library.set_banner(music_art(1, false));
    library.set_posters(ModelRc::new(VecModel::from(posters)));
    ui.set_page(PageKind::Library);
    ui.set_menu_current(1);
    ui.set_rail_current(1);
    shots.pump.run_for(Duration::from_millis(300));
    shots.advance(Duration::from_millis(750));

    let posters = ui.global::<LibraryData>().get_posters();
    let first = posters
        .row_data(1)
        .expect("the synthetic library has posters");
    let menu = ui.global::<TitleMenu>();
    let data = ui.global::<MetadataData>();

    menu.invoke_request(first.id, first.title.clone(), 300.0, 840.0);

    assert!(menu.get_open());
    assert!(data.get_menu_items().row_count() >= 3);
    assert_eq!(data.get_menu_title(), first.title);

    shots.take("140-title-menu.png");

    menu.set_open(false);
    data.invoke_pick(1);

    let started = Instant::now();

    while data.get_busy() && started.elapsed() < Duration::from_secs(10) {
        shots.pump.step();
        std::thread::sleep(Duration::from_millis(16));
    }

    assert!(data.get_editor_open());
    assert_eq!(data.get_title(), first.title);

    data.set_studio("Studio Sunrise".into());
    data.set_rating("TV-14".into());
    data.set_original_title("カウボーイビバップ".into());
    shots.take("141-metadata-editor.png");

    data.set_year("19x8".into());
    data.invoke_save();
    shots.take("142-metadata-editor-error.png");
    data.invoke_close_editor();

    assert!(!data.get_editor_open());

    data.set_match_heading("Fix match".into());
    data.set_match_note("Pick the right entry for Cowboy Bebop. Plex results rematch it on Living Room; other sources replace the details shown in akaru.".into());
    data.set_providers(strings(&[
        "Plex",
        "AniList",
        "TVmaze",
        "Kitsu",
        "MyAnimeList",
        "Wikidata",
    ]));
    data.set_provider(0);
    data.set_query("Cowboy Bebop".into());
    data.set_query_year("1998".into());
    data.set_match_status("".into());
    data.set_results(ModelRc::new(VecModel::from(vec![
        match_row(
            "Cowboy Bebop",
            "1998 · Score 100",
            "In 2071, roughly fifty years after an accident with a hyperspace gateway made the Earth almost uninhabitable, humanity has colonized most of the rocky planets and moons of the Solar System.",
            0,
            true,
        ),
        match_row(
            "Cowboy Bebop",
            "2021 · Score 88",
            "A ragtag crew of bounty hunters chases down the galaxy's most dangerous criminals, saving the world for the right price.",
            3,
            false,
        ),
        match_row(
            "Cowboy Bebop: The Movie",
            "2001 · Score 74",
            "A terrorist explosion releases a deadly virus on the masses, and it's up to the bounty-hunting family on the Bebop to catch the cold-blooded culprit.",
            5,
            false,
        ),
    ])));
    data.set_match_open(true);
    shots.take("143-metadata-match-plex.png");

    data.set_provider(2);
    data.set_results(ModelRc::new(VecModel::from(vec![
        match_row(
            "Cowboy Bebop",
            "1998 · Animation · WOWOW · Action, Adventure, Anime",
            "In the year 2071, the crew of the spaceship Bebop travel the solar system trying to apprehend bounties.",
            1,
            false,
        ),
        match_row(
            "Cowboy Bebop",
            "2021 · Scripted · Netflix · Action",
            "",
            4,
            false,
        ),
    ])));
    shots.take("144-metadata-match-tvmaze.png");

    data.set_results(ModelRc::default());
    data.set_match_status("Kitsu has no matches for this search.".into());
    data.set_provider(3);
    shots.take("145-metadata-match-empty.png");
    data.set_match_open(false);

    drop(metadata);
    ui.set_page(PageKind::Home);
    ui.set_menu_current(0);
    ui.set_rail_current(0);
    runtime.block_on(app.shutdown());
}

#[test]
#[ignore = "renders Native My Lists, Stats, Schedule, and Metadata picker for visual review"]
fn review_native_redesign() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));

    std::fs::create_dir_all(&output).unwrap();

    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1920x1080".to_owned());
    let options = Options::parse(["--size".to_owned(), dimensions].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };
    let ui = &shots.ui;
    let data = ui.global::<MyListsData>();

    data.set_source("AniList".into());
    data.set_groups(strings(&["All lists", "Current", "Planning"]));

    let filters = [
        ["All genres", "Action"],
        ["All tags", "Space"],
        ["Highest score", "Title"],
        ["All formats", "TV"],
        ["All statuses", "Finished"],
        ["All seasons", "Spring"],
        ["Timeless", "1998"],
    ]
    .map(|choices| ListFilter {
        options: strings(&choices),
        selection: 0,
    });

    data.set_filters(ModelRc::from(filters.as_slice()));

    let names = [
        "Tokyo Ghoul √A",
        "Isekai Quartet 2",
        "86 EIGHTY-SIX",
        "AJIN: Demi-Human",
        "Agents of the Four Seasons: Dance of Spring",
        "Akame ga Kill!",
        "Attack on Titan",
        "Aura",
        "BOCCHI THE ROCK!",
        "Beck: Mongolian Chop Squad",
        "Bleach",
        "Bungo Stray Dogs",
    ];
    let cards = (0..96)
        .map(|index| ListRow {
            index: index as i32,
            name: names[index % names.len()].into(),
            caption: "Spring 2021".into(),
            cover: if index == 2 {
                Image::default()
            } else {
                music_art(index % 6, false)
            },
            detail: "7/12".into(),
            score: if index % 4 == 0 { "9.7" } else { "" }.into(),
            show_progress: index % 3 == 0,
            progress: if index % 3 == 0 { 0.58 } else { 0.0 },
            tone: Color::from_argb_encoded(0xff9886f0),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    data.set_sections(ModelRc::from(
        &[ListSection {
            name: "Current".into(),
            entries: ModelRc::from(cards.as_slice()),
            ..Default::default()
        }][..],
    ));
    ui.set_page(PageKind::MyLists);
    ui.set_rail_current(crate::navigation::RAIL_LISTS);
    ui.set_menu_current(Page::MyLists(Default::default()).menu_index());
    shots.take("my-lists.png");

    assert!(data.get_columns() >= 1);

    let data = ui.global::<StatsData>();

    data.set_metrics(ModelRc::from(
        [
            ("Shows", "172", "Episodes completed, including anime"),
            ("Movies", "34", "Movie plays completed"),
            ("Other video", "8", "Local and shared videos completed"),
            ("In progress", "9", "Video resume points"),
            ("Music", "92", "Tracks completed in akaru"),
            ("Live TV", "12", "Channel viewing sessions"),
            ("Manga", "57", "Chapters marked complete"),
            ("Books", "4", "Books finished in the reader"),
        ]
        .map(|(name, count, detail)| StatsMetric {
            name: name.into(),
            count: count.into(),
            detail: detail.into(),
        })
        .as_slice(),
    ));
    data.set_days(ModelRc::from(
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .zip([1, 5, 0, 3, 5, 8, 4])
            .map(|(label, count)| StatsDay {
                label: label.into(),
                count: count.to_string().into(),
                fraction: count as f32 / 8.0,
            })
            .collect::<Vec<_>>()
            .as_slice(),
    ));
    ui.set_page(PageKind::Stats);
    ui.set_rail_current(crate::navigation::RAIL_STATS);
    ui.set_menu_current(Page::Stats.menu_index());
    shots.take("stats.png");

    review_schedule(&shots);

    let schedule = ui.global::<ScheduleData>();
    let recent = schedule.get_upcoming().iter().take(3).collect::<Vec<_>>();

    schedule.set_recent(ModelRc::from(recent.as_slice()));
    schedule.set_scroll(0.0);
    shots.take("schedule-recent.png");
    review_metadata(&shots);

    let data = ui.global::<MetadataData>();

    data.set_match_heading("Choose a poster".into());
    data.set_match_note("Pick an image from Plex when available, or search a free catalogue. Nothing is changed until you save.".into());
    data.set_artwork_mode(true);
    data.set_title_search(true);
    data.set_landscape(false);
    data.set_provider(2);
    data.set_match_status("".into());
    data.set_results(ModelRc::from(
        (0..8)
            .map(|index| match_row("Cowboy Bebop", "TVmaze · 1998", "", index, index == 0))
            .collect::<Vec<_>>()
            .as_slice(),
    ));
    data.set_match_open(true);
    shots.take("metadata-artwork.png");
}

#[test]
fn discovery_clicks_and_scrolled_library_hover_use_visible_surfaces() {
    use slint::platform::PointerEventButton;

    const CHILD: &str = "AKARU_DISCOVER_AND_HOVER_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "screenshot::review_shots::discovery_clicks_and_scrolled_library_hover_use_visible_surfaces", "--nocapture"])
            .env(CHILD, "1")
            .output().unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();
    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: PhysicalSize::new(options.width, options.height),
    };
    let ui = &shots.ui;
    let solid = |r: u8, g: u8, b: u8| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(720, 340);

        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(pixels)
    };

    let move_to = |x, y| {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        shots.pump.step();
    };
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);

        move_to(x, y);
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        shots.pump.step();
    };

    session.router.start(Page::Discover);
    ui.set_slides(ModelRc::from(
        &[crate::Slide {
            id: 1,
            title: "Test featured title".into(),
            banner: solid(255, 255, 255),
            has_banner: true,
            ..Default::default()
        }][..],
    ));
    shots.advance(Duration::from_secs(2));

    let pixel = |x: usize, y: usize| shots.pump.pixels.borrow()[y * options.width as usize + x];

    assert!(pixel(1270, 100).r > 140);
    assert!(
        pixel(1270, 626).r < 30,
        "the Discover hero must fade before the visible bottom edge"
    );

    let trending = (0..12)
        .map(|id| Poster {
            id,
            title: format!("Test title {id}").into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    ui.set_trending(ModelRc::from(trending.as_slice()));
    shots.pump.step();
    // Sample in the outer gutter; scrolling can legitimately move a
    // bright card, label or control onto the old hero edge elsewhere.
    let gutter = options.width as usize - 5;
    let starting_brightness = pixel(gutter, 210).r;
    let mut saw_scroll = false;

    for delta_y in [-67.5, -81.25, 81.25, 500.0] {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(1230.0, 380.0),
            delta_x: 0.0,
            delta_y,
        });
        shots.advance(Duration::from_millis(330));
        saw_scroll |= pixel(gutter, 210).r < starting_brightness.saturating_sub(15);
        for y in 624..635 {
            let value = pixel(gutter, y).r;
            let nearby = pixel(gutter, y - 2).r.max(pixel(gutter, y + 2).r);

            assert!(
                value <= nearby.saturating_add(12),
                "a bright seam at y={y}: {value} vs nearby {nearby}"
            );
        }
    }

    assert!(saw_scroll, "wheel events must scroll the Discover page");

    shots.advance(Duration::from_millis(300));

    click(248.0, 406.0);

    assert_eq!(session.router.current(), Page::Discover);
    assert_eq!(ui.get_tab(), 1);

    click(329.0, 92.0);

    assert_eq!(session.router.current(), Page::Discover);
    assert_eq!(ui.get_tab(), 2);

    click(163.0, 92.0);

    assert_eq!(ui.get_tab(), 0);

    click(1348.0, 406.0);
    click(1290.0, 486.0);

    assert_eq!(
        ui.get_tab(),
        ui.global::<crate::PlexDiscoverData>().get_tab_index()
    );

    click(1355.0, 92.0);
    click(1290.0, 139.0);

    assert_eq!(ui.get_tab(), 0);

    session.router.open(Page::library("all"));
    shots.pump.run_for(Duration::from_millis(220));

    let data = ui.global::<LibraryData>();

    data.set_continue_watching(HomeRail::default());

    let red = solid(237, 24, 21);
    let blue = solid(15, 75, 242);
    let red_url = "fixture://backdrop/red";
    let blue_url = "fixture://backdrop/blue";

    session.artwork.seed(red_url, &red);
    session.artwork.seed(blue_url, &blue);

    let posters = (0..30)
        .map(|id| Poster {
            id,
            title: (if id == 1 {
                "Attack on Titan".to_string()
            } else {
                format!("Library title {id}")
            })
            .into(),
            format_line: "2013 · Show".into(),
            action: "Play Episode 1".into(),
            cover: red.clone(),
            has_banner: true,
            banner_url: (if id == 1 { blue_url } else { red_url }).into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    data.set_posters(ModelRc::from(posters.as_slice()));
    data.set_banner(red.clone());
    data.set_scroll(-200.0);
    shots.pump.step();

    let hover = ui.global::<HoverCard>();
    let y = (345..850)
        .step_by(10)
        .find(|y| {
            move_to(460.0, *y as f32);
            hover.get_open() && hover.get_poster().id == 1
        })
        .expect("second library poster must be visible below the banner");

    move_to(461.0, y as f32 + 3.0);
    shots.advance(Duration::from_millis(155));
    shots.advance(Duration::from_millis(950));

    assert!(
        hover.get_open(),
        "hover preview should stay open as the pointer enters it"
    );
    assert_eq!(
        data.get_banner(),
        blue,
        "backdrop must follow the actual hovered preview"
    );
    assert!(
        pixel(1250, 120).b > pixel(1250, 120).r + 50,
        "the blue preview should remain visibly tinted while scrolled"
    );
    assert_eq!(data.get_scroll(), -200.0);

    let tile_x = hover.get_x().round() as usize;
    let tile_y = hover.get_y().round() as usize;
    let tile_right = (hover.get_x() + hover.get_width()).round() as usize;
    // The bright red poster has no place in the old poster's corner
    // pixels around the blue preview, even outside its rounded shape.
    for corner_x in [tile_x, tile_right - 12] {
        for py in tile_y..tile_y + 12 {
            for px in corner_x..corner_x + 12 {
                let p = pixel(px, py);

                assert!(p.r < 100 || p.r < p.b, "poster leaked at ({px}, {py})");
            }
        }
    }

    let footer_x = (hover.get_x() + hover.get_width() / 2.0) as usize;
    let footer_y = (hover.get_y() + hover.get_height() - 15.0).min(875.0) as usize;

    let footer = pixel(footer_x, footer_y);

    assert!(
        footer.r < 30 && footer.g < 30 && footer.b < 30,
        "the preview covers the original Library tile and caption"
    );

    if let Some(path) = std::env::var_os("AKARU_LIBRARY_HOVER_QA") {
        save(&PathBuf::from(path), &shots.pump, shots.size).unwrap();
    }

    move_to(165.0, y as f32 + 13.0);
    shots.advance(Duration::from_millis(200));

    let restored = pixel(footer_x, tile_y + 26);

    assert!(
        restored.r > 150 && restored.g < 70,
        "the original poster returns on mouse leave"
    );
    assert_eq!(
        data.get_banner(),
        red,
        "the next poster should replace the previous preview's backdrop"
    );
}

#[test]
#[ignore = "renders the provider statistics dashboards for desktop review"]
fn review_provider_dashboard() {
    use akaru_app::{
        ConnectedHistory, HistoryChart, HistoryChartKind, HistoryMetric, HistoryPoint,
        HistoryProvider,
    };

    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));

    std::fs::create_dir_all(&output).unwrap();

    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1600x1080".into());
    let options = Options::parse(["--size".to_owned(), dimensions].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };
    let ui = &shots.ui;

    ui.set_page(PageKind::Stats);
    ui.set_menu_current(Page::Stats.menu_index());
    ui.set_rail_current(crate::navigation::RAIL_STATS);

    let chart = |title, subtitle, kind, entries: &[(&str, u64)]| HistoryChart {
        title,
        subtitle,
        kind,
        points: entries
            .iter()
            .map(|(label, count)| HistoryPoint::new(*label, *count))
            .collect(),
    };
    let metrics = |entries: &[(&'static str, &str)]| {
        entries
            .iter()
            .map(|(label, value)| HistoryMetric {
                label,
                value: (*value).into(),
            })
            .collect()
    };

    let ani = ConnectedHistory {
        recent: Vec::new(),
        provider: HistoryProvider::AniList,
        name: "AniList · Anime".into(),
        scope:
            "Lifetime account statistics from AniList, including list progress from other players."
                .into(),
        values: metrics(&[
            ("Anime started", "197"),
            ("Episodes watched", "1875"),
            ("Watch time", "32.3d"),
            ("Mean score", "7.9"),
            ("Started this year", "29"),
            ("Started last year", "83"),
        ]),
        insights: metrics(&[
            ("Most used score", "9.5 / 10 · 18 titles"),
            ("Completion", "34% · 66 of 197 started"),
            ("Top genre", "Action · 106 titles"),
            ("Peak start year", "2025 · 83 titles"),
        ]),
        contribution:
            "AniList-linked video watched in akaru: 3h 52m. This does not confirm sync to AniList."
                .into(),
        charts: vec![
            chart(
                "Score distribution",
                "Titles by score",
                HistoryChartKind::Bars,
                &[
                    ("1", 1),
                    ("2", 3),
                    ("3.5", 1),
                    ("4", 2),
                    ("5", 1),
                    ("6", 2),
                    ("7", 6),
                    ("8", 4),
                    ("8.5", 9),
                    ("9", 12),
                    ("9.5", 18),
                    ("10", 6),
                ],
            ),
            chart(
                "List status",
                "Share of titles by current status",
                HistoryChartKind::Ring,
                &[
                    ("Watching", 82),
                    ("Completed", 66),
                    ("Planning", 119),
                    ("Paused", 9),
                    ("Dropped", 37),
                    ("Repeating", 3),
                ],
            ),
            chart(
                "Formats",
                "Format mix by title count",
                HistoryChartKind::Ranking,
                &[
                    ("TV", 156),
                    ("Movie", 24),
                    ("ONA", 10),
                    ("TV Short", 3),
                    ("OVA", 2),
                    ("Special", 2),
                ],
            ),
            chart(
                "Top genres",
                "Most watched genres",
                HistoryChartKind::Ranking,
                &[
                    ("Action", 106),
                    ("Drama", 95),
                    ("Fantasy", 90),
                    ("Romance", 83),
                    ("Comedy", 72),
                ],
            ),
            chart(
                "Started by year",
                "Titles with a documented start date",
                HistoryChartKind::Line,
                &[("2023", 24), ("2024", 61), ("2025", 83), ("2026", 29)],
            ),
            chart(
                "Release years",
                "Titles by original release year",
                HistoryChartKind::Bars,
                &[
                    ("2014", 5),
                    ("2015", 8),
                    ("2016", 6),
                    ("2017", 9),
                    ("2018", 11),
                    ("2019", 13),
                    ("2020", 10),
                    ("2021", 14),
                    ("2022", 11),
                    ("2023", 14),
                    ("2024", 13),
                    ("2025", 16),
                    ("2026", 15),
                ],
            ),
        ],
        episodes: Some(1875),
        measured_watch_ms: 0,
    };
    let plex = ConnectedHistory {
        recent: Vec::new(),
        provider: HistoryProvider::Plex,
        name: "Home · Plex".into(),
        scope: "Played items still in this library.".into(),
        values: metrics(&[
            ("Movie plays", "140"),
            ("Episode plays", "711"),
            ("Track plays", "63"),
            ("Distinct media items", "610"),
        ]),
        insights: vec![],
        contribution: "Watched in akaru from this server: 5h 04m".into(),
        charts: vec![
            chart(
                "Media mix",
                "Share of plays recorded by this server",
                HistoryChartKind::Ring,
                &[("Movies", 140), ("Episodes", 711), ("Tracks", 63)],
            ),
            chart(
                "Plays by media type",
                "Recorded play counts",
                HistoryChartKind::Ranking,
                &[("Episodes", 711), ("Movies", 140), ("Tracks", 63)],
            ),
        ],
        episodes: Some(711),
        measured_watch_ms: 18_240_000,
    };
    let data = ui.global::<StatsData>();
    let local = akaru_app::ActivityStats {
        episodes_finished: 12,
        films_finished: 5,
        usage: akaru_app::PlaybackUsage {
            watched_ms: 35_200_000,
            listened_ms: 4_660_000,
            ..Default::default()
        },
        ..Default::default()
    };

    let views = [
        crate::pages::stats::overview(Some(&local), &[ani.clone(), plex.clone()]),
        crate::pages::stats::local_dashboard(Some(&local)),
        crate::pages::stats::connected_dashboard(&ani),
        crate::pages::stats::connected_dashboard(&plex),
    ];

    data.set_sections(ModelRc::from(views.as_slice()));
    shots.take("stats-unified.png");
    data.set_sections(ModelRc::from(&views[2..]));
    shots.take("stats-provider-sections.png");

    ui.set_page(PageKind::Libraries);
    ui.global::<crate::LibrariesData>().set_inventory_dashboard(
        crate::pages::libraries::storage_dashboard(vec![
            (
                "Movies".into(),
                Some(akaru_app::LibraryInventory {
                    movies: 61,
                    known_bytes: 83 * 1024 * 1024 * 1024,
                    sized_items: 61,
                    file_count: 63,
                    video_runtime_ms: 88 * 3_600_000,
                    bytes_by_resolution: [
                        ("4K+".into(), 60 * 1024 * 1024 * 1024),
                        ("1080p".into(), 23 * 1024 * 1024 * 1024),
                    ]
                    .into(),
                    bytes_by_codec: [
                        ("H.265 / HEVC".into(), 60 * 1024 * 1024 * 1024),
                        ("H.264 / AVC".into(), 23 * 1024 * 1024 * 1024),
                    ]
                    .into(),
                    bytes_by_title: [("Orbit of Ash".into(), 27 * 1024 * 1024 * 1024)].into(),
                    ..Default::default()
                }),
            ),
            (
                "Shows".into(),
                Some(akaru_app::LibraryInventory {
                    episodes: 497,
                    known_bytes: 196 * 1024 * 1024 * 1024,
                    sized_items: 470,
                    file_count: 481,
                    video_runtime_ms: 226 * 3_600_000,
                    bytes_by_resolution: [
                        ("1080p".into(), 135 * 1024 * 1024 * 1024),
                        ("720p".into(), 61 * 1024 * 1024 * 1024),
                    ]
                    .into(),
                    bytes_by_codec: [
                        ("H.264 / AVC".into(), 146 * 1024 * 1024 * 1024),
                        ("AV1".into(), 50 * 1024 * 1024 * 1024),
                    ]
                    .into(),
                    bytes_by_title: [
                        ("Northern Signal".into(), 71 * 1024 * 1024 * 1024),
                        ("The Vesper League".into(), 42 * 1024 * 1024 * 1024),
                    ]
                    .into(),
                    ..Default::default()
                }),
            ),
        ]),
    );
    shots.take("library-inventory.png");

    let plex = ui.global::<crate::PlexDiscoverData>();

    ui.set_page(PageKind::Discover);
    ui.set_tab(4);
    plex.set_tab_index(4);

    let artwork = reading_art(150);
    let card = Poster {
        id: 1,
        title: "Futures on film".into(),
        season: "Film · 2025".into(),
        format_line: "Film · 2025".into(),
        action: "Details".into(),
        cover: artwork.clone(),
        banner: artwork.clone(),
        has_banner: true,
        ..Default::default()
    };

    plex.set_featured(ModelRc::from(
        &[crate::Slide {
            id: 1,
            title: "Futures on film".into(),
            synopsis: "A science fiction retrospective.".into(),
            cover: artwork.clone(),
            banner: artwork.clone(),
            has_banner: true,
            ..Default::default()
        }][..],
    ));
    plex.set_rails(ModelRc::from(
        &[crate::PlexDiscoverRail {
            name: "Trending on Plex".into(),
            entries: ModelRc::from(vec![card; 8].as_slice()),
        }][..],
    ));
    shots.advance(Duration::from_secs(2));
    shots.take("plex-featured.png");
    review_manga(&shots);
}

#[test]
fn notification_history_coalesces_cooldowns_and_keeps_dismissed_notices() {
    use crate::{NoticeData, NoticeTone, notifications::RAIL_NOTICES};

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    ui.set_page(PageKind::Home);

    let profiles = ui.global::<ProfilesData>();
    // Finish loading the actual offline profile before simulating a switch.
    // Otherwise an asynchronous refresh can overwrite the fake profile.
    pump.settle(|| profiles.get_current().current);

    assert!(
        profiles.get_current().current,
        "offline profile did not load"
    );
    assert_ne!(profiles.get_current().key, 42);

    let ctx = session.router.context();
    let data = ui.global::<NoticeData>();
    let at = tokio::time::Instant::now();

    ctx.toast_success("Downloads refreshed");
    for duration in [63, 74] {
        ctx.notices.update_rate(Some(akaru_app::AniListRateLimit {
            started: at,
            until: at + Duration::from_secs(duration),
        }));
    }

    assert_eq!(data.get_history().row_count(), 2);
    assert_eq!(data.get_toasts().row_count(), 2);
    assert_eq!(data.get_unread(), 2);
    assert!(data.get_cooldown().contains("1m"));

    let warning = data.get_history().row_data(0).unwrap();

    assert!(warning.tone == NoticeTone::Warning && warning.id == data.get_active_id());

    if let Some(out) = std::env::var_os("AKARU_NOTICE_SHOTS") {
        let out = PathBuf::from(out);
        let size = PhysicalSize::new(options.width, options.height);

        pump.step();
        save(&out.join("notification-toasts.png"), &pump, size).unwrap();
    }

    data.invoke_dismiss(warning.id);

    assert_eq!(data.get_unread(), 1);
    assert_eq!(data.get_toasts().row_count(), 1);
    assert_eq!(data.get_history().row_count(), 2);

    ui.invoke_navigate(RAIL_NOTICES);

    assert!(data.get_open());
    assert_eq!(data.get_unread(), 0);

    if let Some(out) = std::env::var_os("AKARU_NOTICE_SHOTS") {
        let out = PathBuf::from(out);
        let size = PhysicalSize::new(options.width, options.height);

        pump.step();
        save(&out.join("notification-history.png"), &pump, size).unwrap();
    }

    assert!(ui.invoke_key(
        slint::platform::Key::Escape.into(),
        false,
        false,
        false,
        false,
        false
    ));
    assert!(!data.get_open());
    assert!(ui.invoke_key("n".into(), false, false, false, true, false));
    assert!(data.get_open());

    data.invoke_clear();

    assert_eq!(data.get_history().row_count(), 0);
    assert!(!data.get_cooldown().is_empty());

    ctx.notices.update_rate(Some(akaru_app::AniListRateLimit {
        started: at,
        until: at + Duration::from_secs(90),
    }));

    assert_eq!(data.get_history().row_count(), 0);

    ctx.notices.update_rate(None);

    assert!(data.get_cooldown().is_empty());

    ctx.toast("Playback saved");
    profiles.set_current(ProfileCard {
        key: 42,
        ..ProfileCard::default()
    });
    pump.settle(|| data.get_history().row_count() == 0 && !data.get_open());

    assert_eq!(profiles.get_current().key, 42);
    assert_eq!(data.get_history().row_count(), 0);
    assert!(!data.get_open());
}

#[test]
fn onboarding_guide_tabs_and_shortcuts_work_from_the_keyboard() {
    use slint::platform::Key;

    use crate::SetupDestination;

    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Onboarding);

    let data = ui.global::<OnboardingData>();

    data.set_step(4);

    let routes = Rc::new(RefCell::new(Vec::new()));
    let recorded = routes.clone();

    data.on_finish(move |destination| recorded.borrow_mut().push(destination));
    pump.step();

    let press = |key: Key| {
        let text: slint::SharedString = key.into();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };

    for topic in 0..4 {
        press(Key::Tab);
        press(Key::Return);

        assert_eq!(data.get_guide(), topic);
        assert!(routes.borrow().is_empty());
        if let Some(output) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            pump.run_for(Duration::from_millis(350));

            let path = PathBuf::from(output).join(format!("onboarding-guide-{topic}.png"));

            save(&path, &pump, size).unwrap();
        }
    }

    press(Key::Tab);
    press(Key::Return);
    press(Key::Tab);
    press(Key::Space);
    press(Key::Tab); // Back
    press(Key::Tab);
    press(Key::Return);

    assert_eq!(
        *routes.borrow(),
        [
            SetupDestination::Extensions,
            SetupDestination::Streaming,
            SetupDestination::Home,
        ]
    );
}

#[test]
fn discover_provider_menu_supports_arrow_keys_and_escape() {
    use slint::platform::Key;

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    ui.set_page(PageKind::Discover);
    ui.global::<crate::PlexDiscoverData>().set_tab_index(4);
    ui.global::<crate::SeerrData>().set_discover_tab(3);

    let controls = ui.global::<crate::DiscoverControls>();
    let selected = Rc::new(std::cell::Cell::new(-1));
    let target = selected.clone();

    ui.on_tab_selected(move |index| target.set(index));
    pump.step();

    let press = |key: Key| {
        let text: slint::SharedString = key.into();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };

    controls.set_provider_open(true);
    pump.step();
    press(Key::DownArrow);
    press(Key::Return);

    assert_eq!(selected.get(), 4);
    assert!(!controls.get_provider_open());

    controls.set_provider_open(true);
    pump.step();
    press(Key::UpArrow);
    press(Key::Return);

    assert_eq!(selected.get(), 3);
    assert!(!controls.get_provider_open());

    controls.set_provider_open(true);
    pump.step();
    press(Key::Escape);

    assert!(!controls.get_provider_open());
    assert_eq!(selected.get(), 3);
}

#[test]
fn refresh_rail_keeps_navigation_history_and_refreshes_the_selected_discover_feed() {
    use crate::{NoticeData, PlexDiscoverData, navigation::RAIL_REFRESH};

    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();
    let router = &session.router;

    router.start(Page::Home);
    router.open(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    pump.step();

    let count = ui.get_trending().row_count();

    assert!(count > 0);

    ui.invoke_navigate(RAIL_REFRESH);

    assert_eq!(router.current(), Page::Discover);
    assert_eq!(ui.get_trending().row_count(), count);
    assert!(ui.get_status().contains("offline"));
    assert_eq!(ui.global::<NoticeData>().get_history().row_count(), 0);

    let plex = ui.global::<PlexDiscoverData>();

    ui.set_tab(plex.get_tab_index());
    ui.invoke_navigate(RAIL_REFRESH);

    assert!(plex.get_status().contains("Connect to Plex"));
    assert_eq!(router.current(), Page::Discover);

    assert!(router.back());
    assert_eq!(router.current(), Page::Home);

    ui.invoke_navigate(RAIL_REFRESH);

    assert_eq!(router.current(), Page::Home);
    assert!(!router.back(), "refresh must not add another history entry");
}

#[test]
fn my_lists_uses_native_hover_and_a_separate_context_menu() {
    use slint::platform::PointerEventButton;

    use crate::pages::autodl::model;

    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<MyListsData>();

    data.set_groups(strings(&["All lists", "Reading"]));
    data.set_sections(model([ListSection {
        name: "Current".into(),
        entries: model((7..=8).map(|id| ListRow {
            index: id,
            name: if id == 7 {
                "Agents of the Four Seasons: Dance of Spring".into()
            } else {
                "Second show".into()
            },
            alt_title: "A story of the four seasons".into(),
            banner_url: "fixture://my-lists/banner".into(),
            caption: "Winter 2026".into(),
            cover: reading_art(145),
            show_progress: true,
            detail: "3/12".into(),
            score_value: 88,
            score: "8.8".into(),
            ..Default::default()
        })),
        ..Default::default()
    }]));
    ui.set_page(PageKind::MyLists);
    pump.step();

    let hover = ui.global::<HoverCard>();
    let pointer = |x, y| {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        pump.step();
    };

    let position = (225..670)
        .step_by(12)
        .find_map(|y| {
            pointer(165.0, y as f32);
            (hover.get_open() && hover.get_owner() == 1 && hover.get_poster().id == 7)
                .then(|| LogicalPosition::new(167.0, y as f32 + 3.0))
        })
        .expect("visible list poster must open the shared preview");

    assert_eq!(hover.get_poster().progress_text, "3/12");
    assert_eq!(hover.get_poster().score_text, "8.8");

    let near_panel_footer = hover.get_y() + hover.get_height() - 24.0;

    assert!(near_panel_footer < 900.0);

    pointer(position.x, near_panel_footer);
    pump.run_for(Duration::from_millis(300));

    assert!(
        hover.get_open(),
        "moving to the footer keeps the panel open"
    );

    pointer(1000.0, near_panel_footer);
    pump.run_for(Duration::from_millis(300));

    assert!(!hover.get_open(), "leaving the panel closes it");

    pointer(position.x, position.y);

    assert!(hover.get_open());

    if let Some(path) = std::env::var_os("AKARU_MY_LISTS_HOVER_QA") {
        hover.set_poster(Poster {
            banner: reading_art(85),
            ..hover.get_poster()
        });
        pump.step();
        save(&PathBuf::from(path), &pump, PhysicalSize::new(1440, 900)).unwrap();
    }

    let edited = Rc::new(std::cell::Cell::new(-1));

    data.on_edit_row({
        let edited = edited.clone();
        move |id| edited.set(id)
    });

    let edit_button = LogicalPosition::new(
        hover.get_x() + 28.0,
        hover.get_y() + hover.get_height() - 28.0,
    );

    pointer(edit_button.x, edit_button.y);
    for event in [
        WindowEvent::PointerPressed {
            position: edit_button,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: edit_button,
            button: PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert_eq!(
        edited.get(),
        7,
        "the edit action belongs in the lower-left footer"
    );
    assert!(!hover.get_open());

    pointer(1000.0, near_panel_footer);
    pump.run_for(Duration::from_millis(220));
    pointer(position.x, position.y);

    assert!(hover.get_open());

    for event in [
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert!(
        data.get_menu_open(),
        "right-click should show only quick actions"
    );
    assert_eq!(data.get_menu_index(), 7);
    assert!(!data.get_editing());
    assert!(!hover.get_open());

    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    pump.step();

    assert!(!data.get_menu_open());

    let opened = Rc::new(std::cell::Cell::new(-1));

    data.on_open_row({
        let opened = opened.clone();
        move |id| opened.set(id)
    });

    let position = (225..670)
        .step_by(12)
        .find_map(|y| {
            pointer(420.0, y as f32);
            (hover.get_open() && hover.get_owner() == 1 && hover.get_poster().id == 8)
                .then(|| LogicalPosition::new(423.0, y as f32 + 3.0))
        })
        .expect("second poster must remain interactive after closing the quick menu");

    pointer(position.x, position.y);
    for event in [
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert_eq!(opened.get(), 8);
    assert!(
        !hover.get_open(),
        "clicked preview should not immediately reopen"
    );
}

#[test]
fn discover_public_card_opens_native_title_with_cached_metadata_when_offline() {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(options.width, options.height);

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    session.router.start(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    pump.step();

    let card = ui.get_trending().row_data(0).expect("sample Discover card");

    ui.invoke_open_title(card.id);
    pump.run_for(Duration::from_millis(450));

    assert_eq!(
        session.router.current(),
        Page::Title(akaru_app::TitleKey::AniList(akaru_app::AniListId::new(
            card.id as u32
        ))),
    );
    assert_eq!(ui.global::<TitleData>().get_header().title, card.title);
}

#[test]
#[ignore = "renders the torrent selector and batch file picker into AKARU_REVIEW_SHOTS"]
fn review_torrent_selector() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));

    std::fs::create_dir_all(&output).unwrap();

    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let options = Options::parse(["--size".to_owned(), dimensions].into_iter()).unwrap();
    let (pump, ui, _platform) = review_window(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };

    shots.ui.set_page(PageKind::Title);

    let data = shots.ui.global::<crate::StreamingData>();

    data.set_episode_caption("Episode 7 / 12".into());
    data.set_episode_name("The Night of the Festival".into());
    data.set_episode_length("24m".into());
    data.set_episode_image(music_art(0, false));
    review_streaming_title(&shots);
}

#[test]
fn shared_hover_preview_action_spans_the_art_width() {
    let (pump, ui, _context) = review_window(900, 680);
    let hover = ui.global::<HoverCard>();

    hover.invoke_show(
        Poster {
            id: 8,
            title: "Test film".into(),
            format_line: "2006 · Movie".into(),
            action: "Play".into(),
            ..Default::default()
        },
        300.0,
        180.0,
        248.0,
        415.0,
    );
    pump.step();
    pump.run_for(Duration::from_millis(330));

    // Sample the button near both ends, well away from its icon and label.
    // The old left-aligned pill only lit the sample on the left.
    let pixels = pump.pixels.borrow();
    let filled = (300..430)
        .filter(|&y| {
            let at = |x: usize| pixels[y * 900 + x].r;
            let surface = at(296);
            at(310) >= surface.saturating_add(5) && at(536) >= surface.saturating_add(5)
        })
        .count();

    assert!(
        filled >= 24,
        "expected a full-width action, found {filled} matching rows"
    );

    drop(pixels);
    if let Some(path) = std::env::var_os("AKARU_HOVER_QA") {
        save(&PathBuf::from(path), &pump, PhysicalSize::new(900, 680)).unwrap();
    }
}

#[test]
#[ignore = "renders the release calendar into AKARU_REVIEW_SHOTS"]
fn review_release_calendar() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));

    std::fs::create_dir_all(&output).unwrap();

    let (pump, ui, _context) = review_window(1440, 900);

    review_schedule(&Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(1440, 900),
    });
}

#[test]
fn title_episode_actions_stay_inside_card_and_films_use_title_art() {
    use slint::platform::PointerEventButton;

    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);
    let layout = ui.global::<ShellLayout>();

    layout.set_reduced_motion(true);
    ui.set_page(PageKind::Title);

    let data = ui.global::<TitleData>();
    let title = TitleHeader {
        title: "Glass Orchard".into(),
        format_line: "2018 · Movie".into(),
        kind: "Movie".into(),
        cover: music_art(4, false),
        banner: still(176),
        playable: true,
        play_label: "Play".into(),
        ..TitleHeader::default()
    };

    data.set_header(title.clone());

    let episode = crate::EpisodeRow {
        key: 42,
        title: title.title.clone(),
        playable: true,
        length: "1h 55m".into(),
        sources: ModelRc::new(VecModel::from(vec!["Home server".into()])),
        ..crate::EpisodeRow::default()
    };

    data.set_episodes(ModelRc::new(VecModel::from(vec![episode.clone()])));
    pump.step();
    data.set_scroll(-200.0);
    pump.run_for(Duration::from_millis(330));

    let primary_played = Rc::new(std::cell::Cell::new(0));

    data.on_play({
        let primary_played = primary_played.clone();
        move || primary_played.set(primary_played.get() + 1)
    });

    let played = Rc::new(std::cell::Cell::new(-1));

    data.on_play_episode({
        let played = played.clone();
        move |key| played.set(key)
    });

    let download = Rc::new(std::cell::Cell::new(-1));

    data.on_download_episode({
        let download = download.clone();
        move |key| download.set(key)
    });

    let source = Rc::new(std::cell::Cell::new(-1));

    data.on_play_from({
        let source = source.clone();
        move |key| source.set(key)
    });

    let hover = |x, y| {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        pump.step();
    };
    let click = |position: LogicalPosition| {
        hover(position.x, position.y);
        for event in [
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();
    };

    let origin = layout.get_left() + 32.0;
    let tail = origin + (size.width as f32 - layout.get_left() - layout.get_right() - 80.0) / 2.0;
    let tip = ui.global::<crate::Tip>();
    let action_at = |x: f32, label: &str| {
        let hits: Vec<_> = (170..900)
            .step_by(4)
            .filter(|&y| {
                hover(x, y as f32);
                tip.get_open() && tip.get_text() == label
            })
            .collect();

        assert!(!hits.is_empty(), "expected {label} at x={x}");
        LogicalPosition::new(x, hits[hits.len() / 2] as f32)
    };

    let download_at = action_at(tail - 65.0, "Download movie");
    let source_at = action_at(tail - 28.0, "Play from…");

    assert!((download_at.y - source_at.y).abs() <= 4.0);

    click(download_at);

    assert_eq!(download.get(), 42);

    click(source_at);

    assert_eq!(source.get(), 42);
    assert_eq!(played.get(), -1, "controls should not also play the card");

    click(LogicalPosition::new(origin + 235.0, download_at.y));

    assert_eq!(
        played.get(),
        -1,
        "episode metadata should not start playback"
    );

    let art = LogicalPosition::new(origin + 85.0, download_at.y);

    click(art);

    assert_eq!(played.get(), 42);

    let art_pixel = || {
        hover(8.0, 60.0);
        pump.run_for(Duration::from_millis(250));
        pump.pixels.borrow()[art.y as usize * size.width as usize + art.x as usize]
    };
    let backdrop_pixel = art_pixel();

    assert!(
        backdrop_pixel.b > backdrop_pixel.g.saturating_add(45),
        "the movie image should carry the landscape fixture’s blue channel"
    );

    data.set_episodes(ModelRc::new(VecModel::from(vec![crate::EpisodeRow {
        watched: true,
        ..episode
    }])));

    let watched_pixel = art_pixel();
    // Composite the requested neutral 22% tint with a small software-renderer
    // rounding allowance. A minimum dimming threshold alone rewards over-darkening.
    let tinted =
        |channel: u8, alpha: f32| (f32::from(channel) * (1.0 - alpha) + 62.0 * alpha).round() as u8;

    assert!(
        watched_pixel.b.abs_diff(tinted(backdrop_pixel.b, 0.22)) <= 3
            && watched_pixel.g.abs_diff(tinted(backdrop_pixel.g, 0.22)) <= 3
            && watched_pixel.b.saturating_sub(watched_pixel.g) + 15
                < backdrop_pixel.b.saturating_sub(backdrop_pixel.g),
        "watched art should be dimmed and more neutral: {backdrop_pixel:?} vs {watched_pixel:?}"
    );

    hover(art.x, art.y);
    pump.run_for(Duration::from_millis(250));

    let hovered_pixel = pump.pixels.borrow()[art.y as usize * size.width as usize + art.x as usize];

    assert!(
        hovered_pixel.b > watched_pixel.b + 5
            && hovered_pixel.b.abs_diff(tinted(backdrop_pixel.b, 0.04)) <= 4,
        "watched art should lighten on hover: {watched_pixel:?} vs {hovered_pixel:?}"
    );

    played.set(-1);
    click(art);

    assert_eq!(played.get(), 42, "watched episodes must still play");

    let chosen = Rc::new(std::cell::Cell::new(None));

    data.on_choose_copy({
        let chosen = chosen.clone();
        move |index, pinned| chosen.set(Some((index, pinned)))
    });

    let ui_weak = ui.as_weak();

    data.on_close_sources(move || {
        ui_weak
            .unwrap()
            .global::<TitleData>()
            .set_source_drawer(false);
    });
    data.set_source_episode("Episode 22".into());
    data.set_source_rows(ModelRc::new(VecModel::from(vec![EpisodeSourceRow {
        name: "Home server".into(),
        quality: "1080p".into(),
        place: "Local network".into(),
        local: false,
    }])));
    data.set_source_drawer(true);
    pump.run_for(Duration::from_millis(330));

    let center = (size.width as f32 + layout.get_left() - layout.get_right()) / 2.0;

    click(LogicalPosition::new(
        center - 100.0,
        size.height as f32 / 2.0 + 34.0,
    ));

    assert_eq!(
        chosen.get(),
        Some((0, false)),
        "playback picker must be centered"
    );

    click(LogicalPosition::new(
        center + 186.0,
        size.height as f32 / 2.0 + 34.0,
    ));

    assert_eq!(
        chosen.get(),
        Some((0, true)),
        "source pin remains available"
    );

    click(LogicalPosition::new(center, 120.0));

    assert!(
        !data.get_source_drawer(),
        "clicking outside closes the picker"
    );

    data.set_scroll(0.0);
    pump.run_for(Duration::from_millis(330));

    // Let the scroll-driven fade settle before comparing hover frames.
    let sample = || {
        let pixels = pump.pixels.borrow();
        (390..980)
            .step_by(7)
            .map(|x| pixels[190 * size.width as usize + x].b)
            .collect::<Vec<_>>()
    };

    hover(8.0, 60.0);
    pump.run_for(Duration::from_millis(850));

    let before = sample();
    let poster = LogicalPosition::new(origin + 100.0, 200.0);

    hover(poster.x, poster.y);
    pump.run_for(Duration::from_millis(850));

    let difference = sample()
        .into_iter()
        .zip(before)
        .map(|(hovered, rested)| hovered.abs_diff(rested))
        .max()
        .unwrap();

    assert!(
        difference <= 1,
        "hover changed backdrop intensity by {difference}"
    );

    click(poster);

    assert_eq!(
        primary_played.get(),
        1,
        "the movie poster should play or resume"
    );

    played.set(-1);
    click(LogicalPosition::new(origin + 110.0, 610.0));

    assert_eq!(
        played.get(),
        42,
        "the featured movie thumbnail should play the exact item"
    );

    let mut provider_movie = title.clone();

    provider_movie.playable = false;
    data.set_header(provider_movie);
    ui.global::<crate::StreamingData>().set_available(true);
    pump.step();
    click(poster);

    assert_eq!(
        primary_played.get(),
        2,
        "an extension-only movie cover must open its playback options"
    );

    ui.global::<crate::StreamingData>().set_available(false);
    pump.step();
    click(poster);

    assert_eq!(
        primary_played.get(),
        2,
        "a movie with no playback route must not dispatch"
    );

    let mut show = title;

    show.kind = "Show".into();
    data.set_header(show);
    data.set_scroll(-200.0);
    pump.run_for(Duration::from_millis(330));

    let placeholder = pump.pixels.borrow()
        [(art.y as usize).saturating_sub(223) * size.width as usize + art.x as usize];

    assert!(
        placeholder.b < placeholder.g.saturating_add(30),
        "a regular episode with no still must not borrow a show banner"
    );
}

#[test]
fn series_episode_cards_keep_long_summaries_out_of_other_rows() {
    use slint::platform::PointerEventButton;

    let size = PhysicalSize::new(2048, 1152);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);

    let data = ui.global::<TitleData>();

    data.set_header(TitleHeader {
        title: "Backstage".into(),
        alt_title: "Live at the venue".into(),
        cover: music_art(4, false),
        banner: still(176),
        kind: "Show".into(),
        format_line: "Oct 2004 · Fall".into(),
        status: "Watching".into(),
        progress_text: "7".into(),
        total_text: "26".into(),
        playable: true,
        in_library: true,
        ..Default::default()
    });

    let text = "A musician finds a band and begins practicing after school. ";
    let rows = |long: bool| {
        (1..=12)
            .map(|id| crate::EpisodeRow {
                key: id,
                number: id,
                label: format!("Episode {id}").into(),
                title: format!("After school, part {id}").into(),
                summary: if long && id <= 4 {
                    text.repeat(30).into()
                } else {
                    text.into()
                },
                length: "24m".into(),
                playable: true,
                thumbnail: still((20 * id) as u8),
                sources: ModelRc::new(VecModel::from(vec!["Home server".into()])),
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };

    data.set_episodes(ModelRc::new(VecModel::from(rows(true))));
    data.set_up_next(ModelRc::new(VecModel::from(
        (8..12)
            .map(|id| crate::Episode {
                id,
                key: id,
                series: "Backstage".into(),
                title: format!("After school, part {id}").into(),
                episode: id,
                total: "26".into(),
                length: "24m".into(),
                thumbnail: still((20 * id) as u8),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    pump.run_for(Duration::from_millis(420));
    if let Some(output) = std::env::var_os("AKARU_REVIEW_SHOTS") {
        save(
            &PathBuf::from(output).join("detail-series-wide.png"),
            &pump,
            size,
        )
        .unwrap();
    }
    data.set_scroll(-90.0);
    pump.run_for(Duration::from_millis(650));

    let layout = ui.global::<ShellLayout>();
    let surface = size.width as f32 - layout.get_left() - layout.get_right();
    let content = ui.get_browsing_content_width();

    let inset = (surface - content) / 2.0;
    let x = layout.get_left() + inset + (content - 48.0) / 4.0 - 29.0;
    let tip = ui.global::<crate::Tip>();
    let hover = |x, y| {
        let position = LogicalPosition::new(x, y);

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        pump.step();
        position
    };

    let hits: Vec<_> = (650..1152)
        .step_by(5)
        .filter(|&y| {
            hover(x, y as f32);
            tip.get_open() && tip.get_text() == "Episode information"
        })
        .collect();
    let first = *hits
        .first()
        .expect("episode information control is reachable");

    let second = *hits
        .iter()
        .find(|&&y| y > first + 70)
        .expect("second row is reachable");
    // The three 16px glyphs sit in transparent 32px hit areas with a 2px gap.
    // Check the empty padding, then click it (not the glyph) for each action.
    hover(5.0, 60.0);
    pump.run_for(Duration::from_millis(250));

    let idle = pump.pixels.borrow().clone();

    if let Some(output) = std::env::var_os("AKARU_REVIEW_SHOTS") {
        save(
            &PathBuf::from(output).join("episode-actions.png"),
            &pump,
            size,
        )
        .unwrap();
    }

    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();

    data.on_play_from(move |key| log.borrow_mut().push(("source", key)));

    let log = actions.clone();

    data.on_download_episode(move |key| log.borrow_mut().push(("download", key)));
    for (offset, label) in [
        (34, "Play from…"),
        (68, "Download episode"),
        (0, "Episode information"),
    ] {
        let y = first + 14 + offset;
        let center = y * size.width as usize + x as usize;

        assert_eq!(
            idle[center - 11],
            idle[center - 20],
            "{label} must have no idle fill"
        );

        let position = hover(x - 11.0, y as f32);

        assert!(tip.get_open() && tip.get_text() == label, "{label}");

        let button = PointerEventButton::Left;

        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();
    }

    assert_eq!(&*actions.borrow(), &[("source", 1), ("download", 1)]);
    assert!(data.get_episode_info_open());
    assert_eq!(data.get_episode_info().key, 1);
    assert_eq!(data.get_episode_info().summary.as_str(), text.repeat(30));

    data.set_episode_info_open(false);
    hover(5.0, 60.0);
    pump.run_for(Duration::from_millis(500));

    let pixels = || {
        let pixels = pump.pixels.borrow();
        ((second + 8)..usize::min(second + 92, size.height as usize))
            .flat_map(|y| {
                pixels[y * size.width as usize + 100..y * size.width as usize + 2000]
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>()
    };
    let before = pixels();

    data.set_episodes(ModelRc::new(VecModel::from(rows(false))));
    pump.run_for(Duration::from_millis(500));

    assert!(
        pixels() == before,
        "the first row must not draw into or move later rows"
    );
}

#[test]
fn calendar_popup_clicks_open_the_selected_show() {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(1440, 900);

    ui.set_page(PageKind::Schedule);

    let calendar = ui.global::<crate::ScheduleData>();

    calendar.set_day_modal_title("Friday, Dec 4".into());
    calendar.set_day_modal_entries(ModelRc::new(VecModel::from(vec![
        crate::CalendarCellEntry {
            id: 21,
            title: "First series".into(),
            episode_label: "Ep. 5".into(),
            time_label: "17:00".into(),
            resolvable: true,
            ..Default::default()
        },
        crate::CalendarCellEntry {
            id: 51,
            title: "Second series".into(),
            episode_label: "Ep. 6".into(),
            time_label: "18:00".into(),
            resolvable: true,
            ..Default::default()
        },
    ])));

    let opened = Rc::new(RefCell::new(Vec::new()));

    calendar.on_open_entry({
        let opened = opened.clone();
        move |key| opened.borrow_mut().push(key)
    });
    calendar.set_day_modal_open(true);
    pump.run_for(Duration::from_millis(330));
    // Both actions use the entire row, including its blank space past the title.
    for y in [485.0, 573.0] {
        let position = LogicalPosition::new(900.0, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            ui.window().dispatch_event(event);
            pump.step();
        }
    }

    assert_eq!(*opened.borrow(), [21, 51]);
}

#[test]
#[ignore = "renders movie, poster-only and missing-still cards into AKARU_REVIEW_SHOTS"]
fn review_title_episode_art() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));

    std::fs::create_dir_all(&output).unwrap();

    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let data = shots.ui.global::<TitleData>();

    shots.ui.set_page(PageKind::Title);

    let mut title = TitleHeader {
        title: "Glass Orchard".into(),
        alt_title: "Glass Orchard: The Full Story".into(),
        format_line: "Nov 2018 · Fall · Movie".into(),
        progress_text: "0".into(),
        total_text: "1".into(),
        status: "Watching".into(),
        studio: "Studio Example".into(),
        score: 81,
        score_text: "8.1".into(),
        rankings: ModelRc::new(VecModel::from(vec!["#86 highest-rated movie".into(), "#5 in 2018".into()])),
        genres: ModelRc::new(VecModel::from(vec!["Fantasy".into(), "Adventure".into()])),
        synopsis: "A train arrives only once every twenty years. When it stops outside her town, Aya finds a world worth crossing.".into(),
        trailer_url: "https://www.youtube.com/watch?v=fixture".into(),
        kind: "Movie".into(),
        cover: music_art(4, false),
        banner: still(176),
        playable: true,
        play_label: "Play".into(),
        ..TitleHeader::default()
    };

    data.set_episodes(ModelRc::new(VecModel::from(vec![crate::EpisodeRow {
        key: 42,
        title: title.title.clone(),
        playable: true,
        length: "1h 55m".into(),
        sources: ModelRc::new(VecModel::from(vec![
            "Home server".into(),
            "Secondary server".into(),
        ])),
        ..crate::EpisodeRow::default()
    }])));
    data.set_header(title.clone());
    data.set_characters(ModelRc::new(VecModel::from(
        (0..5)
            .map(|index| crate::TitlePersonRow {
                name: ["Aya", "Jun", "Taro", "Yuki", "Mio"][index].into(),
                detail: if index == 0 {
                    "17 years old · Main"
                } else {
                    "Supporting"
                }
                .into(),
                portrait: music_art(index, false),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    shots.take("detail-movie-full.png");
    shots.pump.step();
    data.set_scroll(-200.0);
    shots.take("detail-movie-landscape.png");
    title.banner = Image::default();
    data.set_header(title.clone());
    shots.take("detail-movie-contained-poster.png");
    title.kind = "Show".into();
    title.banner = still(176);
    data.set_header(title);
    shots.take("detail-show-missing-still.png");

    let mut series = data.get_header();

    series.seasons = strings(&["Season 1"]);
    data.set_header(series.clone());
    data.set_up_next(ModelRc::new(VecModel::from(vec![Episode {
        title: "After the rain".into(),
        series: series.title.clone(),
        episode: 2,
        thumbnail: still(132),
        ..Default::default()
    }])));
    shots.take("detail-single-season.png");
    series.seasons = strings(&["Season 1", "Season 2", "Specials"]);
    data.set_header(series);
    data.set_season(0);
    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    shots.pump.run_for(Duration::from_millis(450));

    // Center of Season 2 in this fixed 1440 × 900 fixture.
    let position = LogicalPosition::new(265.0, 356.0);
    let selected = Rc::new(std::cell::Cell::new(-1));

    data.on_select_season({
        let selected = selected.clone();
        move |index| selected.set(index)
    });

    let button = slint::platform::PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        shots.ui.window().dispatch_event(event);
    }
    shots.pump.step();

    assert_eq!(selected.get(), 1, "Season 2 must dispatch the selection");
    assert_eq!(data.get_season(), 1, "Season 2 must become active");

    shots.take("detail-multiple-seasons.png");

    // A long season selector must reveal keyboard focus without selecting it.
    // The last segment should then be clickable inside the viewport.
    let mut series = data.get_header();

    series.seasons = ModelRc::new(VecModel::from(
        (1..=28)
            .map(|season| slint::SharedString::from(format!("Season {season}")))
            .collect::<Vec<_>>(),
    ));
    data.set_header(series);
    shots.pump.run_for(Duration::from_millis(220));

    let ids = shots.ui.global::<Ids>();
    let focus = shots.ui.global::<FocusState>();

    focus.set_section(ids.get_title());
    focus.set_row(ids.get_title_seasons_row());
    focus.set_item(27);
    focus.set_index(27);
    focus.set_visible(true);
    shots.take("detail-long-season-focus.png");
    // Check both horizontal edges, away from the label. A faint fill alone
    // must not pass as keyboard focus on this dark fixture.
    let pixels = shots.pump.pixels.borrow();

    for band in [334..342, 370..379] {
        let bright = band
            .flat_map(|y| (1325..1365).map(move |x| y * 1440usize + x))
            .filter(|&i| {
                let p = pixels[i];
                p.r.max(p.g).max(p.b) >= 150
            })
            .count();

        assert!(bright >= 28, "missing season keyboard outline: {bright}");
    }
    drop(pixels);

    assert_eq!(data.get_season(), 1);

    let position = LogicalPosition::new(1345.0, 356.0);

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        shots.ui.window().dispatch_event(event);
    }
    shots.pump.step();

    assert_eq!(
        selected.get(),
        27,
        "last season must be visible after focus"
    );
    assert_eq!(data.get_season(), 27);
}

#[test]
fn manga_uses_a_dark_readable_scrim_and_fades_without_a_bottom_seam() {
    let (pump, ui, _context) = review_window(1280, 900);
    let data = ui.global::<crate::MangaData>();

    ui.set_page(PageKind::Manga);
    data.set_shelves(crate::pages::autodl::model((1..=4).map(|id| {
        crate::MangaShelf {
            title: format!("Shelf {id}").into(),
            entries: crate::pages::autodl::model([Poster {
                id,
                title: format!("Manga {id}").into(),
                ..Default::default()
            }]),
        }
    })));

    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 480);

    banner.make_mut_slice().fill(Rgba8Pixel {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    });
    data.set_spotlight(crate::MangaSpotlight {
        index: 1,
        name: "A bright manga banner".into(),
        description: "Manga spotlight text must not spill onto the shelves. "
            .repeat(24)
            .into(),
        banner: Image::from_rgba8(banner),
        ..Default::default()
    });
    pump.step();
    pump.run_for(Duration::from_millis(330));
    if let Some(path) = std::env::var_os("AKARU_MANGA_BACKDROP_QA") {
        save(&PathBuf::from(path), &pump, PhysicalSize::new(1280, 900)).unwrap();
    }

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * 1280 + x].r;

    assert!(
        px(1240, 120) > 145,
        "the image should remain visible to the right"
    );
    assert!(px(290, 130) < 120, "text area should get a dark scrim");

    for y in 625..634 {
        assert!(px(1170, y) < 12, "bright seam at y={y}");
    }

    let selected = Rc::new(std::cell::Cell::new(-1));

    data.on_select({
        let selected = selected.clone();
        move |key| selected.set(key)
    });

    let position = LogicalPosition::new(155.0, 270.0);

    for event in [
        WindowEvent::PointerPressed {
            position,
            button: slint::platform::PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
        pump.step();
    }

    assert_eq!(
        selected.get(),
        1,
        "the cover replaces the old Details button"
    );

    data.set_scroll(-130.0);
    pump.run_for(Duration::from_millis(260));

    assert!(data.get_scroll() < -100.0);

    if let Some(path) = std::env::var_os("AKARU_MANGA_BACKDROP_QA") {
        save(
            &PathBuf::from(path).with_extension("scrolled.png"),
            &pump,
            PhysicalSize::new(1280, 900),
        )
        .unwrap();
    }
    // A scroll can carry controls across the former edge. Check for an
    // isolated bright line in the gutter, not a particular fill color.
    for y in 625..634 {
        let nearby = px(1270, y - 2).max(px(1270, y + 2));

        assert!(
            px(1270, y) <= nearby.saturating_add(12),
            "scrolling exposed a bright seam at y={y}"
        );
    }
}

#[test]
fn discover_manga_and_inline_schedule_render_the_warmed_artwork() {
    let (pump, ui, _context) = review_window(1440, 900);
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    session.router.start(Page::Discover);

    let mut catalog = crate::catalog::synthetic();

    catalog.shelves.push(crate::catalog::Shelf {
        kind: crate::catalog::ShelfKind::MissedSequels,
        titles: vec![crate::catalog::Title {
            id: 7000,
            title: "An unwatched sequel".into(),
            ..Default::default()
        }],
    });

    let mut identities = Vec::new();

    for (index, shelf) in catalog.shelves.iter_mut().enumerate() {
        shelf.titles[0].id = 6000 + index as i32;
        identities.push((shelf.kind.label(), shelf.titles[0].id));
    }

    let manga = catalog
        .shelves
        .iter_mut()
        .find(|shelf| shelf.kind == crate::catalog::ShelfKind::Manga)
        .unwrap();
    let manga_id = manga.titles[0].id;
    let anime_id = catalog.scheduled[0].title.id;

    manga.titles[0].banner = Some("fixture://discover-manga-banner".into());
    session.shell.install_catalog(catalog);
    ui.invoke_tab_selected(2);
    pump.step();

    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("anilist-artwork.png");

    image::RgbaImage::from_pixel(120, 74, image::Rgba([90, 40, 190, 255]))
        .save(&file)
        .unwrap();

    let url = url::Url::from_file_path(file).unwrap().to_string();
    let saved = std::cell::RefCell::new(Vec::new());
    let jobs = identities
        .iter()
        .map(|(_, id)| (*id, crate::artwork::Kind::Cover))
        .chain([
            (manga_id, crate::artwork::Kind::Banner),
            (anime_id, crate::artwork::Kind::Cover),
        ])
        .map(|(id, kind)| crate::artwork::Job {
            id,
            kind,
            url: url.clone(),
        })
        .collect();

    session
        .runtime
        .block_on(crate::loader::shelf_art(jobs, |_, artwork| {
            saved
                .borrow_mut()
                .push(artwork.expect("fixture artwork must decode"));
        }));
    for artwork in saved.into_inner() {
        session.shell.install_artwork(artwork);
    }
    pump.step();

    let discover = ui.global::<crate::DiscoverControls>();
    let hero = discover.get_manga_slides().row_data(0).expect("Manga hero");

    assert_eq!(hero.id, manga_id);
    assert!(hero.cover.size().width > 0 && hero.banner.size().width > 0);

    let rail = discover
        .get_manga_shelves()
        .row_data(0)
        .expect("Manga rail");
    let card = rail.cards.row_data(0).expect("Manga poster");

    assert_eq!(card.id, manga_id);
    assert!(card.cover.size().width > 0);

    for rail in discover
        .get_anime_shelves()
        .iter()
        .chain(discover.get_manga_shelves().iter())
    {
        let expected = identities
            .iter()
            .find(|(heading, _)| *heading == rail.heading.as_str())
            .expect("fixture shelf identity");
        let poster = rail.cards.row_data(0).expect("supplemental poster");

        assert_eq!(poster.id, expected.1);
        assert!(
            poster.cover.size().width > 0,
            "{} artwork was not published",
            rail.heading
        );
    }

    ui.invoke_tab_selected(1);
    pump.step();

    assert_eq!(session.router.current(), Page::Discover);
    assert_eq!(ui.get_tab(), 1);

    let first = discover
        .get_schedule_days()
        .row_data(0)
        .expect("scheduled day");
    let entry = first.entries.row_data(0).expect("scheduled airing");

    assert_eq!(entry.id, anime_id);
    assert!(entry.thumbnail.size().width > 0);
    assert!(entry.time.contains("Episode"));

    let opened = Rc::new(std::cell::Cell::new(-1));

    ui.on_open_title({
        let opened = opened.clone();
        move |id| opened.set(id)
    });

    let position = LogicalPosition::new(175.0, 290.0);

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed {
            position,
            button: slint::platform::PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert_eq!(opened.get(), anime_id, "schedule card opens its anime ID");
    if std::env::var_os("AKARU_REVIEW_SHOTS").is_some() {
        let shots = Shots {
            pump,
            ui,
            output: PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap()),
            size: PhysicalSize::new(1440, 900),
        };

        shots.take("discover-inline-schedule.png");
    }
}

#[test]
#[ignore = "queries actual public AniList and captures the native provider search with cover art"]
fn review_live_provider_search() {
    use akaru_app::{SearchFilters, SearchScope};

    let options = Options::parse(["--size".to_owned(), "1440x900".into()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let app = runtime.block_on(async {
        let app = std::sync::Arc::new(
            akaru_app::App::start(
                akaru_app::StartConfig {
                    database_path: directory.path().join("search.redb"),
                    synthetic_catalog: false,
                },
                std::sync::Arc::new(akaru_app::MemorySecretStore::default()),
            )
            .await
            .unwrap(),
        );

        crate::prepare_profile(&app).await.unwrap();
        app
    });
    let artwork =
        crate::artwork_store::ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let cards = crate::cards::Cards::new(
        artwork.clone(),
        crate::frames::Frames::open(directory.path().join("frames")),
    );

    let ctx = Context::new(
        &ui,
        app.clone(),
        runtime.handle().clone(),
        cards,
        StoryboardStore::new(directory.path().join("storyboards"), 0),
        None,
        false,
    );
    let opened = Rc::new(RefCell::new(None));

    ctx.set_navigator({
        let opened = opened.clone();
        move |command| {
            opened.replace(Some(command));
        }
    });

    let controller = crate::pages::search::SearchController::open(
        &ctx,
        &ui,
        &SearchFilters::default(),
        &SearchScope::Anime,
    );

    artwork.set_sink({
        let controller = Rc::downgrade(&controller);
        move |url, image| {
            if let Some(controller) = controller.upgrade() {
                controller.artwork(url, image);
            }
        }
    });
    ui.set_page(PageKind::Search);
    ui.set_rail_current(crate::navigation::RAIL_SEARCH);

    let data = ui.global::<SearchData>();
    let wait = |label: &str, check: &dyn Fn() -> bool| {
        let timeout = Instant::now() + Duration::from_secs(14);

        while Instant::now() < timeout {
            pump.run_for(Duration::from_millis(55));
            if check() {
                return;
            }
        }
        panic!("{label}: {} | {}", data.get_status(), data.get_notice());
    };

    wait("ranked anime and art", &|| {
        data.get_cards().row_count() >= 30
            && data
                .get_cards()
                .iter()
                .take(8)
                .filter(|card| card.poster.cover.size().width > 0)
                .count()
                >= 6
    });

    assert_eq!(data.get_heading(), "Highest rated anime");
    assert!(data.get_facets().row_count() >= 8);
    assert!(data.get_has_more());

    save(
        &output.join("provider-search-anilist.png"),
        &pump,
        PhysicalSize::new(1440, 900),
    )
    .unwrap();

    let pos = LogicalPosition::new(412.0, 242.0);

    for event in [
        WindowEvent::PointerMoved { position: pos },
        WindowEvent::PointerPressed {
            position: pos,
            button: slint::platform::PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: pos,
            button: slint::platform::PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    wait("poster opens native title", &|| {
        matches!(
            *opened.borrow(),
            Some(crate::pages::Command::Open(Page::Title(_)))
        )
    });

    data.invoke_more();
    wait("next ranked anime page", &|| {
        data.get_cards().row_count() > 48
    });

    data.set_source(1);
    data.invoke_source_changed();
    wait("ranked manga", &|| {
        data.get_heading() == "Highest rated manga" && data.get_cards().row_count() >= 30
    });
    data.set_query("Death Note".into());
    data.invoke_edited();
    wait("manga title search", &|| {
        data.get_cards()
            .iter()
            .any(|card| card.poster.title.eq_ignore_ascii_case("Death Note"))
    });

    let matching = data
        .get_cards()
        .iter()
        .find(|card| card.poster.title.eq_ignore_ascii_case("Death Note"))
        .unwrap();

    opened.borrow_mut().take();
    data.invoke_open_row(matching.row);
    wait("manga opens reading page", &|| {
        matches!(
            *opened.borrow(),
            Some(crate::pages::Command::Open(Page::MangaTitle(_)))
        )
    });
    controller.leave();
    runtime.block_on(app.shutdown());
}

#[test]
fn library_continue_watching_matches_home_card_sizing_and_click() {
    use slint::platform::PointerEventButton;

    const CHILD: &str = "AKARU_CONTINUE_RAIL_PARITY_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::review_shots::library_continue_watching_matches_home_card_sizing_and_click",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(
        ["--offline", "--size", "1280x720"]
            .into_iter()
            .map(str::to_owned),
    )
    .unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let ids = ui.global::<Ids>();
    let home = ui.global::<HomeData>();
    let library = ui.global::<LibraryData>();
    let rail = HomeRail {
        title: "Continue Watching".into(),
        kind: 1,
        row: ids.get_home_continue_row(),
        episodes: ModelRc::new(VecModel::from(
            (1..=4)
                .map(|id| Episode {
                    id,
                    series: format!("Series {id}").into(),
                    title: "Part one".into(),
                    progress: 0.5,
                    thumbnail: still(45),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )),
        ..Default::default()
    };

    home.set_rails(ModelRc::new(VecModel::from(vec![rail.clone()])));
    library.set_continue_watching(HomeRail {
        row: ids.get_library_continue_row(),
        ..rail
    });

    let clicked = Rc::new(std::cell::Cell::new(0));
    let handler = clicked.clone();

    home.on_open_episode(move |id| handler.set(id));

    let handler = clicked.clone();

    library.on_open_episode(move |id| handler.set(id));

    // Find the actual shelf vertically, then prove the same x coordinates
    // target the same episodes despite each page's different toolbar.
    let click = |x, y| {
        clicked.set(0);

        let position = LogicalPosition::new(x, y);

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            ui.window().dispatch_event(event);
            pump.step();
        }
        clicked.get()
    };
    for page in [PageKind::Home, PageKind::Library] {
        ui.set_page(page);
        pump.run_for(Duration::from_millis(150));

        let y = (145..610)
            .step_by(8)
            .find(|&y| click(200., y as f32) == 1)
            .unwrap_or_else(|| panic!("{page:?}: first episode must be clickable"));
        for (x, expected) in [(200., 1), (480., 2), (760., 3)] {
            assert_eq!(click(x, (y + 12) as f32), expected, "{page:?} click at {x}");
        }
    }
}

#[test]
fn shared_hover_preview_does_not_flash_the_cover_or_accept_old_banner_art() {
    let (pump, ui, _context) = review_window(900, 640);
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();
    let art = |r, g, b| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(80, 40);

        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(pixels)
    };

    ui.set_page(PageKind::Discover);
    pump.step();

    let hover = ui.global::<HoverCard>();

    hover.set_owner(4);
    hover.set_x(160.0);
    hover.set_y(166.0);
    hover.set_width(220.0);
    hover.set_height(285.0);
    hover.set_poster(Poster {
        id: 21,
        title: "Previous poster".into(),
        has_banner: true,
        banner: art(245, 0, 0),
        banner_url: "test://previous-banner".into(),
        ..Default::default()
    });
    hover.set_open(true);
    pump.step();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(225.0, 187.0),
    });
    pump.run_for(Duration::from_millis(220));

    let samples = |matches: &dyn Fn(slint::Rgb8Pixel) -> bool| {
        let pixels = pump.pixels.borrow();
        (170..230)
            .map(|y| {
                pixels[y * 900 + 180..y * 900 + 350]
                    .iter()
                    .copied()
                    .filter(|pixel| matches(*pixel))
                    .count()
            })
            .sum::<usize>()
    };
    let red = |pixel: slint::Rgb8Pixel| pixel.r > 130 && pixel.g < 80;
    let green = |pixel: slint::Rgb8Pixel| pixel.g > 130 && pixel.r < 80;
    let blue = |pixel: slint::Rgb8Pixel| pixel.b > 130 && pixel.r < 80;

    assert!(
        hover.get_open() && samples(&red) > 400,
        "cached red banner should render"
    );

    hover.set_poster(Poster {
        id: 22,
        title: "Current poster".into(),
        cover: art(0, 245, 0),
        cover_url: "test://current-cover".into(),
        has_banner: true,
        banner_url: "test://current-banner".into(),
        ..Default::default()
    });
    pump.step();

    assert!(
        samples(&red) < 20 && samples(&green) < 20,
        "pending backdrop should not flash red or green"
    );

    session
        .artwork
        .seed("test://previous-banner", &art(245, 0, 0));
    pump.step();

    assert_eq!(hover.get_poster().banner.size().width, 0);

    session
        .artwork
        .seed("test://current-banner", &art(0, 0, 245));
    pump.step();

    assert_eq!(hover.get_poster().banner.size().width, 80);
    assert!(
        samples(&blue) > 400,
        "the current banner should render as soon as it arrives"
    );
}

#[test]
fn provider_discover_rails_use_shared_hover_and_dispatch_the_right_title() {
    let (pump, ui, _context) = review_window(1440, 900);
    let (plex, seerr) = (
        ui.global::<crate::PlexDiscoverData>(),
        ui.global::<SeerrData>(),
    );

    plex.set_tab_index(4);
    seerr.set_discover_tab(3);

    let card = |id, title: &str, action: &str| Poster {
        id,
        title: title.into(),
        season: "2025 · Movie".into(),
        format_line: "2025 · Movie".into(),
        action: action.into(),
        cover: reading_art(170),
        banner: still(190),
        has_banner: true,
        ..Default::default()
    };

    plex.set_rails(ModelRc::new(VecModel::from(vec![
        crate::PlexDiscoverRail {
            name: "Popular on Plex".into(),
            entries: ModelRc::new(VecModel::from(vec![card(71, "Plex fixture", "Details")])),
        },
    ])));
    seerr.set_rails(ModelRc::new(VecModel::from(vec![SeerrRail {
        title: "Trending movies".into(),
        cards: ModelRc::new(VecModel::from(vec![card(1030, "Seerr fixture", "Request")])),
    }])));

    let opened = Rc::new(RefCell::new(Vec::new()));

    plex.on_select({
        let opened = opened.clone();
        move |id| opened.borrow_mut().push((4, id))
    });
    seerr.on_open_preview({
        let opened = opened.clone();
        move |id| opened.borrow_mut().push((5, id))
    });

    ui.set_page(PageKind::Discover);

    let hover = ui.global::<HoverCard>();
    for (tab, owner, id, action) in [(4, 4, 71, "Details"), (3, 5, 1030, "Request")] {
        ui.set_tab(tab);
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(47.0, 500.0),
        });
        pump.run_for(Duration::from_millis(220));

        let position = LogicalPosition::new(180.0, 286.0);

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        pump.run_for(Duration::from_millis(220));

        assert!(
            hover.get_open(),
            "provider tab {tab} should use the shared preview"
        );
        assert_eq!(hover.get_owner(), owner);
        assert_eq!(hover.get_poster().id, id);
        assert_eq!(hover.get_poster().action.as_str(), action);

        if let Some(output) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            save(
                &PathBuf::from(output).join(format!("discover-provider-{owner}.png")),
                &pump,
                PhysicalSize::new(1440, 900),
            )
            .unwrap();
        }

        let button = slint::platform::PointerEventButton::Left;

        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();

        assert_eq!(opened.borrow().last(), Some(&(owner, id)));
        assert!(
            !hover.get_open(),
            "activating the preview should dismiss it"
        );
    }
}

#[test]
fn the_shared_backdrop_crop_keeps_the_upper_artwork_visible() {
    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Home);

    let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(640, 420);

    let (rows, remainder) = art.make_mut_slice().as_chunks_mut::<640>();

    assert!(remainder.is_empty());

    for (y, line) in rows.iter_mut().enumerate() {
        let color = if y < 94 {
            Rgba8Pixel {
                r: 235,
                g: 88,
                b: 25,
                a: 255,
            }
        } else {
            Rgba8Pixel {
                r: 25,
                g: 88,
                b: 235,
                a: 255,
            }
        };

        line.fill(color);
    }
    ui.global::<HomeData>().set_banner(Image::from_rgba8(art));
    pump.run_for(Duration::from_millis(650));

    let pixels = pump.pixels.borrow();
    let top = pixels[120 * size.width as usize + 1250];
    let below = pixels[290 * size.width as usize + 1250];

    assert!(
        top.r > top.b.saturating_add(100),
        "the top of the composition should remain in frame"
    );
    assert!(
        below.b > below.r.saturating_add(75),
        "the rest of the artwork still fills the backdrop"
    );
}

#[test]
fn libraries_spotlight_pairs_grid_posters_with_wide_tiles() {
    let (pump, ui, _context) = review_window(1024, 640);
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();
    let mut query = Shelf::find("all").unwrap().query();

    query.page_size = Some(1000); // Sampled titles can come from anywhere in the synthetic catalog.

    let collection = session.app.library(query);
    let snapshot = collection.view().snapshot();
    let image =
        |width, height| Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::new(width, height));

    session.router.open(Page::Libraries);
    pump.step();

    let libraries = ui.global::<crate::LibrariesData>();
    let spotlight = ui.global::<crate::BackdropSpotlightData>();

    assert_eq!(ui.get_page(), PageKind::Libraries);

    let tiles = libraries.get_tiles();
    let banner = image(160, 90);

    for tile in tiles.iter() {
        session.artwork.seed(tile.artwork_url.as_str(), &banner);
    }

    assert!(spotlight.get_count() > 0);
    // A pending poster must not be filled with the landscape and then ignored on arrival.
    assert_eq!(spotlight.get_item().cover.size().width, 0);

    let poster_width = |url: &str| {
        80 + tiles
            .iter()
            .position(|tile| tile.poster_url == url)
            .unwrap() as u32
    };

    for tile in tiles.iter() {
        let card = snapshot
            .iter()
            .find(|card| card.artwork.backdrop.as_deref() == Some(tile.artwork_url.as_str()))
            .unwrap();

        assert_eq!(
            card.artwork.poster.as_deref(),
            Some(tile.poster_url.as_str())
        );

        session.artwork.seed(
            tile.poster_url.as_str(),
            &image(poster_width(tile.poster_url.as_str()), 130),
        );
    }

    assert_eq!(spotlight.get_item().cover.size().height, 130);
    for i in 0..spotlight.get_count() {
        spotlight.invoke_choose(i);
        pump.step();

        let item = spotlight.get_item();
        let tile = tiles.row_data(item.id as usize).unwrap();

        assert_eq!(tile.artwork.size(), banner.size());
        assert_eq!(
            item.cover.size().width,
            poster_width(tile.poster_url.as_str())
        );
        assert_eq!(libraries.get_banner().size(), banner.size());
    }
}

#[test]
fn libraries_tiles_start_in_the_lower_backdrop_fade() {
    let size = PhysicalSize::new(2048, 1152);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Libraries);

    let data = ui.global::<crate::LibrariesData>();

    data.set_heading("Home server".into());

    let solid = |r: u8, g: u8, b: u8| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(80, 40);

        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(pixels)
    };

    data.set_banner(solid(250, 192, 97));
    data.set_tiles(ModelRc::new(VecModel::from(
        (1..=4)
            .map(|key| crate::LibraryTile {
                key,
                name: format!("Library {key}").into(),
                detail: "30 titles".into(),
                artwork: solid(25, 68, 238),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    pump.run_for(Duration::from_millis(650));

    let layout = ui.global::<ShellLayout>();
    let x = layout.get_left() as usize + 85;
    let first_tile = {
        let pixels = pump.pixels.borrow();
        (150..850)
            .find(|&y| {
                let px = pixels[y * size.width as usize + x];
                px.b > 170 && px.b > px.r.saturating_add(100)
            })
            .unwrap()
    };
    let before_art = pump.pixels.borrow()[(first_tile - 50) * size.width as usize + 1700];

    assert!(
        (495..560).contains(&first_tile),
        "expected tiles directly below the compact overview, got {first_tile}"
    );
    assert!(
        before_art.r < 195,
        "the backdrop above the tile is already fading"
    );
    if let Some(output) = std::env::var_os("AKARU_REVIEW_SHOTS") {
        save(
            &PathBuf::from(output).join("libraries-lower-tiles.png"),
            &pump,
            size,
        )
        .unwrap();
    }
}

#[test]
fn shared_backdrop_spotlight_uses_the_right_cover_action_on_each_page() {
    check_shared_backdrop_spotlight(PhysicalSize::new(1280, 900));
}

#[test]
fn shared_backdrop_spotlight_at_minimum_window_size() {
    check_shared_backdrop_spotlight(PhysicalSize::new(1024, 640));
}

fn check_shared_backdrop_spotlight(size: PhysicalSize) {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<ShellLayout>().set_reduced_motion(true);

    let solid = |r: u8, g: u8, b: u8| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(80, 120);

        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(pixels)
    };
    let calls = Rc::new(RefCell::new(Vec::new()));

    ui.global::<HomeData>().on_open_title({
        let calls = calls.clone();
        move |id| calls.borrow_mut().push((PageKind::Home, id))
    });
    ui.global::<crate::LibrariesData>().on_open_library({
        let calls = calls.clone();
        move |id| calls.borrow_mut().push((PageKind::Libraries, id))
    });
    ui.global::<LibraryData>().on_open_title({
        let calls = calls.clone();
        move |id| calls.borrow_mut().push((PageKind::Library, id))
    });
    ui.on_open_title({
        let calls = calls.clone();
        move |id| calls.borrow_mut().push((PageKind::Discover, id))
    });

    let shared = ui.global::<crate::BackdropSpotlightData>();

    shared.set_count(3);
    shared.set_index(1);

    let slide = crate::Slide {
        id: 21,
        title: "An unusually long spotlight title that can run to the next line".into(),
        synopsis: format!(
            "A multi-paragraph description must remain readable above the action.\n\n{}",
            "Long descriptions end with an ellipsis at a complete line. ".repeat(20)
        )
        .into(),
        genres: ModelRc::from(&[slint::SharedString::from("Adventure")][..]),
        score: 85,
        score_text: "8.5".into(),
        releasing: true,
        episodes: "11 episodes released".into(),
        cover: solid(20, 85, 235),
        ..Default::default()
    };

    shared.set_item(slide.clone());
    ui.set_slides(ModelRc::from(&[slide][..]));

    let output = std::env::var_os("AKARU_BACKDROP_QA").map(PathBuf::from);
    for page in [
        PageKind::Home,
        PageKind::Libraries,
        PageKind::Library,
        PageKind::Discover,
    ] {
        ui.set_page(page);
        pump.run_for(Duration::from_millis(120));
        if let Some(output) = &output {
            save(
                &output.join(format!("long-spotlight-{}-{page:?}.png", size.width)),
                &pump,
                size,
            )
            .unwrap();
        }

        let x = 155;
        let y = {
            let pixels = pump.pixels.borrow();
            (110..420)
                .find(|&y| {
                    let px = pixels[y * size.width as usize + x];
                    px.b > px.r.saturating_add(100)
                })
                .unwrap_or(0)
                + 10
        };

        let position = LogicalPosition::new(x as f32, y as f32);
        let sample = pump.pixels.borrow()[y * size.width as usize + x];

        assert!(sample.b > sample.r.saturating_add(100), "cover in {page:?}");

        if page == PageKind::Home && size.width == 1024 {
            let frame = pump.pixels.borrow();
            let pixel = |x: usize, y: usize| frame[y * size.width as usize + x];
            let cover_end = (y..size.height as usize)
                .rfind(|&y| {
                    let p = pixel(155, y);
                    p.b > p.r.saturating_add(100)
                })
                .unwrap();

            let heading_start = ((cover_end + 1)..size.height as usize)
                .find(|&y| {
                    (112..198).any(|x| {
                        let p = pixel(x, y);
                        p.r > 210 && p.g > 210 && p.b > 210
                    })
                })
                .expect("Home heading should be visible");

            assert!(
                heading_start > cover_end + 16,
                "Home ({heading_start}) must clear the cover ({cover_end})"
            );
        }
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            ui.window().dispatch_event(event);
            pump.step();
        }

        assert_eq!(calls.borrow().last(), Some(&(page, 21)));
    }
}

fn seed_shared_backdrop_fixture(ui: &AppWindow, banner: &Image) {
    let slides = || {
        ModelRc::new(VecModel::from(vec![crate::Slide {
            id: 1,
            title: "Shared backdrop".into(),
            banner: banner.clone(),
            has_banner: true,
            ..Default::default()
        }]))
    };

    ui.global::<HomeData>().set_banner(banner.clone());
    ui.global::<crate::LibrariesData>()
        .set_banner(banner.clone());
    ui.global::<LibraryData>().set_banner(banner.clone());
    ui.global::<TitleData>().set_header(TitleHeader {
        title: "Title".into(),
        banner: banner.clone(),
        ..Default::default()
    });
    ui.global::<crate::MangaData>()
        .set_spotlight(crate::MangaSpotlight {
            name: "Shared manga backdrop".into(),
            banner: banner.clone(),
            ..Default::default()
        });
    ui.set_slides(slides());

    let plex = ui.global::<crate::PlexDiscoverData>();

    plex.set_tab_index(4);
    plex.set_featured(slides());

    let movies = ui.global::<SeerrData>();

    movies.set_discover_tab(3);
    movies.set_featured(slides());
}

#[test]
fn page_backdrops_share_a_text_scrim_and_fade_into_the_screen() {
    let (pump, ui, _context) = review_window(1280, 900);
    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 500);

    banner.make_mut_slice().fill(Rgba8Pixel {
        r: 250,
        g: 192,
        b: 97,
        a: 255,
    });

    let banner = Image::from_rgba8(banner);

    seed_shared_backdrop_fixture(&ui, &banner);

    let output = std::env::var_os("AKARU_BACKDROP_QA").map(PathBuf::from);
    let layout = ui.global::<ShellLayout>();

    layout.set_edge(crate::NavigationEdge::Top);
    layout.set_reduced_motion(true);
    pump.step();

    let top = layout.get_top() as usize;
    let edge = top + ((900 - top) as f32 * 0.7) as usize;
    let sample_y = top + 225;
    let baseline = RefCell::new(None::<Vec<u8>>);

    let check = |name: &str| {
        pump.run_for(Duration::from_millis(160));

        let px = |x: usize, y: usize| pump.pixels.borrow()[y * 1280 + x].r;
        let (left, right) = (px(350, sample_y), px(1245, sample_y));

        if let Some(output) = &output {
            save(
                &output.join(format!("{name}.png")),
                &pump,
                PhysicalSize::new(1280, 900),
            )
            .unwrap();
        }

        assert!(
            right > 145,
            "{name}: readable art on the right, got {right}"
        );
        assert!(
            left + 48 < right,
            "{name}: text area darker than art ({left}, {right})"
        );

        for y in (edge - 7)..=(edge + 4) {
            assert!(px(1245, y) < 12, "{name}: bright lower edge at {y}");
        }

        let signature = [145, 245, 345, 445, 525]
            .map(|y| px(1245, top + y))
            .to_vec();
        let mut baseline = baseline.borrow_mut();
        if let Some(home) = baseline.as_ref() {
            assert_eq!(
                signature, *home,
                "{name}: full-height backdrop must match Home"
            );
        } else {
            *baseline = Some(signature);
        }
    };

    for (page, name) in [
        (PageKind::Home, "home"),
        (PageKind::Libraries, "libraries"),
        (PageKind::Library, "library"),
        (PageKind::Title, "title"),
        (PageKind::Manga, "manga"),
    ] {
        ui.set_page(page);
        check(name);
    }
    ui.set_page(PageKind::Discover);
    for (tab, name) in [(0, "anilist"), (4, "plex"), (3, "movies")] {
        ui.set_tab(tab);
        check(name);
    }

    let music = ui.global::<MusicData>();

    music.set_backdrop(banner);
    music.set_has_backdrop(true);
    music.set_visible(true);
    music.set_expanded(true);
    // The full-window player may sit above or below the chrome. Its surface
    // still uses the shared crop and must fade into uninterrupted black.
    pump.run_for(Duration::from_millis(160));

    assert!(pump.pixels.borrow()[185 * 1280 + 1245].r > 145);
    assert!(pump.pixels.borrow()[675 * 1280 + 1245].r < 12);
    if let Some(output) = &output {
        save(
            &output.join("now-playing.png"),
            &pump,
            PhysicalSize::new(1280, 900),
        )
        .unwrap();
    }
}

#[test]
fn shared_backdrop_keeps_a_high_subject_visible_across_pages() {
    // At this ultrawide ratio a cover crop can erase the head even before
    // the shelf overlaps the art. Use the real Rust callback on every page.
    let size = PhysicalSize::new(1920, 780);
    let (pump, ui, _context) = review_window(size.width, size.height);

    crate::smart_backdrop::bind(&ui);
    ui.global::<ShellLayout>().set_reduced_motion(true);

    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(720, 480);

    for (i, p) in banner.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % 720, i / 720);

        *p = match (x, y) {
            (400..=475, 26..=79) => Rgba8Pixel::new(252, 45, 28, 255),
            (390..=500, 76..=410) => Rgba8Pixel::new(83, 169, 102, 255),
            _ => Rgba8Pixel::new(58, 106, 170, 255),
        };
    }

    let banner = Image::from_rgba8(banner);

    seed_shared_backdrop_fixture(&ui, &banner);

    let visible_head = |name| {
        pump.run_for(Duration::from_millis(170));

        let pixels = pump.pixels.borrow();
        let distinctive = pixels
            .chunks_exact(size.width as usize)
            .skip(12)
            .take(235)
            .flat_map(|row| row[900..1810].iter())
            .filter(|p| p.r >= 90 && p.r > p.b.saturating_add(48))
            .count();

        assert!(
            distinctive > 160,
            "{name}: expected the head above the content, got {distinctive} pixels"
        );
    };

    for (page, name) in [
        (PageKind::Home, "home"),
        (PageKind::Libraries, "libraries"),
        (PageKind::Library, "library"),
        (PageKind::Title, "title"),
        (PageKind::Manga, "manga"),
    ] {
        ui.set_page(page);
        visible_head(name);
    }
    ui.set_page(PageKind::Discover);
    for (tab, name) in [(0, "AniList"), (4, "Plex"), (3, "Movies")] {
        ui.set_tab(tab);
        visible_head(name);
    }

    let music = ui.global::<MusicData>();

    music.set_backdrop(banner);
    music.set_has_backdrop(true);
    music.set_visible(true);
    music.set_expanded(true);
    visible_head("Now playing");
}

#[test]
fn shared_backdrop_crossfade_does_not_flash_dark_or_keep_a_stale_source() {
    let (pump, ui, _platform) = review_window(1280, 720);

    crate::smart_backdrop::bind(&ui);
    ui.set_page(PageKind::Home);
    ui.global::<ShellLayout>().set_reduced_motion(false);

    let home = ui.global::<HomeData>();
    let solid = |r, g, b| {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(720, 420);

        pixels.make_mut_slice().fill(Rgba8Pixel::new(r, g, b, 255));
        Image::from_rgba8(pixels)
    };
    let red = solid(235, 32, 18);
    let blue = solid(18, 32, 235);
    let green = solid(18, 235, 18);
    let sample = || pump.pixels.borrow()[175 * 1280 + 1030];
    let settle = || {
        for _ in 0..52 {
            pump.step();
        }
    };

    home.set_banner(red.clone());
    settle();

    let before = sample();

    assert!(before.r >= 120 && before.b < 36);

    let reference = u16::from(before.r) + u16::from(before.b);

    home.set_banner(blue);

    let mut mixed = false;

    for _ in 0..52 {
        pump.step();

        let p = sample();

        mixed |= p.r > 38 && p.b > 38;

        assert!(
            u16::from(p.r) + u16::from(p.b) >= reference * 89 / 100,
            "valid-to-valid crossfade flashed dark: {p:?} vs {before:?}"
        );
    }

    assert!(mixed, "the native renderer did not animate the crossfade");
    assert!(sample().b >= 120 && sample().r < 36);

    home.set_banner(red.clone());
    for _ in 0..4 {
        pump.step();
    }

    let outgoing = sample();

    home.set_banner(green);
    for _ in 0..2 {
        pump.step();

        assert!(
            sample().b.abs_diff(outgoing.b) < 30,
            "a rapid source change replaced the dominant layer: {outgoing:?} -> {:?}",
            sample()
        );
    }
    settle();

    assert!(sample().g >= 120 && sample().r < 36 && sample().b < 36);

    // Interrupt again at a balanced mix. Neither visible source may
    // disappear, and a superseded request should never reach the screen.
    home.set_banner(red);
    for _ in 0..22 {
        pump.step();
    }

    let middle = sample();

    assert!(middle.r > 38 && middle.g > 38, "expected a mix: {middle:?}");

    home.set_banner(solid(18, 32, 235));
    for _ in 0..2 {
        pump.step();

        assert!(sample().b < 36, "flashed an interim banner: {:?}", sample());
    }
    home.set_banner(solid(235, 235, 18));
    for _ in 0..104 {
        pump.step();

        assert!(sample().b < 36, "replayed stale artwork: {:?}", sample());
    }

    assert!(sample().r >= 120 && sample().g >= 120);

    home.set_banner(Image::default());
    settle();

    assert!(sample().g < 24, "removing the source left stale artwork");
}

#[test]
#[ignore = "renders locally supplied artwork into AKARU_REVIEW_SHOTS"]
fn review_library_backdrop_at_reported_size() {
    review_library_backdrop_art(PhysicalSize::new(2048, 1022));
}

#[test]
#[ignore = "renders locally supplied artwork into AKARU_REVIEW_SHOTS"]
fn review_library_backdrop_at_compact_size() {
    review_library_backdrop_art(PhysicalSize::new(1024, 640));
}

fn review_library_backdrop_art(size: PhysicalSize) {
    let source = std::env::var_os("AKARU_BACKDROP_QA_ART").expect("local backdrop file");
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("review folder"));

    std::fs::create_dir_all(&output).unwrap();

    let rgba = image::open(source).unwrap().into_rgba8();
    let art = Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    ));
    let title = std::env::var("AKARU_BACKDROP_QA_TITLE").unwrap_or_else(|_| "Featured film".into());
    let (pump, ui, _context) = review_window(size.width, size.height);

    crate::smart_backdrop::bind(&ui);

    let nav = ui.global::<ShellLayout>();

    nav.set_reduced_motion(true);
    ui.set_page(PageKind::Library);
    ui.set_menu_current(Page::library("all").menu_index());
    ui.set_rail_current(crate::navigation::RAIL_LIBRARIES);

    let library = ui.global::<LibraryData>();

    library.set_name("Movies".into());
    library.set_count("8".into());
    library.set_tabs(ModelRc::from(&[slint::SharedString::from("Library")][..]));
    library.set_sorts(ModelRc::from(
        &["Catalog order".into(), "Title".into(), "Newest".into()][..],
    ));
    library.set_posters(ModelRc::new(VecModel::from(
        (0..8)
            .map(|id| Poster {
                id,
                title: format!("Movie {}", id + 1).into(),
                cover: still((id * 30 + 15) as u8),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));

    let spotlight = ui.global::<crate::BackdropSpotlightData>();

    spotlight.set_item(crate::Slide {
        id: 1,
        title: title.into(),
        cover: art.clone(),
        banner: art.clone(),
        has_banner: true,
        ..Default::default()
    });
    library.set_banner(art);
    pump.run_for(Duration::from_millis(650));

    let painted = pump
        .pixels
        .borrow()
        .chunks_exact(size.width as usize)
        .skip(65)
        .take(100)
        .any(|row| {
            row[size.width as usize / 2..size.width as usize - 30]
                .iter()
                .any(|p| p.r.max(p.g).max(p.b) > 24)
        });

    assert!(
        painted,
        "the native renderer did not draw the Library backdrop"
    );
    // Opt in only with the reported image; these are its
    // foreground colors, not assumptions about arbitrary artwork.
    if std::env::var_os("AKARU_BACKDROP_QA_ASSERT_HEADROOM").is_some() {
        let (columns, rows, expected_start, min_pixels) = if size.width == 1024 {
            (490..650, 165, 58..125, 400)
        } else {
            (1100..1300, 190, 80..121, 1000)
        };
        let pixels = pump.pixels.borrow();

        let face_pixels_per_row: Vec<_> = pixels
            .chunks_exact(size.width as usize)
            .take(rows)
            .map(|row| {
                row[columns.clone()]
                    .iter()
                    .filter(|p| {
                        p.r > 65
                            && p.b > 18
                            && p.r > p.g.saturating_add(12)
                            && p.g > p.b.saturating_add(8)
                    })
                    .count()
            })
            .collect();
        let start = face_pixels_per_row
            .windows(3)
            .position(|rows| rows.iter().all(|count| *count >= 6))
            .expect("reported face must be visible in the hero");

        assert!(
            expected_start.contains(&start),
            "reported face begins at y={start}, outside {expected_start:?}"
        );
        assert!(
            face_pixels_per_row
                .iter()
                .skip(start)
                .take(48)
                .sum::<usize>()
                >= min_pixels,
            "most of the reported face should remain visible"
        );
    }

    save(
        &output.join(format!(
            "library-backdrop-{}x{}.png",
            size.width, size.height
        )),
        &pump,
        size,
    )
    .unwrap();
}

#[test]
fn appearance_card_sizes_update_independently_and_persist() {
    use akaru_app::settings::CardSize;

    const CHILD: &str = "AKARU_CARD_DENSITY_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::review_shots::appearance_card_sizes_update_independently_and_persist",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline"].into_iter().map(str::to_owned)).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();

    session
        .router
        .open(Page::Settings(akaru_app::SettingsTab::Appearance));
    pump.run_for(Duration::from_millis(100));

    let data = ui.global::<SettingsData>();
    let layout = ui.global::<ShellLayout>();
    let row_value = |id| {
        data.get_rows()
            .iter()
            .find(|row| row.id == id)
            .unwrap()
            .value
    };
    let resume = "appearance.continue-card-size";
    let poster = "appearance.media-card-size";
    let spoilers = "appearance.hide-spoilers";

    assert!(!data.get_protecting());

    data.invoke_change(spoilers.into(), "true".into());

    assert!(data.get_protecting());
    assert!(
        data.get_hide_spoiler_titles()
            && data.get_hide_spoiler_thumbnails()
            && data.get_hide_spoiler_descriptions()
    );

    pump.run_for(Duration::from_millis(700));

    assert!(
        session
            .app
            .settings()
            .unwrap()
            .interface
            .content
            .hide_spoilers
    );

    data.invoke_change(spoilers.into(), "false".into());

    assert!(!data.get_protecting());

    pump.run_for(Duration::from_millis(700));

    assert_eq!(row_value(resume), "Default");
    assert_eq!(row_value(poster), "Default");
    assert_eq!(layout.get_continue_card_scale(), 1.0);
    assert_eq!(layout.get_media_card_scale(), 1.0);

    data.invoke_change(resume.into(), "Compact".into());

    assert_eq!(layout.get_continue_card_scale(), 0.8);
    assert_eq!(layout.get_media_card_scale(), 1.0);

    pump.run_for(Duration::from_millis(200));
    data.invoke_change(poster.into(), "Large".into());

    assert_eq!(layout.get_continue_card_scale(), 0.8);
    assert_eq!(layout.get_media_card_scale(), 1.25);

    pump.run_for(Duration::from_millis(700));

    let appearance = session.app.settings().unwrap().appearance;

    assert_eq!(appearance.continue_watching_card_size, CardSize::Compact);
    assert_eq!(appearance.media_card_size, CardSize::Large);

    data.invoke_change(resume.into(), "Default".into());

    assert_eq!(layout.get_continue_card_scale(), 1.0);
    assert_eq!(layout.get_media_card_scale(), 1.25);
}

#[test]
fn a_partly_scrolled_poster_crops_the_same_preview_without_reflow() {
    let (pump, ui, _context) = review_window(900, 640);

    ui.set_page(PageKind::MyLists);

    let my_lists = ui.global::<MyListsData>();
    let picked = Rc::new(RefCell::new(Vec::new()));

    my_lists.on_open_row({
        let picked = picked.clone();
        move |id| picked.borrow_mut().push(id)
    });

    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(80, 40);

    banner.make_mut_slice().fill(Rgba8Pixel {
        r: 245,
        g: 10,
        b: 10,
        a: 255,
    });

    let poster = Poster {
        id: 21,
        title: "Partly scrolled poster".into(),
        alt_title: "Alternate name".into(),
        format_line: "Winter 2014".into(),
        banner: Image::from_rgba8(banner),
        has_banner: true,
        action: "View anime".into(),
        ..Default::default()
    };
    let hover = ui.global::<HoverCard>();
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = slint::platform::PointerEventButton::Left;

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();
    };

    pump.step();

    let sample = |x: usize, y: usize, run: usize| {
        let pixels = pump.pixels.borrow();
        (y..y + run)
            .map(|row| pixels[row * 900 + x].r)
            .collect::<Vec<_>>()
    };

    hover.invoke_show_for(poster.clone(), 270.0, 155.0, 226.0, 358.0, 1);
    pump.step();

    let full = sample(350, 155, 110);
    let body_before_crop = sample(350, 235, 110);

    hover.invoke_show_for(poster.clone(), 270.0, 30.0, 226.0, 358.0, 1);
    pump.step();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(350.0, 127.0),
    });
    pump.run_for(Duration::from_millis(250));

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * 900 + x].r;

    assert!(hover.get_open());
    assert!(
        px(350, 45) < 70,
        "the preview image painted over navigation"
    );
    // A clipped My Lists tile retains the banner's original vertical offset.
    assert_eq!(sample(350, 110, 110), body_before_crop);
    assert!(px(350, 402) < 12, "the popup must stop at the next row");

    click(350.0, 45.0);

    assert!(
        picked.borrow().is_empty(),
        "the preview intercepted a top bar click"
    );

    click(350.0, 127.0);

    assert_eq!(&*picked.borrow(), &[21]);

    // Hover a different card that's clipped at the bottom of the same view.
    let mut last = poster;

    last.id = 22;
    hover.invoke_show_for(last.clone(), 270.0, 464.0, 226.0, 358.0, 1);
    pump.step();

    assert!(
        px(350, 477) > 160,
        "the preview stays on the visible poster"
    );
    assert!(
        px(350, 440) < 12,
        "the preview must not jump above its poster"
    );
    assert_eq!(sample(350, 464, 110), full);

    click(350.0, 490.0);

    assert_eq!(
        &*picked.borrow(),
        &[21, 22],
        "a sufficiently visible bottom-clipped card still opens"
    );

    last.id = 23;
    hover.invoke_show_for(last, 270.0, 559.0, 226.0, 358.0, 1);
    pump.step();

    assert_eq!(sample(350, 559, 81), full[..81]);

    click(350.0, 579.0);

    assert_eq!(
        &*picked.borrow(),
        &[21, 22, 23],
        "the visible part remains interactive; it does not switch layouts"
    );
}

#[path = "nav_look_tests.rs"]
mod nav_look_tests;

#[test]
fn discover_manga_genres_filter_only_the_japanese_trending_shelf() {
    use crate::catalog::{Catalog, Shelf, ShelfKind, Title};

    let (pump, ui, _context) = review_window(1440, 900);
    let options = Options::parse(["--offline"].into_iter().map(str::to_owned)).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    session.router.start(Page::Discover);

    let entry = |id, name: &str, genre: &str| Title {
        id,
        title: name.into(),
        genres: vec![genre.into()],
        ..Default::default()
    };
    let shelf = |kind, titles| Shelf { kind, titles };

    let catalog = Catalog {
        trending: vec![
            entry(1, "Anime Fantasy", "Fantasy"),
            entry(2, "Anime Mystery", "Mystery"),
        ],
        shelves: vec![
            shelf(
                ShelfKind::Manga,
                vec![
                    entry(50, "Manga Adventure", "Adventure"),
                    Title {
                        year: Some(2024),
                        ..entry(51, "Manga Comedy", "Comedy")
                    },
                ],
            ),
            shelf(ShelfKind::Manhwa, vec![entry(60, "Manhwa", "Action")]),
            shelf(ShelfKind::Manhua, vec![entry(70, "Manhua", "Action")]),
        ],
        ..Default::default()
    };

    let discover = ui.global::<crate::DiscoverControls>();
    let ids = |heading: &str| {
        discover
            .get_manga_shelves()
            .iter()
            .find(|row| row.heading == heading)
            .unwrap()
            .cards
            .iter()
            .map(|card| card.id)
            .collect::<Vec<_>>()
    };

    session.shell.install_catalog(catalog.clone());
    ui.set_genre(2);
    ui.invoke_genre_selected(2);

    assert_eq!(ui.get_trending().row_data(0).unwrap().id, 2);

    ui.invoke_tab_selected(2);
    pump.step();

    let options = discover.get_manga_genres().iter().collect::<Vec<_>>();

    assert_eq!(
        options,
        ["All", "Adventure", "Comedy"].map(slint::SharedString::from)
    );
    assert_eq!(ids("Trending Manga"), [50, 51]);
    assert_eq!(discover.get_manga_genre(), 0);

    let manga = discover.get_manga_shelves().row_data(0).unwrap();

    assert!(manga.cards.row_data(0).unwrap().season.is_empty());
    assert_eq!(manga.cards.row_data(1).unwrap().season, "2024");

    let pixels = SharedPixelBuffer::<Rgba8Pixel>::new(120, 180);

    session.shell.install_artwork(crate::artwork::Artwork {
        id: 51,
        kind: crate::artwork::Kind::Cover,
        pixels,
    });
    discover.invoke_manga_genre_selected(2);

    assert_eq!(discover.get_manga_genre(), 2);
    assert_eq!(ids("Trending Manga"), [51]);
    assert_eq!(ids("Trending Manhwa"), [60]);
    assert_eq!(ids("Trending Manhua"), [70]);

    let card = discover
        .get_manga_shelves()
        .row_data(0)
        .unwrap()
        .cards
        .row_data(0)
        .unwrap();

    assert!(
        card.cover.size().width > 0,
        "filter must retain loaded poster artwork"
    );

    if let Some(output) = std::env::var_os("AKARU_DISCOVER_MANGA_GENRE_QA") {
        pump.run_for(Duration::from_millis(440));
        save(&PathBuf::from(output), &pump, PhysicalSize::new(1440, 900)).unwrap();
    }

    session.shell.install_catalog(catalog);

    assert_eq!(discover.get_manga_genre(), 2);
    assert_eq!(ids("Trending Manga"), [51]);

    ui.invoke_tab_selected(0);

    assert_eq!(ui.get_genre(), 2);
    assert_eq!(ui.get_trending().row_data(0).unwrap().id, 2);

    ui.invoke_tab_selected(2);

    assert_eq!(discover.get_manga_genre(), 2);

    discover.invoke_manga_genre_selected(0);

    assert_eq!(ids("Trending Manga"), [50, 51]);
}

#[test]
fn discover_provider_trigger_has_the_same_outline_without_a_hero() {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(1440, 900);

    ui.set_page(PageKind::Discover);
    ui.global::<crate::PlexDiscoverData>().set_tab_index(4);
    ui.global::<SeerrData>().set_discover_tab(3);

    let controls = ui.global::<crate::DiscoverControls>();
    let edge_pixels = || {
        let pixels = pump.pixels.borrow();
        // All three triggers are right-aligned, but have different widths.
        // Look inside the identical right-hand curve, beyond text and
        // chevron. Outside this edge, the renderer samples the page behind it.
        (86..100)
            .flat_map(|y| (1391..1396).map(move |x| (x, y)))
            .map(|(x, y)| pixels[y * 1440 + x].r)
            .collect::<Vec<_>>()
    };

    let mut baseline = None;
    for (tab, name) in [(2, "AniList"), (4, "Plex"), (3, "Seerr")] {
        ui.set_tab(tab);
        ui.window().dispatch_event(WindowEvent::PointerExited);
        pump.run_for(Duration::from_millis(220));

        let edge = edge_pixels();

        assert!(
            edge.iter().any(|pixel| *pixel > 20),
            "{name} outlined edge is not visible"
        );

        if let Some(baseline) = &baseline {
            assert_eq!(edge, *baseline, "{name} trigger should match AniList");
        } else {
            baseline = Some(edge);
        }

        let position = LogicalPosition::new(1360., 92.);

        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        pump.step();

        assert!(controls.get_provider_open(), "{name} selector should open");

        controls.set_provider_open(false);
    }
}

#[test]
fn a_visible_hover_card_can_drag_its_discover_shelf_without_opening_a_title() {
    use slint::platform::PointerEventButton;

    let (pump, ui, _context) = review_window(1440, 900);

    ui.set_page(PageKind::Discover);
    ui.set_trending(ModelRc::new(VecModel::from(
        (1..=16)
            .map(|id| Poster {
                id,
                title: format!("Fixture {id}").into(),
                cover: still(80),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));

    let offset = Rc::new(std::cell::Cell::new(0.0_f32));
    let opened = Rc::new(std::cell::Cell::new(0));
    let row = ui.global::<crate::Ids>().get_trending_row();

    ui.on_scrolled({
        let offset = offset.clone();
        move |which, x| {
            if which == row {
                offset.set(x);
            }
        }
    });
    ui.on_open_title({
        let opened = opened.clone();
        move |id| opened.set(id)
    });

    let cursor = |x, y| {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
        pump.step();
    };

    pump.run_for(Duration::from_millis(330));

    let hover = ui.global::<crate::HoverCard>();
    let y = (145..800)
        .step_by(12)
        .find(|y| {
            cursor(360.0, *y as f32);
            hover.get_open() && hover.get_rail_can_drag()
        })
        .expect("poster shelf exposes an interactive hover card") as f32;
    let at = LogicalPosition::new(360.0, y);
    let button = PointerEventButton::Left;

    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: at,
        button,
    });
    cursor(317.0, y);
    cursor(245.0, y);
    cursor(220.0, y);
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(220.0, y),
        button,
    });
    pump.step();

    assert!(
        offset.get() < -70.0,
        "drag moved shelf by only {}",
        offset.get()
    );
    assert_eq!(opened.get(), 0, "a drag must not open the poster");

    cursor(365.0, y + 20.0);

    let at = LogicalPosition::new(365.0, y + 20.0);

    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: at,
        button,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: at,
        button,
    });
    pump.step();

    assert!(opened.get() > 0, "a short click must still open the poster");
}

#[test]
fn a_hover_preview_stays_in_its_card_lane_and_leaves_the_row_below_visible() {
    let (pump, ui, _context) = review_window(900, 680);
    let hover = ui.global::<HoverCard>();
    let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(80, 40);

    art.make_mut_slice().fill(Rgba8Pixel {
        r: 245,
        g: 10,
        b: 10,
        a: 255,
    });

    let poster = Poster {
        id: 21,
        title: "Test show".into(),
        alt_title: "Alternate name".into(),
        format_line: "Fall 2012".into(),
        banner: Image::from_rgba8(art),
        has_banner: true,
        action: "View anime".into(),
        ..Default::default()
    };

    ui.set_page(PageKind::MyLists);
    pump.step();

    let pixel = |x: usize, y: usize| pump.pixels.borrow()[y * 900 + x].r;
    let before = pixel(350, 600);
    let gutter_left = pixel(285, 180);
    let gutter_right = pixel(495, 180);
    let outskirts = [
        pixel(266, 420),
        pixel(534, 420),
        pixel(400, 151),
        pixel(400, 594),
    ];
    let outside = [
        pixel(260, 420),
        pixel(540, 420),
        pixel(400, 145),
        pixel(400, 600),
    ];

    for owner in 0..=5 {
        hover.invoke_show_for(poster.clone(), 270.0, 155.0, 260.0, 435.0, owner);
        pump.step();

        assert!(pixel(350, 180) > 150);
        assert_eq!(pixel(350, 530), pixel(350, 550));
        assert_ne!(
            pixel(350, 550),
            before,
            "owner {owner}: the panel fills the tile and caption"
        );
        assert_eq!(
            pixel(350, 600),
            before,
            "owner {owner}: the next row is not covered"
        );
    }

    let expanded = [
        pixel(266, 420),
        pixel(534, 420),
        pixel(400, 151),
        pixel(400, 594),
    ];
    let unchanged = [
        pixel(260, 420),
        pixel(540, 420),
        pixel(400, 145),
        pixel(400, 600),
    ];

    assert!(
        expanded
            .iter()
            .zip(outskirts)
            .all(|(&shown, before)| shown != before),
        "the shared popup should extend past all four tile edges"
    );
    assert_eq!(
        unchanged, outside,
        "the overhang must stay within the gutter"
    );

    // A horizontally scrolled shelf can start inside the shell viewport.
    // The global popup may not paint or grab hits in the shelf gutter.
    hover.set_rail_left(315.0);
    hover.set_rail_width(155.0);
    pump.step();

    assert_eq!(pixel(285, 180), gutter_left);
    assert_eq!(pixel(495, 180), gutter_right);
    assert!(pixel(350, 180) > 150);

    hover.invoke_show_for(poster, 750.0, 155.0, 260.0, 435.0, 1);
    pump.step();

    assert!(pixel(808, 180) > 150);
    assert!(
        pixel(730, 180) < 80,
        "the edge preview must not shift into the adjacent poster"
    );
}

#[test]
fn onboarding_first_pointer_click_activates_each_unfocused_button() {
    use slint::platform::PointerEventButton;

    use crate::SetupDestination;

    let (pump, ui, _context) = review_window(1024, 640);

    ui.set_page(PageKind::Onboarding);

    let data = ui.global::<OnboardingData>();

    data.set_step(4);

    let routes = Rc::new(RefCell::new(Vec::new()));
    let recorded = routes.clone();

    data.on_finish(move |destination| recorded.borrow_mut().push(destination));
    pump.step();

    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            ui.window().dispatch_event(event);
            pump.step();
        }
    };

    click(401., 242.);

    assert_eq!(data.get_guide(), 1);
    assert!(routes.borrow().is_empty());

    click(495., 426.);

    assert_eq!(*routes.borrow(), [SetupDestination::Streaming]);
}

#[test]
#[ignore = "renders the uncommitted browsing layout at the requested window size"]
fn review_browsing_layout() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").expect("output directory"));
    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let options = Options::parse(["--size".into(), dimensions.clone()].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };
    let ui = &shots.ui;
    let art = (0..6).map(|i| music_art(i, false)).collect::<Vec<_>>();
    let mut scene = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 560);

    for (i, px) in scene.make_mut_slice().iter_mut().enumerate() {
        let x = (i % 1200) as f32;
        let y = (i / 1200) as f32;
        let sky = 1.0 - y / 560.0;

        let sun = (1.0 - ((x - 930.0).hypot(y - 155.0) / 340.0)).max(0.0);
        let ridge = 315.0 + 46.0 * (x / 230.0).sin() + 16.0 * (x / 48.0).cos();

        *px = if y > ridge {
            let light = (y - ridge) / 270.0;
            Rgba8Pixel::new(
                (32.0 + 24.0 * light) as u8,
                (33.0 + 22.0 * light) as u8,
                (77.0 + 36.0 * light) as u8,
                255,
            )
        } else {
            Rgba8Pixel::new(
                (24.0 + 149.0 * sun + 45.0 * sky) as u8,
                (36.0 + 112.0 * sun + 34.0 * sky) as u8,
                (91.0 + 65.0 * sun + 31.0 * sky) as u8,
                255,
            )
        };
    }

    let scene = Image::from_rgba8(scene);
    let home = ui.global::<HomeData>();
    let libraries = ui.global::<crate::LibrariesData>();
    let library = ui.global::<LibraryData>();
    let spotlight = ui.global::<crate::BackdropSpotlightData>();
    let feature = crate::Slide {
        id: 1,
        title: "The Last Light of the Valley".into(),
        cover: art[0].clone(),
        banner: scene.clone(),
        episodes: "2026 · Adventure".into(),
        synopsis: "A young cartographer follows an unexpected signal across the mountains and discovers a valley that never appears on any map.".into(),
        ..Default::default()
    };

    spotlight.set_count(6);
    spotlight.set_item(feature.clone());
    home.set_banner(scene.clone());

    let names = [
        "The Last Light of the Valley",
        "Blue Hour",
        "Northern Line",
        "Paper Planets",
        "A Distant Signal",
        "The Lantern Keeper",
    ];
    let episodes = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut item = wide(i as i32 + 1, name, 1, i as i32 + 2, "Part One", 0.42);

            item.thumbnail = art[i].clone();
            item
        })
        .collect::<Vec<_>>();
    let resume = rail(
        1,
        ui.global::<Ids>().get_home_continue_row(),
        "Continue Watching",
        episodes.clone(),
    );

    home.set_rails(ModelRc::from(
        &[resume.clone(), rail(1, 21, "Next Up", episodes.clone())][..],
    ));
    libraries.set_banner(scene.clone());
    libraries.set_heading("Your libraries".into());
    libraries.set_tiles(ModelRc::from(
        names
            .iter()
            .enumerate()
            .map(|(i, _)| crate::LibraryTile {
                key: i as i32,
                name: [
                    "Movies",
                    "TV Shows",
                    "Anime",
                    "Documentaries",
                    "Concerts",
                    "Family",
                ][i]
                    .into(),
                detail: format!("{} titles", (i + 1) * 24).into(),
                source: "Local library".into(),
                artwork: art[i].clone(),
                ..Default::default()
            })
            .collect::<Vec<_>>()
            .as_slice(),
    ));
    library.set_banner(scene);
    library.set_name("Movies".into());
    library.set_count("24 titles".into());
    library.set_searchable(true);
    library.set_sorts(strings(&["Title", "Recently added", "Year"]));
    library.set_tabs(strings(&["All titles", "Films", "Shows"]));

    let posters = names
        .iter()
        .enumerate()
        .map(|(i, name)| Poster {
            id: i as i32,
            title: (*name).into(),
            cover: art[i].clone(),
            format_line: "2026 · Movie".into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    library.set_posters(ModelRc::from(posters.as_slice()));
    ui.set_slides(ModelRc::from(&[feature][..]));
    ui.set_trending(ModelRc::from(posters.as_slice()));
    for (page, name, item) in [
        (PageKind::Home, "home", 0),
        (PageKind::Libraries, "libraries", 1),
        (PageKind::Library, "library", 1),
        (PageKind::Discover, "discover", 8),
    ] {
        ui.set_page(page);
        ui.set_menu_current(item);
        shots.take(&format!("akaru-{name}-{dimensions}.png"));
    }
}

#[test]
#[ignore = "run in an isolated test process with AKARU_REVIEW_SHOTS"]
fn review_smart_home() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());

    std::fs::create_dir_all(&output).unwrap();

    let size = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let options = Options::parse(["--offline".into(), "--size".into(), size].into_iter()).unwrap();

    assert!(options.offline());

    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };

    session.router.start(Page::Home);

    let home = shots.ui.global::<HomeData>();
    let tools = shots.ui.global::<crate::SmartHome>();
    let wait = |ready: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !ready() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "panel={}, rows={}, status={}",
                home.get_panel(),
                home.get_panel_rows().row_count(),
                home.get_panel_status()
            );

            shots.pump.step();
            std::thread::sleep(Duration::from_millis(16));
        }
    };

    wait(&|| home.get_rails().row_count() > 0);
    home.invoke_open_panel(4);
    tools.invoke_adjust(4);
    wait(&|| home.get_panel_rows().row_count() > 0);

    assert!(
        home.get_panel_rows()
            .iter()
            .all(|row| row.label.contains("On device"))
    );

    tools.invoke_adjust(5);
    wait(&|| tools.get_pinned() && tools.get_pin_count() == 1);
    shots.take("smart-shelves.png");
    home.invoke_open_panel(4);

    assert_eq!(home.get_panel(), 0);
    assert!(
        home.get_rails()
            .iter()
            .any(|rail| rail.title.as_str() == "Ready offline" && rail.posters.row_count() > 0)
    );

    shots.take("smart-pinned.png");
    home.invoke_open_panel(5);
    wait(&|| home.get_panel() == 5 && home.get_panel_rows().row_count() == 3);

    let labels = || {
        home.get_panel_rows()
            .iter()
            .map(|row| row.label.to_string())
            .collect::<Vec<_>>()
    };
    let first = labels();

    assert!(
        first
            .iter()
            .all(|label| label.contains(" min") && label.contains("On device"))
    );
    assert_eq!(
        first.iter().collect::<std::collections::HashSet<_>>().len(),
        3
    );

    shots.take("smart-tonight.png");
    tools.invoke_adjust(6);

    assert_ne!(first, labels());

    session.router.leave();
}

#[test]
#[ignore = "renders player, chapters, trip mode, connections and readers into AKARU_REVIEW_SHOTS"]
fn review_playback_and_trip() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());

    std::fs::create_dir_all(&output).unwrap();

    let size = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let options = Options::parse(["--offline".into(), "--size".into(), size].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let shots = Shots {
        pump,
        ui,
        output,
        size: PhysicalSize::new(options.width, options.height),
    };

    review_player(&shots);
    review_seek_previews(&shots);
    review_downloads(&shots);
    review_manga(&shots);
    review_books(&shots);
}
