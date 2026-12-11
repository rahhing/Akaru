#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod anilist_login;
mod appearance;
mod artwork;
mod artwork_store;
mod bench;
mod browser;
mod cards;
mod catalog;
mod desktop_instance;
mod diff_model;
mod focus;
mod frames;
mod keys;
mod loader;
mod media_controls;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(not(target_os = "linux"))]
mod native_media;
mod navigation;
mod pages;
mod picker;
mod playback;
mod power;
mod presence;
mod profiles;
mod router;
mod screenshot;
mod shell;
mod shortcuts;
mod stream;
mod text;
mod window_chrome;

use std::{cell::RefCell, path::PathBuf, process::ExitCode, rc::Rc, sync::Arc, time::Duration};

use akaru_app::{
    AniListId, App, Candidate, CustomItemId, DesktopSecretStore, ExtensionId, LibraryId,
    LocalLibraryError, MatchInboxTab, MemorySecretStore, ProfileError, StartConfig, StartupError,
    StartupOptions, TitleKey,
};
use akaru_net::FetchError;
use akaru_player::{StoryboardStore, storyboard};
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};
use tokio::runtime::Runtime;

use crate::{
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    loader::{Source, Update},
    navigation::{Page, PlayRequest},
    pages::Context,
    router::{Router, Video},
    shell::Shell,
};

slint::include_modules!();

thread_local! {
    static SHELL: RefCell<Option<Rc<Shell>>> = const { RefCell::new(None) };
}

