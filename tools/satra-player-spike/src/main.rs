mod chrome;
mod options;
mod report;

use std::{cell::RefCell, process::ExitCode, rc::Rc, sync::Arc, time::Duration};

use satra_player::{
    ContentKey, MediaSource, PlayerError, PlayerSession, SessionConfig, Thumbnailer,
    display::DisplayMatchSettings,
    profile::AudioOutput,
    thumbnail::{ThumbnailSource, ThumbnailerOptions},
};
use satra_present::{
    DesktopPresenter, DesktopPresenterError, PresentationPath, PresenterPreference,
};
use slint::{ComponentHandle, EventLoopError, PlatformError, Timer, TimerMode};

use crate::{
    chrome::Chrome,
    options::{Options, UsageError},
    report::{ReportError, SpikeReport},
};

slint::include_modules!();

#[derive(Debug, thiserror::Error)]
enum SpikeError {
    #[error(transparent)]
    Usage(#[from] UsageError),
    #[error("the player failed: {0}")]
    Player(#[from] PlayerError),
    #[error("the video presenter failed: {0}")]
    Attach(#[from] DesktopPresenterError),
    #[error("the video presenter stopped: {0}")]
    Presentation(String),
    #[error("the window failed: {0}")]
    Window(#[from] PlatformError),
    #[error("starting playback on the event loop failed: {0}")]
    EventLoop(#[from] EventLoopError),
    #[error("the window closed before playback setup completed")]
    ClosedBeforeSetup,
    #[error("writing the report failed: {0}")]
    Report(#[from] ReportError),
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("satra-player-spike: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), SpikeError> {
    let options = Options::parse(std::env::args_os().skip(1))?;
    let window = PlayerWindow::new()?;

    window.set_series_title(concat!("Satra ", env!("CARGO_PKG_VERSION")).into());
    window.set_subsurface_video(
        cfg!(target_os = "linux") && options.presenter == PresenterPreference::Auto,
    );
    if options.fullscreen {
        window.window().set_fullscreen(true);
    }
    window.show()?;

    let setup = Rc::new(RefCell::new(None));
    let pending = Rc::clone(&setup);
    let player_window = window.clone_strong();
    let playback_options = options.clone();

    let task = slint::spawn_local(async move {
        let playback = Playback::start(&player_window, &playback_options).await;
        let failed = playback.is_err();

        *pending.borrow_mut() = Some(playback);
        if failed {
            let _ = slint::quit_event_loop();
        }
    })?;
    let quit_timer = Timer::default();

    if let Some(seconds) = options.seconds {
        quit_timer.start(
            TimerMode::SingleShot,
            Duration::from_secs_f64(seconds),
            || {
                let _ = slint::quit_event_loop();
            },
        );
    }

    slint::run_event_loop()?;
    task.abort();

    let playback = setup
        .borrow_mut()
        .take()
        .ok_or(SpikeError::ClosedBeforeSetup)??;
    let result = playback.finish(&window, &options);

    drop(playback);
    window.hide()?;
    result
}

struct Playback {
    _chrome: Rc<Chrome>,
    _pin_timer: Timer,
    presenter: Rc<DesktopPresenter>,
    session: Arc<PlayerSession>,
    report: Rc<RefCell<SpikeReport>>,
}

impl Playback {
    async fn start(window: &PlayerWindow, options: &Options) -> Result<Self, SpikeError> {
        let mut profile = satra_player::StartupProfile::render_api();

        if options.silent {
            profile.audio_output = AudioOutput::Null;
        }

        let session = Arc::new(PlayerSession::start(SessionConfig::new(profile))?);

        let presenter =
            Rc::new(DesktopPresenter::attach_component(window, &session, options.presenter).await?);

        window.set_subsurface_video(presenter.path() == PresentationPath::WaylandSubsurface);
        presenter.set_display_settings(DisplayMatchSettings {
            hdr: options.hdr,
            ..DisplayMatchSettings::default()
        });

        let title = options
            .media
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let uri = options.media.display().to_string();

        let media = MediaSource::new(uri.clone())
            .with_title(title.clone())
            .with_markers(options.markers.clone());
        let content = ContentKey::from_file(&options.media)
            .unwrap_or_else(|_| ContentKey::from_identity(&uri));
        let server: Option<Arc<dyn ThumbnailSource>> = None;

        let thumbnailer = Arc::new(Thumbnailer::open(
            MediaSource::new(uri),
            content,
            server,
            ThumbnailerOptions::default(),
        )?);

        window.set_episode_title(title.into());

        let report = Rc::new(RefCell::new(SpikeReport::default()));
        let chrome = Chrome::install(
            window,
            Arc::clone(&session),
            Rc::clone(&presenter),
            thumbnailer,
            Rc::clone(&report),
        );

        {
            let session = Arc::clone(&session);
            let weak = window.as_weak();
            let probe = options.probe_wayland;
            let report = Rc::clone(&report);

            presenter.when_ready(move || {
                report.borrow_mut().mark_load();
                drop(session.load(media));
                if probe && let Some(window) = weak.upgrade() {
                    report.borrow_mut().probe_wayland(window.window());
                }
            });
        }

        let pin_timer = Timer::default();

        if let Some(seconds) = options.seconds {
            let pinned = Rc::clone(&chrome);

            pin_timer.start(
                TimerMode::SingleShot,
                Duration::from_secs_f64((seconds - 1.0).max(0.0)),
                move || {
                    pinned.pin_controls();
                },
            );
        }

        Ok(Self {
            _chrome: chrome,
            _pin_timer: pin_timer,
            presenter,
            session,
            report,
        })
    }

    fn finish(&self, window: &PlayerWindow, options: &Options) -> Result<(), SpikeError> {
        let mut report = self.report.borrow_mut();

        report.finish(&self.session.snapshot(), &self.presenter);
        if let Some(path) = &options.screenshot {
            report.save_screenshot(path, window.window().take_snapshot());
        }
        report.print();
        if let Some(failure) = self.presenter.failure() {
            return Err(SpikeError::Presentation(failure));
        }
        match report.take_failure() {
            Some(failure) => Err(failure.into()),
            None => Ok(()),
        }
    }
}
