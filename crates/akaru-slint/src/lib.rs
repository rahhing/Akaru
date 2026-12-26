mod anilist_login;
mod appearance;
mod artwork;
mod artwork_store;
mod bench;
mod bind;
mod browser;
mod cards;
mod catalog;
mod concealed;
#[cfg_attr(mobile, path = "mobile/instance.rs")]
mod desktop_instance;
mod diff_model;
mod drawing;
mod focus;
mod form;
mod frames;
mod framing;
mod glow;
mod keys;
mod latest;
#[cfg(any(mobile, test))]
mod links;
mod loader;
mod media_controls;
#[cfg(mobile)]
mod mobile;
mod mobile_data;
mod motor;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(not(target_os = "linux"))]
mod native_media;
mod navigation;
mod navigation_look;
mod notifications;
#[cfg(any(mobile, test))]
mod own_folder;
mod pages;
mod picker;
mod picture_queue;
mod playback;
mod playback_failure;
mod power;
mod presence;
mod profiles;
#[cfg_attr(not(any(mobile, test)), expect(dead_code))]
mod reminders;
mod resting;
mod rewatch;
mod roam;
mod router;
mod screenshot;
mod shell;
mod shortcuts;
#[cfg(any(mobile, test))]
mod small_window;
mod smart_backdrop;
mod stream;
mod stream_loading;
mod styles;
mod text;
#[cfg(any(mobile, test))]
mod transfers;
mod wall_clock;
#[cfg_attr(target_os = "android", path = "mobile/window_chrome.rs")]
mod window_chrome;

use std::{path::PathBuf, process::ExitCode, rc::Rc, sync::Arc, time::Duration};

#[cfg(not(mobile))]
use akaru_app::DesktopSecretStore;
#[cfg(mobile)]
use akaru_app::DeviceSecretStore;
use akaru_app::{
    AniListId, App, Candidate, CustomItemId, Device, ExtensionId, LocalLibraryError,
    MemorySecretStore, ProfileError, StartConfig, StartupError, StartupOptions, TitleKey,
};
use akaru_net::FetchError;
use akaru_player::{StoryboardStore, storyboard};
use akaru_ui::*;
#[cfg(not(target_os = "android"))]
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Timer, TimerMode};
use tokio::runtime::Runtime;

use crate::{
    artwork_store::ArtworkStore,
    cards::Cards,
    drawing::Placing,
    frames::Frames,
    loader::Source,
    navigation::{Page, PlayRequest, RouteName},
    pages::Context,
    router::{Router, Video},
    shell::Shell,
};