const SYNTHETIC_SOURCE: &str = "akaru-synthetic";
const DEFAULT_TITLE: &str = "1";
const PROFILE_NAME: &str = "Default";

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("unknown argument {0}")]
    UnknownArgument(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("{0} is not a size like 1440x900")]
    InvalidSize(String),
    #[error("{0} is not a number of seconds")]
    InvalidSeconds(String),
    #[error(
        "{0} is not a route; use home, libraries, library[:id], discover, title[:index], match-inbox, my-lists, accounts, extensions, player or sign-in"
    )]
    UnknownRoute(String),
    #[error("the player route needs a clip from --play or --clip")]
    MissingClip,
    #[error("--scroll-bench runs on a library route without --play")]
    ScrollBenchRoute,
    #[error("the scroll benchmark could not observe rendering")]
    Bench(#[from] slint::SetRenderingNotifierError),
    #[error("the window could not be created")]
    Window(#[from] slint::PlatformError),
    #[error("the event loop is not running")]
    EventLoop(#[from] slint::EventLoopError),
    #[error("the screenshot failed")]
    Capture(#[from] screenshot::CaptureError),
    #[error("the async runtime could not start")]
    Runtime(#[source] std::io::Error),
    #[error("the application could not start")]
    Start(#[from] StartupError),
    #[error("the local library could not be prepared")]
    LocalLibrary(#[from] LocalLibraryError),
    #[error("the application data directory could not be created")]
    DataDirectory(#[source] std::io::Error),
    #[error("could not dispatch the desktop launch")]
    DesktopInstance(#[from] desktop_instance::InstanceError),
    #[error("the Akaru link is invalid")]
    DeepLink,
    #[error("the default profile could not be prepared")]
    Profile(#[from] ProfileError),
    #[error("the artwork client could not be created")]
    Artwork(#[from] FetchError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteName {
    Home,
    Libraries,
    Library(String),
    Discover,
    Title(String),
    MatchInbox(MatchInboxTab),
    Player,
    SignIn,
    Accounts,
    MyLists(akaru_app::MyListsTab),
    Schedule,
    Downloads(akaru_app::DownloadsTab),
    AutoDownloader(akaru_app::AutoDownloaderTab),
    Extensions(akaru_app::ExtensionsTab),
    Settings(akaru_app::SettingsTab),
    Manga,
    MangaTitle(akaru_app::AniListId),
    Books,
}

pub struct Options {
    pub source: Source,
    pub screenshot: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub keys: Vec<String>,
    pub route: RouteName,
    pub play: Option<PathBuf>,
    pub clip: Option<PathBuf>,
    pub quit_after: Option<Duration>,
    pub scroll_bench: Option<Duration>,
    pub deep_link: Option<akaru_app::DeepLink>,
    pub software: bool,
}

pub struct Session {
    pub runtime: Runtime,
    pub router: Rc<Router>,
    pub shell: Rc<Shell>,
    pub artwork: Rc<ArtworkStore>,
    pub app: Arc<App>,
    _offline_data: Option<tempfile::TempDir>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("akaru-slint: {error}");

            let mut source = std::error::Error::source(&error);

            while let Some(cause) = source {
                eprintln!("  caused by: {cause}");
                source = cause.source();
            }

            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), LaunchError> {
    let options = Options::parse(std::env::args().skip(1))?;

    match options.screenshot.clone() {
        Some(path) => Ok(screenshot::capture(&path, &options)?),
        None => open_window(&options),
    }
}

impl RouteName {
    fn parse(text: &str) -> Result<Self, LaunchError> {
        let (name, argument) = match text.split_once(':') {
            Some((name, argument)) => (name, Some(argument.to_owned())),
            None => (text, None),
        };

        match (name, argument) {
            ("home", None) => Ok(Self::Home),
            ("libraries", None) => Ok(Self::Libraries),
            ("library", argument) => {
                Ok(Self::Library(argument.unwrap_or_else(|| "all".to_owned())))
            }
            ("discover", None) => Ok(Self::Discover),
            ("title", argument) => Ok(Self::Title(
                argument.unwrap_or_else(|| DEFAULT_TITLE.to_owned()),
            )),
            ("match-inbox", None) => Ok(Self::MatchInbox(MatchInboxTab::ToReview)),
            ("match-inbox", Some(tab)) => match tab.as_str() {
                "scans" => Ok(Self::MatchInbox(MatchInboxTab::ScanSummaries)),
                "ignored" => Ok(Self::MatchInbox(MatchInboxTab::Ignored)),
                "hidden" => Ok(Self::MatchInbox(MatchInboxTab::Hidden)),
                _ => Err(LaunchError::UnknownRoute(text.to_owned())),
            },
            ("player", None) => Ok(Self::Player),
            ("sign-in", None) => Ok(Self::SignIn),
            ("accounts", None) => Ok(Self::Accounts),
            ("settings", None) => Ok(Self::Settings(akaru_app::SettingsTab::App)),
            ("settings", Some(tab)) => crate::pages::settings::parse_tab(&tab)
                .map(Self::Settings)
                .ok_or_else(|| LaunchError::UnknownRoute(text.to_owned())),
            ("schedule", None) => Ok(Self::Schedule),
            ("manga", None) => Ok(Self::Manga),
            ("books", None) => Ok(Self::Books),
            ("manga-title", Some(id)) => id
                .parse::<u32>()
                .ok()
                .filter(|id| *id > 0)
                .map(|id| Self::MangaTitle(akaru_app::AniListId::new(id)))
                .ok_or_else(|| LaunchError::UnknownRoute(text.to_owned())),
            ("my-lists", None) => Ok(Self::MyLists(Default::default())),
            ("my-lists", Some(tab)) => match tab.as_str() {
                "manga" => Ok(Self::MyLists(akaru_app::MyListsTab::Manga)),
                "stats" => Ok(Self::MyLists(akaru_app::MyListsTab::Stats)),
                _ => Err(LaunchError::UnknownRoute(text.to_owned())),
            },
            ("downloads", None) => Ok(Self::Downloads(Default::default())),
            ("auto-downloader", None) => Ok(Self::AutoDownloader(Default::default())),
            ("auto-downloader", Some(tab)) => akaru_app::AutoDownloaderTab::parse(&tab)
                .map(Self::AutoDownloader)
                .ok_or_else(|| LaunchError::UnknownRoute(text.to_owned())),
            ("downloads", Some(tab)) => match tab.as_str() {
                "queue" => Ok(Self::Downloads(akaru_app::DownloadsTab::Queue)),
                "saved" => Ok(Self::Downloads(akaru_app::DownloadsTab::Saved)),
                "rules" => Ok(Self::Downloads(akaru_app::DownloadsTab::Rules)),
                _ => Err(LaunchError::UnknownRoute(text.to_owned())),
            },
            ("extensions", None) => Ok(Self::Extensions(Default::default())),
            ("extensions", Some(tab)) => match tab.as_str() {
                "installed" => Ok(Self::Extensions(Default::default())),
                "marketplace" => Ok(Self::Extensions(akaru_app::ExtensionsTab::Marketplace)),
                _ => Err(LaunchError::UnknownRoute(text.to_owned())),
            },
            _ => Err(LaunchError::UnknownRoute(text.to_owned())),
        }
    }

    pub fn page(&self, options: &Options) -> Result<Page, LaunchError> {
        Ok(match self {
            Self::Home => Page::Home,
            Self::Libraries => Page::Libraries,
            Self::Library(id) if options.offline() => Page::library(id),
            Self::Library(id) => Page::FirstLibrary(LibraryId::new(id)),
            Self::Discover => Page::Discover,
            Self::Title(item) if options.offline() => Page::title(synthetic_key(item)),
            Self::Title(item) => Page::ServerTitle(item.clone()),
            Self::MatchInbox(tab) => Page::MatchInbox(*tab),
            Self::SignIn => Page::SignIn,
            Self::Accounts => Page::Accounts,
            Self::Schedule => Page::Schedule,
            Self::MyLists(tab) => Page::MyLists(*tab),
            Self::Downloads(tab) => Page::Downloads(*tab),
            Self::AutoDownloader(tab) => Page::AutoDownloader(*tab),
            Self::Extensions(tab) => Page::Extensions(*tab),
            Self::Settings(tab) => Page::Settings(*tab),
            Self::Manga => Page::Manga,
            Self::MangaTitle(id) => Page::MangaTitle(*id),
            Self::Books => Page::Books,
            Self::Player => Page::Player(PlayRequest::Local(
                options.clip.clone().ok_or(LaunchError::MissingClip)?,
            )),
        })
    }
}

pub fn synthetic_key(item: &str) -> TitleKey {
    TitleKey::Custom {
        source: ExtensionId::new(SYNTHETIC_SOURCE),
        item: CustomItemId::new(item),
    }
}

fn data_directory() -> PathBuf {
    akaru_app::data_directory()
        .unwrap_or_else(|_| std::env::temp_dir().join("akaru"))
        .join("interface")
}

fn ui_runtime() -> Result<Runtime, LaunchError> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(LaunchError::Runtime)
}

async fn prepare_profile(app: &App) -> Result<(), ProfileError> {
    if app.active_profile().is_some() {
        return Ok(());
    }

    let profiles = app.list_profiles().await?;
    let open = match profiles.iter().find(|profile| !profile.pin_required) {
        Some(profile) => profile.clone(),
        None if profiles.is_empty() => app.create_profile(PROFILE_NAME.to_owned(), None).await?,
        None => return Ok(()),
    };

    app.switch_profile(open.id, None).await?;

    Ok(())
}

pub fn start_session(
    ui: &AppWindow,
    options: &Options,
    video: Video,
) -> Result<Session, LaunchError> {
    let runtime = ui_runtime()?;
    let offline = options.offline();
    let offline_data = offline
        .then(tempfile::tempdir)
        .transpose()
        .map_err(LaunchError::DataDirectory)?;
    let directory = offline_data
        .as_ref()
        .map_or_else(data_directory, |dir| dir.path().to_owned());
    let secrets: Arc<dyn akaru_app::SecretStore> = if offline {
        Arc::new(MemorySecretStore::default())
    } else {
        Arc::new(DesktopSecretStore)
    };

    std::fs::create_dir_all(&directory).map_err(LaunchError::DataDirectory)?;

    let app = runtime.block_on(async {
        let app = App::start_with(
            StartConfig {
                database_path: directory.join("accounts.redb"),
                synthetic_catalog: offline,
            },
            secrets,
            StartupOptions {
                data_directory: (!offline).then(|| directory.clone()),
                logging: (!offline).then(Default::default),
                candidates: if offline {
                    offline_candidates()
                } else {
                    Vec::new()
                },
                online_metadata: !offline,
                ..StartupOptions::default()
            },
        )
        .await?;

        prepare_profile(&app).await?;
        if offline {
            let root = offline_library(&directory).map_err(LaunchError::DataDirectory)?;

            app.add_library_root(root).await?;
        }
        if let Some(imported) = app.bridge_import()
            && let Err(error) = &imported.archive
        {
            eprintln!("akaru-slint: {error}");
        }

        Ok::<_, LaunchError>(Arc::new(app))
    })?;

    bind_session(ui, options, video, runtime, app, offline_data)
}

fn offline_candidates() -> Vec<Candidate> {
    [
        (synthetic_key("1"), "Orbit of Ash"),
        (
            TitleKey::AniList(AniListId::new(900_000_001)),
            "Northern Signal",
        ),
        (
            TitleKey::AniList(AniListId::new(900_000_002)),
            "Northern Signal",
        ),
    ]
    .into_iter()
    .map(|(key, name)| Candidate::new(key, name))
    .collect()
}

fn offline_library(directory: &std::path::Path) -> std::io::Result<PathBuf> {
    let root = directory.join("Library");
    let orbit = root.join("Orbit of Ash");
    let review = root.join("Northern Signal");
    let imports = root.join("Unsorted");

    std::fs::create_dir_all(&orbit)?;
    std::fs::create_dir_all(&review)?;
    std::fs::create_dir_all(&imports)?;
    std::fs::write(
        orbit.join("Orbit of Ash - 01 [360p H264].mp4"),
        include_bytes!("../../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4"),
    )?;
    std::fs::write(review.join("Northern Signal - 01 [1080p].mkv"), [])?;
    std::fs::write(review.join("Northern Signal - 02 [1080p].mkv"), [])?;
    std::fs::write(imports.join("Cloudline Archive - 04.mkv"), [])?;

    Ok(root)
}

fn bind_session(
    ui: &AppWindow,
    options: &Options,
    video: Video,
    runtime: Runtime,
    app: Arc<App>,
    offline_data: Option<tempfile::TempDir>,
) -> Result<Session, LaunchError> {
    let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone())?;
    let frames = match &offline_data {
        Some(directory) => Frames::open(directory.path().join("frames")),
        None => Frames::open(loader::cache_directory().join("frames")),
    };

    let storyboards = StoryboardStore::new(
        match &offline_data {
            Some(directory) => directory.path().join("storyboards"),
            None => loader::cache_directory().join("storyboards"),
        },
        storyboard::DEFAULT_BUDGET,
    );
    let cards = Cards::new(artwork.clone(), frames);

    let ctx = Context::new(
        ui,
        app.clone(),
        runtime.handle().clone(),
        cards,
        storyboards,
        options.clip.clone(),
        options.offline(),
    );
    let shell = Shell::new(ui);

    if !options.offline() {
        let _ = app.start_auto_downloader();
    }

    let router = Router::new(ctx, ui, shell.clone(), video);

    Ok(Session {
        runtime,
        router,
        shell,
        artwork,
        app,
        _offline_data: offline_data,
    })
}

fn open_window(options: &Options) -> Result<(), LaunchError> {
    let instance = if options.offline() {
        None
    } else {
        let Some(instance) =
            desktop_instance::Instance::acquire(&data_directory(), options.deep_link.as_ref())?
        else {
            return Ok(());
        };

        Some(instance)
    };

    if options.software {
        window_chrome::backend(
            slint::BackendSelector::new()
                .backend_name("winit".into())
                .renderer_name("software".into()),
        )
        .select()?;

        #[cfg(target_os = "linux")]
        slint::set_xdg_app_id(mpris::desktop_entry())?;

        return run_window(options, instance);
    }

    window_chrome::backend(
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("femtovg".into()),
    )
    .select()?;

    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id(mpris::DESKTOP_ENTRY)?;

    #[cfg(target_os = "linux")]
    if mpris::desktop_entry() != mpris::DESKTOP_ENTRY {
        slint::set_xdg_app_id(mpris::desktop_entry())?;
    }

    run_window(options, instance)
}

fn run_window(
    options: &Options,
    instance: Option<desktop_instance::Instance>,
) -> Result<(), LaunchError> {
    let ui = AppWindow::new()?;

    // The software renderer cannot blur what is behind a panel, so glass falls back to a tint.
    ui.global::<Glass>().set_live(!options.software);

    ui.window().set_size(slint::LogicalSize::new(
        options.width as f32,
        options.height as f32,
    ));

    let session = start_session(&ui, options, Video::Live)?;
    let source = options.source;

    SHELL.with(|slot| *slot.borrow_mut() = Some(session.shell.clone()));
    connect_window_controls(&ui);
    window_chrome::connect(&ui);

    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                deliver(Update::Status(format!("Loading failed: {error}")));
                return;
            }
        };

        runtime.block_on(loader::run(source, deliver));
    });

    let page = match &options.play {
        Some(path) => Page::Player(PlayRequest::Local(path.clone())),
        None => options.route.page(options)?,
    };

    session.router.start(page);

    let _desktop_requests = instance
        .as_ref()
        .map(|instance| instance.listen(&session, &ui, options.deep_link.as_ref()));

    let _bench = options
        .scroll_bench
        .map(|length| bench::ScrollBench::start(&ui, length, session.artwork.clone()))
        .transpose()?;
    let quit_timer = Timer::default();

    if let Some(after) = options.quit_after {
        let router = Rc::downgrade(&session.router);

        quit_timer.start(TimerMode::SingleShot, after, move || {
            if let Some(router) = router.upgrade() {
                match router.host().and_then(|host| host.summary()) {
                    Some(summary) => println!("{summary}"),
                    None => println!("no playback statistics were collected"),
                }
            }

            let _ignored = slint::quit_event_loop();
        });
    }

    ui.run()?;
    drop(quit_timer);
    session.router.shutdown_services();
    session.router.leave();
    session.runtime.block_on(async {
        if tokio::time::timeout(Duration::from_secs(8), session.router.flush_reports())
            .await
            .is_err()
        {
            eprintln!("akaru-slint: timed out waiting for playback progress to be reported");
        }
    });
    SHELL.with(|slot| slot.borrow_mut().take());
    drop(session.router);
    session.runtime.shutdown_timeout(Duration::from_secs(1));
    drop(session.artwork);
    drop(session.app);

    Ok(())
}

fn deliver(update: Update) {
    let _queued = slint::invoke_from_event_loop(move || {
        SHELL.with(|slot| {
            let Some(shell) = slot.borrow().clone() else {
                return;
            };

            match update {
                Update::Catalog(catalog) => shell.install_catalog(catalog),
                Update::Artwork(artwork) => shell.install_artwork(artwork),
                Update::Status(status) => shell.set_status(&status),
            }
        });
    });
}

fn connect_window_controls(ui: &AppWindow) {
    let handle = ui.as_weak();

    ui.on_drag(move || {
        if let Some(ui) = handle.upgrade() {
            ui.window().with_winit_window(|window| {
                let _ignored = window.drag_window();
            });
        }
    });

    let handle = ui.as_weak();

    ui.on_minimize(move || {
        if let Some(ui) = handle.upgrade() {
            ui.window().set_minimized(true);
        }
    });

    let handle = ui.as_weak();

    ui.on_toggle_maximize(move || {
        if let Some(ui) = handle.upgrade() {
            let maximized = !ui.window().is_maximized();

            ui.window().set_maximized(maximized);
            ui.set_is_maximized(maximized);
        }
    });

    ui.on_close_window(|| {
        let _ignored = slint::quit_event_loop();
    });
}

fn value(
    arguments: &mut impl Iterator<Item = String>,
    flag: &'static str,
) -> Result<String, LaunchError> {
    arguments.next().ok_or(LaunchError::MissingValue(flag))
}

impl Options {
    fn offline(&self) -> bool {
        self.source == Source::Offline || self.screenshot.is_some()
    }

    fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Self, LaunchError> {
        let mut options = Self {
            source: Source::AniList,
            screenshot: None,
            width: 1440,
            height: 900,
            keys: Vec::new(),
            route: RouteName::Home,
            play: None,
            clip: None,
            quit_after: None,
            scroll_bench: None,
            deep_link: None,
            software: false,
        };

        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--offline" => options.source = Source::Offline,
                "--software" => options.software = true,
                "--screenshot" => {
                    options.screenshot =
                        Some(PathBuf::from(value(&mut arguments, "--screenshot")?));
                }
                "--size" => {
                    let size = value(&mut arguments, "--size")?;
                    let (width, height) = size
                        .split_once('x')
                        .and_then(|(width, height)| {
                            Some((width.parse().ok()?, height.parse().ok()?))
                        })
                        .ok_or_else(|| LaunchError::InvalidSize(size.clone()))?;

                    options.width = width;
                    options.height = height;
                }
                "--keys" => {
                    options.keys = value(&mut arguments, "--keys")?
                        .split(',')
                        .filter_map(keys::named)
                        .collect();
                }
                "--route" => options.route = RouteName::parse(&value(&mut arguments, "--route")?)?,
                "--play" => {
                    let path = PathBuf::from(value(&mut arguments, "--play")?);

                    options.clip.get_or_insert_with(|| path.clone());
                    options.play = Some(path);
                }
                "--clip" => options.clip = Some(PathBuf::from(value(&mut arguments, "--clip")?)),
                "--quit-after" => {
                    options.quit_after = Some(seconds(value(&mut arguments, "--quit-after")?)?);
                }
                "--scroll-bench" => {
                    options.scroll_bench = Some(seconds(value(&mut arguments, "--scroll-bench")?)?);
                }
                uri if uri
                    .split_once(':')
                    .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("akaru")) =>
                {
                    options.deep_link =
                        Some(akaru_app::DeepLink::parse(uri).map_err(|_| LaunchError::DeepLink)?);
                }
                _ => return Err(LaunchError::UnknownArgument(argument)),
            }
        }

        if options.scroll_bench.is_some()
            && (options.play.is_some() || !matches!(options.route, RouteName::Library(_)))
        {
            return Err(LaunchError::ScrollBenchRoute);
        }

        Ok(options)
    }
}

fn seconds(text: String) -> Result<Duration, LaunchError> {
    text.parse()
        .ok()
        .filter(|seconds: &f64| seconds.is_finite() && *seconds > 0.0)
        .map(Duration::from_secs_f64)
        .ok_or(LaunchError::InvalidSeconds(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, LaunchError> {
        Options::parse(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    #[test]
    fn routes_parse_with_optional_arguments() {
        assert_eq!(RouteName::parse("home").ok(), Some(RouteName::Home));
        assert_eq!(
            RouteName::parse("library:movies").ok(),
            Some(RouteName::Library("movies".to_owned()))
        );
        assert_eq!(
            RouteName::parse("title").ok(),
            Some(RouteName::Title(DEFAULT_TITLE.to_owned()))
        );
        assert_eq!(RouteName::parse("schedule").ok(), Some(RouteName::Schedule));
    }

    #[test]
    fn play_also_supplies_the_demo_clip() -> Result<(), LaunchError> {
        let options = parse(&["--play", "/tmp/clip.mkv", "--quit-after", "5"])?;

        assert_eq!(options.clip, Some(PathBuf::from("/tmp/clip.mkv")));
        assert_eq!(options.quit_after, Some(Duration::from_secs(5)));
        Ok(())
    }

    #[test]
    fn the_player_route_needs_a_clip() -> Result<(), LaunchError> {
        let options = parse(&["--route", "player"])?;

        assert!(matches!(
            options.route.page(&options),
            Err(LaunchError::MissingClip)
        ));
        Ok(())
    }

    #[test]
    fn bad_numbers_are_rejected() {
        assert!(matches!(
            parse(&["--quit-after", "soon"]),
            Err(LaunchError::InvalidSeconds(_))
        ));
        assert!(matches!(
            parse(&["--size", "wide"]),
            Err(LaunchError::InvalidSize(_))
        ));
    }

    #[test]
    fn the_scroll_bench_runs_only_on_a_library() -> Result<(), LaunchError> {
        let options = parse(&["--route", "library", "--scroll-bench", "8"])?;

        assert_eq!(options.scroll_bench, Some(Duration::from_secs(8)));
        assert!(matches!(
            parse(&["--scroll-bench", "8"]),
            Err(LaunchError::ScrollBenchRoute)
        ));
        Ok(())
    }
}