const SYNTHETIC_SOURCE: &str = "akaru-synthetic";
const PROFILE_NAME: &str = "Default";
#[cfg(not(mobile))]
const RENDERER: &str = if cfg!(feature = "skia") {
    "skia"
} else {
    "femtovg"
};
const SEEK_PICTURES_ROOM: u64 = if cfg!(mobile) {
    256 * 1024 * 1024
} else {
    storyboard::DEFAULT_BUDGET
};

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
        "{0} is not a route; use home, libraries, library[:id], discover, search[:title], title[:index], match-inbox, my-lists, stats, accounts, extensions, player or sign-in"
    )]
    UnknownRoute(String),
    #[error("the player route needs a clip from --play or --clip")]
    MissingClip,
    #[error("{0} is not a number of steps a second")]
    InvalidSteps(String),
    #[error("--scroll-bench without --touch runs on a library route without --play")]
    ScrollBenchRoute,
    #[error("the finger of the scroll benchmark can't move like that")]
    Finger(#[from] bench::FingerError),
    #[error("the scroll benchmark can't open that")]
    Reader(#[from] bench::UnknownReader),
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
    #[cfg(mobile)]
    #[error("the password store could not be opened")]
    Secrets(#[from] akaru_app::SecretError),
    #[cfg(target_os = "android")]
    #[error("the player could not be tied to this device")]
    Player(#[from] akaru_player::PlayerError),
    #[cfg(target_os = "android")]
    #[error("Android's certificates could not be reached")]
    Certificates(#[source] jni::errors::Error),
    #[cfg(all(staged, target_os = "android"))]
    #[error("the arguments could not be read")]
    Arguments(#[from] jni::errors::Error),
    #[cfg(staged)]
    #[error("--stage needs an address such as http://127.0.0.1:4700")]
    Place(#[source] url::ParseError),
    #[cfg(staged)]
    #[error("the made-up services can't be used")]
    Stage(#[from] akaru_net::StageError),
    #[cfg(staged)]
    #[error("the made-up trackers can't be used")]
    Trackers(#[from] akaru_app::TrackingError),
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
    pub scroll_bench: Option<bench::Plan>,
    pub deep_link: Option<akaru_app::DeepLink>,
    pub software: bool,
    pub silent: bool,
    pub touch: bool,
    #[cfg(staged)]
    pub stage: Option<url::Url>,
    #[cfg(staged)]
    pub every_tracker: bool,
    #[cfg(staged)]
    pub frosted: bool,
}

pub struct Session {
    pub runtime: Runtime,
    pub router: Rc<Router>,
    pub shell: Rc<Shell>,
    pub artwork: Rc<ArtworkStore>,
    pub app: Arc<App>,
    _offline_data: Option<tempfile::TempDir>,
}

#[cfg(target_os = "android")]
pub use mobile::launch;

pub fn main() -> ExitCode {
    report(run())
}

fn report(outcome: Result<(), LaunchError>) -> ExitCode {
    match outcome {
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
        system_secrets()?
    };

    #[cfg(mobile)]
    let shared_folder = (!offline).then(mobile::shared_folder).flatten();

    std::fs::create_dir_all(&directory).map_err(LaunchError::DataDirectory)?;
    #[cfg(mobile)]
    if let Some(folder) = &shared_folder {
        std::fs::create_dir_all(folder).map_err(LaunchError::DataDirectory)?;
    }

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
                tmdb_api_key: (!offline)
                    .then(|| {
                        std::env::var("AKARU_TMDB_API_KEY")
                            .ok()
                            .or_else(|| std::env::var("TMDB_API_KEY").ok())
                    })
                    .flatten(),
                device: device(options),
                ..StartupOptions::default()
            },
        )
        .await?;

        prepare_profile(&app).await?;
        #[cfg(staged)]
        if options.every_tracker {
            app.tracking()?.sign_in_to_every_tracker()?;
        }
        if offline {
            let root = offline_library(&directory).map_err(LaunchError::DataDirectory)?;

            app.add_library_root(root).await?;
        }
        #[cfg(mobile)]
        if let Some(folder) = &shared_folder {
            own_folder::keep(&app, folder).await?;
        }
        #[cfg(target_os = "ios")]
        if !offline {
            lighten_backups(&app);
        }
        if let Some(imported) = app.bridge_import()
            && let Err(error) = &imported.archive
        {
            eprintln!("akaru-slint: {error}");
        }

        Ok::<_, LaunchError>(Arc::new(app))
    })?;

    #[cfg(mobile)]
    if let Some(folder) = shared_folder {
        own_folder::keep_in_every_profile(&app, runtime.handle(), folder);
    }

    bind_session(ui, options, video, runtime, app, offline_data)
}

#[cfg(target_os = "ios")]
fn lighten_backups(app: &App) {
    for folder in app.replaceable_folders().into_iter().flatten() {
        if let Err(error) = mobile::keep_out_of_backups(&folder) {
            eprintln!("akaru-slint: {error}");
        }
    }
}

#[cfg(not(mobile))]
fn device(options: &Options) -> Device {
    if options.touch {
        Device::handheld()
    } else {
        Device::default()
    }
}

#[cfg(mobile)]
fn device(_options: &Options) -> Device {
    mobile::device()
}

#[cfg(not(mobile))]
fn system_secrets() -> Result<Arc<dyn akaru_app::SecretStore>, LaunchError> {
    Ok(Arc::new(DesktopSecretStore))
}

#[cfg(mobile)]
fn system_secrets() -> Result<Arc<dyn akaru_app::SecretStore>, LaunchError> {
    Ok(Arc::new(DeviceSecretStore::open()?))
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
    drawing::connect(
        ui,
        match video {
            Video::Live => Placing::Behind,
            _ => Placing::AtOnce,
        },
    );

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
        SEEK_PICTURES_ROOM,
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
        shell.set_discover_app(&app);

        let _ = app.start_auto_downloader();
    }

    let router = Router::new(ctx, ui, shell.clone(), video);

    let session = Session {
        runtime,
        router,
        shell,
        artwork,
        app,
        _offline_data: offline_data,
    };

    resting::connect(ui, &session);
    #[cfg(mobile)]
    mobile::small_window::connect(ui, session.app.device());

    Ok(session)
}

fn open_window(options: &Options) -> Result<(), LaunchError> {
    if options.silent {
        akaru_player::profile::play_silently();
    }
    #[cfg(staged)]
    if let Some(stage) = options.stage.clone() {
        akaru_net::send_everything_to(stage)?;
    }

    #[cfg(staged)]
    if options.frosted {
        pages::player::keep_to_frost();
    }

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

    show_window(options, instance)
}

#[cfg(mobile)]
fn show_window(
    options: &Options,
    instance: Option<desktop_instance::Instance>,
) -> Result<(), LaunchError> {
    mobile::select_backend()?;
    run_window(options, instance)
}

#[cfg(not(mobile))]
fn show_window(
    options: &Options,
    instance: Option<desktop_instance::Instance>,
) -> Result<(), LaunchError> {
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
            .renderer_name(RENDERER.into()),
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

    form::connect(&ui, options.touch);
    #[cfg(target_os = "ios")]
    mobile::allow_more_files();
    #[cfg(mobile)]
    mobile::watch(&ui);
    ui.global::<Glass>().set_live(!options.software);
    ui.global::<Motion>().set_live(true);

    if !cfg!(mobile) {
        ui.window().set_size(slint::LogicalSize::new(
            options.width as f32,
            options.height as f32,
        ));
    }

    let session = start_session(&ui, options, Video::Live)?;

    let frames = Rc::new(bench::Frames::default());

    #[cfg(mobile)]
    mobile::keep_downloads_going(&session.app, session.runtime.handle());
    #[cfg(mobile)]
    mobile::offer_voices(&session.app);

    connect_window_controls(&ui);
    window_chrome::connect(&ui, frames.clone());
    wall_clock::connect(&ui);
    session
        .shell
        .load_discover(session.runtime.handle(), options.source, false);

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
        .as_ref()
        .map(|plan| bench::ScrollBench::start(&ui, plan, frames, session.artwork.clone()));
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

    #[cfg(target_os = "android")]
    mobile::run(&ui)?;
    #[cfg(not(target_os = "android"))]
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
    drop(session.router);
    session.runtime.shutdown_timeout(Duration::from_secs(1));
    drop(session.artwork);
    drop(session.app);

    Ok(())
}

#[cfg(not(target_os = "android"))]
fn connect_drag(ui: &AppWindow) {
    let handle = ui.as_weak();

    ui.on_drag(move || {
        if let Some(ui) = handle.upgrade() {
            ui.window().with_winit_window(|window| {
                let _ignored = window.drag_window();
            });
        }
    });
}

fn connect_window_controls(ui: &AppWindow) {
    #[cfg(not(target_os = "android"))]
    connect_drag(ui);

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

impl Default for Options {
    fn default() -> Self {
        Self {
            source: Source::AniList,
            screenshot: None,
            width: 1440,
            height: 900,
            keys: Vec::new(),
            route: RouteName::Page(Page::Home),
            play: None,
            clip: None,
            quit_after: None,
            scroll_bench: None,
            deep_link: None,
            software: false,
            silent: false,
            touch: form::BUILT_FOR_TOUCH,
            #[cfg(staged)]
            stage: None,
            #[cfg(staged)]
            every_tracker: false,
            #[cfg(staged)]
            frosted: false,
        }
    }
}

impl Options {
    fn offline(&self) -> bool {
        self.source == Source::Offline || self.screenshot.is_some()
    }

    fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Self, LaunchError> {
        let mut options = Self::default();
        let mut plan = bench::Plan::default();
        let mut scrolls_for = None;

        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--offline" => options.source = Source::Offline,
                "--software" => options.software = true,
                "--silent" => options.silent = true,
                #[cfg(staged)]
                "--stage" => {
                    let place = value(&mut arguments, "--stage")?;

                    options.stage = Some(url::Url::parse(&place).map_err(LaunchError::Place)?);
                }
                #[cfg(staged)]
                "--every-tracker" => options.every_tracker = true,
                #[cfg(staged)]
                "--frosted" => options.frosted = true,
                "--touch" => options.touch = true,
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
                    scrolls_for = Some(seconds(value(&mut arguments, "--scroll-bench")?)?);
                }
                "--bench-first" => {
                    plan.first = Some(value(&mut arguments, "--bench-first")?.parse()?);
                }
                "--bench-finger" => {
                    plan.finger = value(&mut arguments, "--bench-finger")?.parse()?;
                }
                "--bench-steps" => {
                    plan.steps_a_second = steps(value(&mut arguments, "--bench-steps")?)?;
                }
                "--bench-style" => {
                    plan.style = Some(value(&mut arguments, "--bench-style")?);
                }
                "--bench-reader" => {
                    plan.reader = Some(value(&mut arguments, "--bench-reader")?.parse()?);
                }
                "--bench-pictures" => {
                    plan.pictures = Some(PathBuf::from(value(&mut arguments, "--bench-pictures")?));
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

        let scrolls_a_library =
            options.play.is_none() && matches!(options.route, RouteName::Library(_));

        if scrolls_for.is_some() && !options.touch && !scrolls_a_library {
            return Err(LaunchError::ScrollBenchRoute);
        }

        options.scroll_bench = scrolls_for.map(|length| bench::Plan { length, ..plan });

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

fn steps(text: String) -> Result<u32, LaunchError> {
    text.parse()
        .ok()
        .filter(|steps: &u32| *steps > 0)
        .ok_or(LaunchError::InvalidSteps(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, LaunchError> {
        Options::parse(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    #[test]
    fn routes_parse_with_optional_arguments() {
        assert_eq!(
            RouteName::parse("home").ok(),
            Some(RouteName::Page(Page::Home))
        );
        assert_eq!(
            RouteName::parse("library:movies").ok(),
            Some(RouteName::Library("movies".to_owned()))
        );
        assert_eq!(
            RouteName::parse("title").ok(),
            Some(RouteName::Title("1".to_owned()))
        );
        assert_eq!(
            RouteName::parse("search:Orbit").ok(),
            Some(RouteName::Page(pages::search::query_page(
                "Orbit",
                akaru_app::SearchScope::All
            )))
        );
        assert_eq!(
            RouteName::parse("schedule").ok(),
            Some(RouteName::Page(Page::Schedule))
        );
    }

    #[test]
    fn sound_is_on_unless_asked_otherwise() -> Result<(), LaunchError> {
        assert!(!parse(&[])?.silent);
        assert!(parse(&["--silent"])?.silent);

        Ok(())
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
    fn the_scroll_bench_without_a_finger_runs_only_on_a_library() -> Result<(), LaunchError> {
        let options = parse(&["--route", "library", "--scroll-bench", "8"])?;

        assert_eq!(
            options.scroll_bench.map(|plan| plan.length),
            Some(Duration::from_secs(8))
        );
        assert!(matches!(
            parse(&["--scroll-bench", "8"]),
            Err(LaunchError::ScrollBenchRoute)
        ));
        Ok(())
    }

    #[test]
    fn a_finger_scrolls_any_page() -> Result<(), LaunchError> {
        let options = parse(&[
            "--touch",
            "--scroll-bench",
            "8",
            "--bench-finger",
            "up down",
            "--bench-steps",
            "120",
            "--bench-style",
            "poster",
            "--bench-reader",
            "novel",
        ])?;
        let plan = options.scroll_bench.expect("the bench was asked for");

        assert_eq!(plan.steps_a_second, 120);
        assert_eq!(plan.style.as_deref(), Some("poster"));
        assert_eq!(plan.reader, Some(bench::Reader::Novel));
        assert!(matches!(
            parse(&["--bench-finger", "wave"]),
            Err(LaunchError::Finger(_))
        ));
        assert!(matches!(
            parse(&["--bench-reader", "newspaper"]),
            Err(LaunchError::Reader(_))
        ));
        assert!(matches!(
            parse(&["--bench-steps", "0"]),
            Err(LaunchError::InvalidSteps(_))
        ));
        Ok(())
    }
}
