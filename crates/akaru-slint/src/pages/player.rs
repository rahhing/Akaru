#[cfg(staged)]
use std::sync::atomic::AtomicBool;
use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt, io,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use akaru_app::{
    BingeCountdown, NextAction, PlaybackPreferences, ResolvedNext, TitleKey, VersionId,
    automatic_skip,
    link::{DriftCorrection, LINK_SCHEME, LinkPlayback, PlaybackSample, RemoteCommand},
    settings,
    streaming::TorrentSession,
};
use akaru_focus::{Flow, Focus, ItemKey, Key, Row, RowId, Target};
use akaru_player::{
    CacheProfile, Completion, PlaybackPhase, PlayerCommand, PlayerError, PlayerEvent,
    PlayerSession, PlayerSnapshot, PreviewFrame, ProtocolStream, SeekMode, SeekTarget,
    SessionConfig, ShaderPreset, SnapshotChanges, StartupProfile, ThumbnailRequest, TrackTarget,
    VideoFit,
    display::DynamicRange,
    keymap::{PlayerAction, PlayerKeymap, VOLUME_STEP},
    markers::{self, SeekSegment as CoreSegment},
    shaders::{BuiltinShaderPreset, OFF, SHADER_PRESETS},
    tracks::{Track, TrackKind},
};
use akaru_present::{
    DesktopPresenter, DesktopPresenterError, FrostRegion, PresentationPath, PresenterPreference,
    VideoFrame,
};
use parking_lot::RwLock;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer,
    TimerMode, VecModel,
};
use tokio::sync::{Notify, oneshot};

use super::{Command, Context, Controller};
use crate::{
    AppWindow, FocusState, Form, Ids, Look, MenuRow, PlayerForm, PlayerStyle, SeekSegment,
    VideoData, VideoFrostRect, VideoMenuKind,
    focus::{self, PageFocus},
    form,
    keys::Pressed,
    playback::{self, Prepared, Remote, Renewal, StreamItem, Timeline},
    playback_failure::Cause,
};

mod about;
mod away;
mod capture;
mod cast;
mod chapters;
mod clock;
mod controls;
mod labels;
mod loud_stop;
mod mpris;
mod pip;
mod presence;
mod previews;
mod recovery;
mod rest;
mod shelf;
#[cfg(mobile)]
mod small_window;
mod sound_and_text;
mod statistics;
mod touch;
mod track_memory;
mod up_next;

use controls::{
    AUDIO, BACK, CANCEL_NEXT, EPISODES, FULLSCREEN, JUMP_BACK, JUMP_FORWARD, NEXT,
    PICTURE_IN_PICTURE, PLAY, PLAY_NEXT, PREVIOUS, SETTINGS, SKIP_MARKER, SUBTITLES, VOLUME,
};
pub(crate) use shelf::Shelf;
use sound_and_text::Tuning;

const SAME_EDGE: f32 = 0.5;
const HIDE_AFTER: Duration = Duration::from_secs(1);
const HIDE_AFTER_TOUCH: Duration = Duration::from_millis(3500);
const REVEAL_DISTANCE: f32 = 15.0;
const FLASH_FOR: Duration = Duration::from_millis(400);
const TICK: Duration = Duration::from_millis(250);
const PREVIEW_TICK: Duration = Duration::from_millis(40);
const SHADERS_ROW: i32 = 5;
const TRACK_MEMORY_ROW: i32 = 6;
const CHAPTERS_ROW: i32 = 7;
const PICTURE_ROW: i32 = 8;
const WARM_UP: Duration = Duration::from_millis(500);
const STILL_SIZE: (u32, u32) = (1920, 1080);
const STILL_WAIT: Duration = Duration::from_secs(10);
const FRAME_WAIT: Duration = Duration::from_secs(10);
const PIP_ROW: i32 = 9;
const CAST_ROW: i32 = 10;
const CAPTURE_ROW: i32 = 11;
const STATISTICS_ROW: i32 = 12;
const SPEED_ROW: i32 = 13;
const JUMP: i32 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Begin {
    Playing,
    Paused,
}

#[derive(Debug, thiserror::Error)]
pub enum PlayerSetupError {
    #[error("the player couldn’t start. Try again")]
    Player(#[from] PlayerError),
    #[error("the player couldn’t show the video. Restart Akaru")]
    Presenter(#[from] DesktopPresenterError),
    #[error("the player couldn’t open torrents. Restart Akaru")]
    TorrentProtocol(#[source] akaru_app::streaming::TorrentError),
}

pub struct PlayerHost {
    session: Arc<PlayerSession>,
    presenter: RefCell<Option<Rc<DesktopPresenter>>>,
    attaching: Cell<bool>,
    attach_error: RefCell<Option<PlayerSetupError>>,
    current: Rc<RefCell<Weak<PlayerController>>>,
    frame: Cell<[f32; 5]>,
    report: RefCell<Report>,
    seeks: Arc<AtomicU8>,
    reads_torrents: Cell<bool>,
    link: OnceCell<Arc<RwLock<Option<LinkPlayback>>>>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Baseline {
    position: Duration,
    video_frames: u64,
    ui_frames: u64,
    dropped: u64,
    decoder_dropped: u64,
    delayed: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    baseline: Option<Baseline>,
    started: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub renderer: Option<String>,
    pub path: PresentationPath,
    pub fallback: Option<String>,
    pub first_frame: Option<Duration>,
    pub compositor_presented: Option<u64>,
    pub compositor_discarded: Option<u64>,
    pub video_frames: u64,
    pub dynamic_range: Option<DynamicRange>,
    pub preferred_hdr_peak: Option<u32>,
    pub hdr_output: bool,
    pub played: Duration,
    pub fps: Option<f64>,
    pub presented: u64,
    pub ui_frames: u64,
    pub dropped: u64,
    pub decoder_dropped: u64,
    pub delayed: u64,
    pub render_failures: u64,
    pub slowest_render: Duration,
    pub hardware_decoder: Option<String>,
}

impl PlayerHost {
    pub fn start(ui: &AppWindow) -> Result<Rc<Self>, PlayerSetupError> {
        Self::with(ui, Self::profile(ui))
    }

    pub fn start_in_software(ui: &AppWindow) -> Result<Rc<Self>, PlayerSetupError> {
        Self::with(ui, Self::profile(ui).decoding_in_software())
    }

    fn profile(ui: &AppWindow) -> StartupProfile {
        let form = ui.global::<Form>();
        let is_tablet = !form.get_phone() || form.get_roomy();

        if cfg!(target_os = "ios") {
            StartupProfile::avfoundation_layer()
        } else if cfg!(target_os = "android") && is_tablet {
            StartupProfile::surface_view().with_subtitles_sized_by_the_film()
        } else if cfg!(target_os = "android") {
            StartupProfile::surface_view()
        } else {
            StartupProfile::render_api()
        }
    }

    pub fn is_stuck(&self) -> bool {
        cfg!(target_os = "android") && self.session.snapshot().phase == PlaybackPhase::Condemned
    }

    pub fn for_a_trailer(ui: &AppWindow) -> Result<Rc<Self>, PlayerSetupError> {
        Self::with(ui, StartupProfile::render_api())
    }

    fn with(ui: &AppWindow, profile: StartupProfile) -> Result<Rc<Self>, PlayerSetupError> {
        let seeks = Arc::new(AtomicU8::new(0));
        #[cfg(mobile)]
        let profile = crate::mobile::with_subtitle_font(profile);
        let profile = StartupProfile {
            cache: cache(ui, CacheProfile::STREAMING),
            output_rest: profile
                .output_rest
                .filter(|_| !ui.global::<Form>().get_touch()),
            ..profile
        };

        let session = Arc::new(PlayerSession::start(config(profile, seeks.clone()))?);

        Ok(Rc::new(Self {
            session,
            presenter: RefCell::default(),
            attaching: Cell::new(false),
            attach_error: RefCell::new(None),
            current: Rc::new(RefCell::new(Weak::new())),
            frame: Cell::default(),
            report: RefCell::new(Report::default()),
            seeks,
            reads_torrents: Cell::new(false),
            link: OnceCell::new(),
        }))
    }

    fn register_torrent(&self, torrent: &TorrentSession) -> Result<(), PlayerSetupError> {
        if !self.reads_torrents.get() {
            torrent
                .register_protocol(&self.session)
                .map_err(PlayerSetupError::TorrentProtocol)?;

            self.reads_torrents.set(true);
        }

        Ok(())
    }

    fn configure_link(
        &self,
        source: Option<&LinkPlayback>,
        runtime: &tokio::runtime::Handle,
    ) -> Result<(), PlayerError> {
        if let Some(slot) = self.link.get() {
            *slot.write() = source.cloned();
        } else if let Some(source) = source {
            let slot = Arc::new(RwLock::new(Some(source.clone())));

            register_link(&self.session, slot.clone(), runtime.clone())?;

            let _ = self.link.set(slot);
        }

        Ok(())
    }

    pub fn link_sample(&self) -> Option<PlaybackSample> {
        let controller = self.current.borrow().upgrade()?;
        let snapshot = controller.session.snapshot();
        let playback = controller.playback.borrow();

        let part = playback.parts.get(controller.part.get())?;

        if snapshot.path.as_deref() != Some(part.source.uri.as_str())
            || !matches!(snapshot.phase, PlaybackPhase::Ready | PlaybackPhase::Ended)
        {
            return None;
        }

        Some(PlaybackSample {
            position_ms: snapshot.position.as_millis() as u64,
            playing: snapshot.phase == PlaybackPhase::Ready
                && (!snapshot.paused || controller.holds_for_navigation.get())
                && !snapshot.buffering,
        })
    }

    pub fn correct_link(&self, correction: DriftCorrection) {
        let snapshot = self.session.snapshot();

        if let Some(position) = correction
            .seek_ms
            .filter(|_| snapshot.seekable && !snapshot.seeking)
        {
            drop(self.session.send(PlayerCommand::Seek {
                target: SeekTarget::Absolute(Duration::from_millis(position)),
                mode: SeekMode::Exact,
            }));
        }
        if (snapshot.speed - correction.rate).abs() > 0.001 {
            drop(self.session.send(PlayerCommand::SetSpeed(correction.rate)));
        }
        if snapshot.paused == correction.playing {
            let _ = self.link_remote(if correction.playing {
                RemoteCommand::Play
            } else {
                RemoteCommand::Pause
            });
        }
    }

    pub fn reset_link_speed(&self) {
        if (self.session.snapshot().speed - 1.0).abs() > 0.001 {
            drop(self.session.send(PlayerCommand::SetSpeed(1.0)));
        }
    }

    pub fn link_remote(&self, command: RemoteCommand) -> Option<Completion<()>> {
        if self.current.borrow().upgrade().is_none()
            || self.session.snapshot().phase != PlaybackPhase::Ready
        {
            return None;
        }

        Some(self.session.send(match command {
            RemoteCommand::Play => PlayerCommand::Play,
            RemoteCommand::Pause => PlayerCommand::Pause,
        }))
    }

    fn attach(self: &Rc<Self>, ui: &AppWindow, preference: PresenterPreference) {
        if self.presenter().is_some() || self.attach_error.borrow().is_some() {
            self.show();
            return;
        }
        if self.attaching.replace(true) {
            return;
        }

        let weak = ui.as_weak();
        let host = self.clone();

        let _task = slint::spawn_local(async move {
            let Some(ui) = weak.upgrade() else {
                return;
            };

            match DesktopPresenter::attach_component(&ui, &host.session, preference).await {
                Ok(presenter) => host.install_presenter(&ui, presenter),
                Err(error) => {
                    *host.attach_error.borrow_mut() = Some(error.into());
                }
            }

            host.attaching.set(false);
            host.show();
        });
    }

    fn presenter(&self) -> Option<Rc<DesktopPresenter>> {
        self.presenter.borrow().clone()
    }

    fn install_presenter(self: &Rc<Self>, ui: &AppWindow, presenter: DesktopPresenter) {
        let dispatch = self.current.clone();

        presenter.set_visible(false);
        presenter.on_frame(move || {
            if let Some(controller) = dispatch.borrow().upgrade() {
                controller.sync();
            }
        });

        let video = ui.global::<VideoData>();
        let weak = ui.as_weak();

        video.set_video_moves(presenter.moves_video());
        video.set_liquid_glass(offers_liquid_glass(&presenter));
        presenter.on_software_frame(move |image| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<VideoData>().set_still(image);
            }
        });

        if !presenter.path().tells_of_frames() {
            self.hear_news();
        }

        self.presenter.replace(Some(Rc::new(presenter)));
        self.place_video(ui);
        self.frost(&video.get_frost_regions());
        self.dim(video.get_film_dim());
    }

    fn follow_stage(self: &Rc<Self>, ui: &AppWindow) {
        let video = ui.global::<VideoData>();
        let window = ui.as_weak();
        let framed = Rc::downgrade(self);
        let lifted = Rc::downgrade(self);
        let frosted = Rc::downgrade(self);
        let dimmed = Rc::downgrade(self);

        video.on_video_frame_changed(move |x, y, width, height, corner| {
            if let (Some(host), Some(ui)) = (framed.upgrade(), window.upgrade()) {
                host.frame.set([x, y, width, height, corner]);
                host.place_video(&ui);
            }
        });
        video.on_subtitles_lifted(move |share| {
            if let Some(host) = lifted.upgrade() {
                drop(
                    host.session
                        .send(PlayerCommand::LiftSubtitles(f64::from(share))),
                );
            }
        });
        video.on_frost_changed(move |regions| {
            if let Some(host) = frosted.upgrade() {
                host.frost(&regions);
            }
        });
        video.on_film_dimmed(move |depth| {
            if let Some(host) = dimmed.upgrade() {
                host.dim(depth);
            }
        });
    }

    fn place_video(&self, ui: &AppWindow) {
        if let Some(presenter) = self.presenter() {
            presenter.set_video_frame(self.framed(ui));
        }
    }

    fn framed(&self, ui: &AppWindow) -> Option<VideoFrame> {
        let scale = ui.window().scale_factor();
        let size = ui.window().size().to_logical(scale);

        framed_video(self.frame.get(), [size.width, size.height], scale)
    }

    fn frost(&self, regions: &ModelRc<VideoFrostRect>) {
        let Some(presenter) = self.presenter() else {
            return;
        };
        let regions: Vec<_> = regions
            .iter()
            .enumerate()
            .filter(|(_, region)| {
                region.width > 0.0 && region.height > 0.0 && region.strength > 0.0
            })
            .map(|(piece, region)| FrostRegion {
                piece,
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
                radius: region.radius,
                scale: region.scale,
                strength: region.strength,
                liquid: region.liquid,
                tint: region.tint,
            })
            .collect();

        presenter.set_frost_regions((!regions.is_empty()).then(|| regions.into()));
    }

    fn dim(&self, depth: f32) {
        if let Some(presenter) = self.presenter() {
            presenter.dim_film(depth);
        }
    }

    fn hear_news(self: &Rc<Self>) {
        let news = Arc::new(Notify::new());
        let bell = Arc::clone(&news);
        let host = Rc::downgrade(self);
        let told = SnapshotChanges::PHASE
            | SnapshotChanges::PAUSE
            | SnapshotChanges::BUFFERING
            | SnapshotChanges::SEEKING
            | SnapshotChanges::TRACKS
            | SnapshotChanges::VIDEO;

        self.session.snapshots().watch(move |changes| {
            if changes.intersects(told) {
                bell.notify_one();
            }
        });

        let _task = slint::spawn_local(async move {
            loop {
                news.notified().await;

                let Some(host) = host.upgrade() else {
                    return;
                };
                let controller = host.current.borrow().upgrade();

                if let Some(controller) = controller.filter(|page| !page.left.get()) {
                    controller.sync();
                }
            }
        });
    }

    fn replace_failed(self: &Rc<Self>, ui: &AppWindow) {
        let Some(presenter) = self
            .presenter()
            .filter(|presenter| presenter.failure().is_some())
        else {
            return;
        };

        match presenter.path() {
            PresentationPath::AndroidSurfaceView => {
                self.presenter.take();
                self.attach(ui, PresenterPreference::OpenGl);
            }
            PresentationPath::AvFoundationLayer | PresentationPath::OpenGlUnderlay => {
                self.draw_with_the_processor(ui);
            }
            _ => {}
        }
    }

    fn draw_with_the_processor(self: &Rc<Self>, ui: &AppWindow) {
        match DesktopPresenter::attach_software(ui, &self.session) {
            Ok(software) => {
                self.install_presenter(ui, software);
                self.show();
            }
            Err(error) => {
                self.presenter.take();
                *self.attach_error.borrow_mut() = Some(error.into());
            }
        }
    }

    fn show(&self) {
        let Some(controller) = self
            .current
            .borrow()
            .upgrade()
            .filter(|page| !page.left.get())
        else {
            return;
        };
        let Some(ui) = controller.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        if let Some(error) = &*self.attach_error.borrow() {
            data.set_status(crate::text::explain(&error).into());
            return;
        }

        let Some(presenter) = self.presenter() else {
            return;
        };

        data.set_subsurface(presenter.path().lies_below_window());
        data.set_square_video(!presenter.path().rounds_corners());
        presenter.set_visible(true);

        let weak = Rc::downgrade(&controller);

        presenter.when_ready(move || {
            if let Some(controller) = weak.upgrade().filter(|page| !page.left.get())
                && !controller.reopen()
            {
                controller.load_part(controller.part.get());
            }
        });
    }

    fn redraws_with_video(&self) -> bool {
        self.presenter()
            .is_some_and(|presenter| presenter.path() == PresentationPath::OpenGlUnderlay)
    }

    fn tell_frame_rate(&self, snapshot: &PlayerSnapshot) {
        if let Some(presenter) = self.presenter() {
            presenter.set_frame_rate(snapshot.shown_frame_rate());
        }
    }

    fn mark_baseline(&self, snapshot: &PlayerSnapshot) {
        let mut report = self.report.borrow_mut();

        if report.baseline.is_some()
            || snapshot.phase != PlaybackPhase::Ready
            || snapshot.paused
            || snapshot.position < WARM_UP
        {
            return;
        }

        let Some(presenter) = self.presenter() else {
            return;
        };
        let statistics = presenter.statistics();

        report.baseline = Some(Baseline {
            position: snapshot.position,
            video_frames: statistics.video_frames,
            ui_frames: statistics.ui_frames,
            dropped: snapshot.statistics.dropped_frames,
            decoder_dropped: snapshot.statistics.decoder_dropped_frames,
            delayed: snapshot.statistics.delayed_frames,
        });
    }

    pub fn summary(&self) -> Option<Summary> {
        let report = self.report.borrow();
        let baseline = report.baseline?;
        let snapshot = self.session.snapshot();
        let presenter = self.presenter()?;
        let statistics = presenter.statistics();
        #[cfg(target_os = "linux")]
        let (feedback, fallback) = (
            presenter.wayland_feedback(),
            presenter.fallback().map(ToString::to_string),
        );
        #[cfg(target_os = "linux")]
        let (preferred_hdr_peak, hdr_output) = match &*presenter {
            DesktopPresenter::Wayland(presenter) => {
                (presenter.preferred_hdr_peak(), presenter.hdr_output())
            }
            DesktopPresenter::OpenGl { .. } | DesktopPresenter::Software(_) => (None, false),
        };
        #[cfg(not(target_os = "linux"))]
        let (preferred_hdr_peak, hdr_output, fallback) = (None, false, None);

        Some(Summary {
            renderer: presenter.renderer_name(),
            path: presenter.path(),
            fallback,
            first_frame: presenter
                .first_video_frame()
                .zip(report.started)
                .and_then(|(frame, start)| frame.checked_duration_since(start)),
            #[cfg(target_os = "linux")]
            compositor_presented: feedback.map(|feedback| feedback.presented),
            #[cfg(not(target_os = "linux"))]
            compositor_presented: None,
            #[cfg(target_os = "linux")]
            compositor_discarded: feedback.map(|feedback| feedback.discarded),
            #[cfg(not(target_os = "linux"))]
            compositor_discarded: None,
            video_frames: statistics.video_frames,
            dynamic_range: snapshot.video.as_ref().map(|video| video.dynamic_range),
            preferred_hdr_peak,
            hdr_output,
            played: snapshot.position.saturating_sub(baseline.position),
            fps: snapshot.statistics.container_fps,
            presented: statistics
                .video_frames
                .saturating_sub(baseline.video_frames),
            ui_frames: statistics.ui_frames.saturating_sub(baseline.ui_frames),
            dropped: snapshot
                .statistics
                .dropped_frames
                .saturating_sub(baseline.dropped),
            decoder_dropped: snapshot
                .statistics
                .decoder_dropped_frames
                .saturating_sub(baseline.decoder_dropped),
            delayed: snapshot
                .statistics
                .delayed_frames
                .saturating_sub(baseline.delayed),
            render_failures: statistics.render_failures,
            slowest_render: statistics.slowest_render,
            hardware_decoder: snapshot.hardware_decoder.clone(),
        })
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let expected = self
            .fps
            .map(|fps| (self.played.as_secs_f64() * fps).round() as u64);

        writeln!(formatter, "presenter: {:?}", self.path)?;
        if let Some(reason) = &self.fallback {
            writeln!(formatter, "presenter fallback: {reason}")?;
        }
        if let Some(first_frame) = self.first_frame {
            writeln!(
                formatter,
                "first frame: {:.1} ms",
                first_frame.as_secs_f64() * 1000.0
            )?;
        }
        writeln!(formatter, "video frames submitted: {}", self.video_frames)?;
        if let (Some(presented), Some(discarded)) =
            (self.compositor_presented, self.compositor_discarded)
        {
            writeln!(
                formatter,
                "compositor presented: {presented}, discarded: {discarded}"
            )?;
        }
        writeln!(
            formatter,
            "source range: {:?}, preferred HDR peak: {:?}, HDR output: {}",
            self.dynamic_range, self.preferred_hdr_peak, self.hdr_output
        )?;
        writeln!(
            formatter,
            "renderer: {}",
            self.renderer.as_deref().unwrap_or("unknown")
        )?;
        writeln!(
            formatter,
            "decoder: {}",
            self.hardware_decoder.as_deref().unwrap_or("software")
        )?;
        writeln!(
            formatter,
            "played after warm-up: {:.2} s at {} fps",
            self.played.as_secs_f64(),
            self.fps
                .map_or("unknown".to_owned(), |fps| format!("{fps:.3}"))
        )?;
        writeln!(
            formatter,
            "video frames presented: {} of {} expected",
            self.presented,
            expected.map_or("unknown".to_owned(), |expected| expected.to_string())
        )?;
        writeln!(formatter, "interface frames: {}", self.ui_frames)?;
        writeln!(
            formatter,
            "dropped: output {}, decoder {}, delayed {}",
            self.dropped, self.decoder_dropped, self.delayed
        )?;
        write!(
            formatter,
            "render failures: {}, slowest render: {:.2} ms",
            self.render_failures,
            self.slowest_render.as_secs_f64() * 1000.0
        )
    }
}

pub enum Surface {
    Live(Rc<PlayerHost>),
    Still,
    #[cfg(test)]
    Headless,
}

#[derive(Default)]
struct Chrome {
    anchor: (f32, f32),
    pointer: (f32, f32),
    visible: bool,
    segments: Option<Arc<[CoreSegment]>>,
    spans: Vec<chapters::Span>,
    chapter_targets: Vec<Duration>,
    previewed_part: Option<usize>,
    still_request: Option<Rc<()>>,
}

struct PlaybackShaders {
    preset: &'static BuiltinShaderPreset,
    last_enabled: &'static BuiltinShaderPreset,
    chain: Option<ShaderPreset>,
    applied: bool,
}

impl Default for PlaybackShaders {
    fn default() -> Self {
        Self {
            preset: &OFF,
            last_enabled: &SHADER_PRESETS[1],
            chain: None,
            applied: false,
        }
    }
}

#[derive(Clone, Copy)]
struct WindowMode {
    fullscreen: bool,
    maximized: bool,
}

impl WindowMode {
    fn capture(ui: &AppWindow) -> Self {
        Self {
            fullscreen: form::fills_screen(ui),
            maximized: ui.window().is_maximized(),
        }
    }

    fn restore(self, ui: &AppWindow) {
        let window = ui.window();

        if form::fills_screen(ui) != self.fullscreen {
            form::fill_screen(ui, self.fullscreen);
        }
        if window.is_maximized() != self.maximized {
            window.set_maximized(self.maximized);
        }
        ui.global::<VideoData>().set_fullscreen(self.fullscreen);
        ui.set_is_maximized(self.maximized);
    }
}

pub struct PlayerController {
    entry_mode: WindowMode,
    ctx: Rc<Context>,
    me: Weak<Self>,
    focus: RefCell<PageFocus>,
    controls_row: RowId,
    menu_row: RowId,
    audio_row: RowId,
    subtitles_row: RowId,
    tuning_row: RowId,
    seasons_row: RowId,
    episodes_row: RowId,
    pause_screen: bool,
    rest: RefCell<rest::Rest>,
    loud_stop: RefCell<loud_stop::LoudStop>,
    shown_controls: Cell<controls::Shown>,
    shown_tracks: RefCell<Option<Arc<[Track]>>>,
    audio_targets: RefCell<Vec<TrackTarget>>,
    subtitle_targets: RefCell<Vec<TrackTarget>>,
    track_column: Cell<TrackKind>,
    shelf: shelf::State,
    touch: touch::State,
    cast: cast::Cast,
    about: about::About,
    session: Arc<PlayerSession>,
    host: Option<Rc<PlayerHost>>,
    previews: RefCell<Option<previews::Previews>>,
    playback: RefCell<Prepared>,
    binge: RefCell<Binge>,
    preferences: Cell<PlaybackPreferences>,
    settings_busy: Cell<bool>,
    part: Cell<usize>,
    timeline: RefCell<Option<Timeline>>,
    seeks: Arc<AtomicU8>,
    selected: Cell<bool>,
    failure_shown: Cell<bool>,
    gave_up: Cell<bool>,
    recovery: RefCell<recovery::Recovery>,
    holds_for_navigation: Cell<bool>,
    previous_entry: Cell<Option<i64>>,
    track_memory: RefCell<track_memory::Memory>,
    left: Cell<bool>,
    away: away::Away,
    keymap: PlayerKeymap,
    chrome: RefCell<Chrome>,
    menu: Cell<VideoMenuKind>,
    shaders: RefCell<PlaybackShaders>,
    hide_timer: Timer,
    flash_timer: Timer,
    tick_timer: Timer,
    begun: Cell<(Option<Duration>, Begin)>,
    preview_timer: Timer,
    now_playing: RefCell<mpris::NowPlaying>,
    presence_artwork: RefCell<Option<(akaru_app::TitleKey, Option<String>)>>,
    tuning: RefCell<Option<tokio::task::AbortHandle>>,
    pip: RefCell<Option<pip::Pip>>,
    #[cfg(target_os = "macos")]
    pip_restored: Cell<bool>,
    #[cfg(mobile)]
    small_window: small_window::State,
}

enum NextItem {
    Server(Box<(ResolvedNext, Prepared)>),
    Stream(Box<StreamItem>),
}

impl NextItem {
    fn choose_source(&self) -> bool {
        matches!(self, Self::Stream(item) if item.requires_choice())
    }
}

#[derive(Default)]
struct Binge {
    ticket: Rc<()>,
    card: Option<up_next::Card>,
    art_task: Option<tokio::task::AbortHandle>,
    countdown: BingeCountdown,
    ready: Option<NextItem>,
    task: Option<tokio::task::AbortHandle>,
    queried: bool,
    play_when_ready: bool,
    offered: bool,
    last_auto_skip: Option<Duration>,
}

const LIVE_EDGE: Duration = Duration::from_secs(10);

fn publish_kind(data: &VideoData<'_>, prepared: &Prepared) {
    let live = prepared.is_live();

    data.set_live(live);
    data.set_trailer(prepared.trailer.is_some());
    data.set_can_seek(!live);

    let stream_next = prepared
        .streaming
        .as_ref()
        .is_some_and(|stream| stream.item.next_card().is_some());

    data.set_can_advance(prepared.live.is_some() || prepared.remote.is_some() || stream_next);
}

fn action_row(key: i32, label: &str) -> MenuRow {
    MenuRow {
        key,
        label: label.into(),
        detail: SharedString::new(),
        selected: false,
        heading: false,
    }
}

fn live_time_text(snapshot: &PlayerSnapshot) -> String {
    let behind = snapshot
        .duration
        .filter(|_| snapshot.seekable)
        .map_or(Duration::ZERO, |duration| {
            duration.saturating_sub(snapshot.position)
        });

    if behind < LIVE_EDGE {
        "Live".to_owned()
    } else {
        format!("Live · {} behind", format_time(behind))
    }
}

fn apply_preview(data: &VideoData<'_>, update: previews::PreviewUpdate) {
    match update {
        previews::PreviewUpdate::Unchanged => {}
        previews::PreviewUpdate::Clear => {
            data.set_preview_image(Image::default());
            data.set_thumbnails_ready(false);
        }
        previews::PreviewUpdate::Loading => {
            data.set_preview_image(Image::default());
            data.set_thumbnails_ready(true);
        }
        previews::PreviewUpdate::Frame(frame) => {
            show_preview(data, &frame);
            data.set_thumbnails_ready(true);
        }
    }
}

#[cfg(staged)]
static KEEPS_TO_FROST: AtomicBool = AtomicBool::new(false);

#[cfg(staged)]
pub(crate) fn keep_to_frost() {
    KEEPS_TO_FROST.store(true, Ordering::Relaxed);
}

fn offers_liquid_glass(presenter: &DesktopPresenter) -> bool {
    #[cfg(staged)]
    if KEEPS_TO_FROST.load(Ordering::Relaxed) {
        return false;
    }

    presenter.offers_liquid_glass()
}

fn picture(frame: &PreviewFrame) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &frame.image.pixels,
        frame.image.width,
        frame.image.height,
    ))
}

fn show_preview(data: &VideoData<'_>, frame: &PreviewFrame) {
    data.set_preview_ratio(frame.image.width as f32 / frame.image.height.max(1) as f32);
    data.set_preview_image(picture(frame));
}

fn film_ratio(snapshot: &PlayerSnapshot) -> Option<f32> {
    let video = snapshot.video.as_ref()?;
    let (width, height) = (video.display_width as f32, video.display_height as f32);

    if width == 0.0 || height == 0.0 {
        return None;
    }

    let lies = snapshot
        .selected_track(TrackKind::Video)
        .is_some_and(|track| track.rotation % 180 == 90);

    Some(if lies { height / width } else { width / height })
}

pub fn format_time(time: Duration) -> String {
    let total = time.as_secs();
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn framed_video(
    [x, y, width, height, corner]: [f32; 5],
    window: [f32; 2],
    scale: f32,
) -> Option<VideoFrame> {
    let fills_window = x <= SAME_EDGE
        && y <= SAME_EDGE
        && x + width >= window[0] - SAME_EDGE
        && y + height >= window[1] - SAME_EDGE;

    if fills_window || width <= 0.0 || height <= 0.0 {
        return None;
    }

    Some(VideoFrame {
        x: x * scale,
        y: y * scale,
        width: width * scale,
        height: height * scale,
        radius: corner * scale,
    })
}

fn config(profile: StartupProfile, seeks: Arc<AtomicU8>) -> SessionConfig {
    SessionConfig::new(profile).with_listener(Arc::new(move |event: &PlayerEvent| match event {
        PlayerEvent::Seeked => seeks.store(1, Ordering::Relaxed),
        PlayerEvent::PlaybackRestarted => {
            let _ = seeks.compare_exchange(1, 2, Ordering::Relaxed, Ordering::Relaxed);
        }
        _ => {}
    }))
}

fn cache(ui: &AppWindow, on_a_desk: CacheProfile) -> CacheProfile {
    if ui.global::<Form>().get_touch() {
        CacheProfile::IN_BURSTS
    } else {
        on_a_desk
    }
}

fn register_link(
    player: &PlayerSession,
    slot: Arc<RwLock<Option<LinkPlayback>>>,
    runtime: tokio::runtime::Handle,
) -> Result<(), PlayerError> {
    player.register_stream_protocol(LINK_SCHEME, move |uri| {
        let source = slot
            .read()
            .as_ref()
            .filter(|source| source.uri() == uri)
            .cloned()
            .ok_or(io::ErrorKind::NotFound)?;
        let size = i64::try_from(source.file.size).map_err(io::Error::other)?;
        let (reader, cancel) = source.reader(runtime.clone());

        Ok(ProtocolStream::new(reader, size).with_cancel(move || cancel.cancel()))
    })
}

impl PlayerController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        playback: Prepared,
        surface: Surface,
    ) -> Result<Rc<Self>, PlayerSetupError> {
        let ids = ui.global::<Ids>();
        let seeks = match &surface {
            Surface::Live(host) => host.seeks.clone(),
            _ => Arc::new(AtomicU8::new(0)),
        };
        let reporting = !matches!(surface, Surface::Still);
        let preferences = ctx.app.playback_preferences().unwrap_or_default();
        let look = ctx
            .app
            .settings()
            .map(|settings| settings.player)
            .unwrap_or_default();
        let (session, host) = match surface {
            Surface::Live(host) => (host.session.clone(), Some(host)),
            #[cfg(test)]
            Surface::Headless => {
                let profile = StartupProfile {
                    cache: cache(ui, CacheProfile::MINIMAL),
                    ..StartupProfile::headless()
                };

                (
                    Arc::new(PlayerSession::start(config(profile, seeks.clone()))?),
                    None,
                )
            }
            Surface::Still => {
                let mut profile = StartupProfile::headless();

                profile.start_paused = true;

                (
                    Arc::new(PlayerSession::start(config(profile, seeks.clone()))?),
                    None,
                )
            }
        };

        if let Some((torrent, _)) = playback
            .streaming
            .as_ref()
            .and_then(|streaming| streaming.torrent.as_ref())
        {
            if let Some(host) = &host {
                host.register_torrent(torrent)?;
            } else {
                torrent
                    .register_protocol(&session)
                    .map_err(PlayerSetupError::TorrentProtocol)?;
            }
        }

        if let Some(host) = &host {
            host.configure_link(playback.link.as_deref(), &ctx.runtime)?;
        } else if let Some(source) = playback.link.as_deref() {
            register_link(
                &session,
                Arc::new(RwLock::new(Some(source.clone()))),
                ctx.runtime.clone(),
            )?;
        }

        let previous_entry = session.snapshot().playlist_entry_id;
        let timeline = reporting.then(|| Timeline::new(ctx, &playback)).flatten();
        let part = playback.initial_part;

        labels::publish_titles(&ui.global::<VideoData>(), &playback);

        let controller = Rc::new_cyclic(|me: &Weak<Self>| Self {
            entry_mode: WindowMode::capture(ui),
            ctx: ctx.clone(),
            me: me.clone(),
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_player()))),
            controls_row: focus::row(ids.get_player_controls_row()),
            menu_row: focus::row(ids.get_player_menu_row()),
            audio_row: focus::row(ids.get_player_audio_row()),
            subtitles_row: focus::row(ids.get_player_subtitles_row()),
            tuning_row: focus::row(ids.get_player_tuning_row()),
            seasons_row: focus::row(ids.get_player_seasons_row()),
            episodes_row: focus::row(ids.get_player_episodes_row()),
            pause_screen: look.pause_screen,
            rest: RefCell::default(),
            loud_stop: RefCell::default(),
            shown_controls: Cell::default(),
            shown_tracks: RefCell::default(),
            audio_targets: RefCell::default(),
            subtitle_targets: RefCell::default(),
            track_column: Cell::new(TrackKind::Audio),
            shelf: shelf::State::default(),
            touch: touch::State::default(),
            cast: cast::Cast::default(),
            about: about::About::default(),
            session,
            host,
            previews: RefCell::new(None),
            playback: RefCell::new(playback),
            binge: RefCell::new(Binge::default()),
            preferences: Cell::new(preferences),
            settings_busy: Cell::new(false),
            part: Cell::new(part),
            timeline: RefCell::new(timeline),
            seeks,
            selected: Cell::new(false),
            failure_shown: Cell::new(false),
            gave_up: Cell::new(false),
            recovery: RefCell::default(),
            holds_for_navigation: Cell::new(false),
            previous_entry: Cell::new(previous_entry),
            track_memory: RefCell::default(),
            left: Cell::new(false),
            away: away::Away::default(),
            keymap: PlayerKeymap::with_bindings(crate::shortcuts::player_bindings(
                &ctx.app
                    .settings()
                    .map(|settings| settings.shortcuts)
                    .unwrap_or_default(),
            )),
            chrome: RefCell::new(Chrome {
                visible: true,
                ..Chrome::default()
            }),
            menu: Cell::new(VideoMenuKind::None),
            shaders: RefCell::new(PlaybackShaders::default()),
            hide_timer: Timer::default(),
            flash_timer: Timer::default(),
            tick_timer: Timer::default(),
            begun: Cell::new((None, Begin::Playing)),
            preview_timer: Timer::default(),
            now_playing: RefCell::default(),
            presence_artwork: RefCell::default(),
            tuning: RefCell::default(),
            pip: RefCell::default(),
            #[cfg(target_os = "macos")]
            pip_restored: Cell::new(false),
            #[cfg(mobile)]
            small_window: small_window::State::default(),
        });
        let data = ui.global::<VideoData>();

        data.set_style(match look.style {
            settings::PlayerStyle::Match => match ui.global::<Look>().get_player_form() {
                PlayerForm::Islands => PlayerStyle::Islands,
                PlayerForm::Floating => PlayerStyle::Floating,
                PlayerForm::Type => PlayerStyle::BigType,
            },
            settings::PlayerStyle::Islands => PlayerStyle::Islands,
            settings::PlayerStyle::Floating => PlayerStyle::Floating,
            settings::PlayerStyle::BigType => PlayerStyle::BigType,
        });
        data.set_resting(false);
        data.set_story(SharedString::new());
        data.set_episodes_open(false);
        data.set_episodes(ModelRc::default());
        data.set_seasons(ModelRc::default());
        data.set_current_episode(-1);
        data.set_jump_count(0);
        data.set_controls_visible(true);
        data.set_flash_visible(false);
        data.set_menu(VideoMenuKind::None);
        data.set_fullscreen(controller.entry_mode.fullscreen);
        data.set_thumbnails_ready(false);
        data.set_still(Image::default());
        data.set_status("Loading…".into());
        data.set_subsurface(false);
        data.set_facts_open(false);
        data.set_cast_open(false);
        up_next::clear(&data);
        controller.forget_title(&data);
        data.set_related(ModelRc::default());
        data.set_pip_active(false);
        data.set_compact(false);

        publish_kind(&data, &controller.playback.borrow());
        controller.sync_preferences(&data);
        data.set_toast(SharedString::new());
        data.set_progress(0.0);
        data.set_buffered(0.0);
        data.set_time_text("00:00 / 00:00".into());
        controller.restore_shader();
        controller.restore_fit();
        controller.send(PlayerCommand::SetSubtitleScale(
            f64::from(look.subtitle_scale_percent) / 100.0,
        ));
        controller.connect(ui);
        controller.rebuild(false);

        if let Some(host) = &controller.host {
            *host.current.borrow_mut() = Rc::downgrade(&controller);
            *host.report.borrow_mut() = Report::default();
            host.follow_stage(ui);

            let preference = if preferences.force_opengl {
                PresenterPreference::OpenGl
            } else {
                PresenterPreference::Auto
            };

            if controller.playback.borrow().trailer.is_some() {
                let software = DesktopPresenter::attach_software(ui, &host.session)?;

                host.install_presenter(ui, software);
                host.show();
            } else {
                host.attach(ui, preference);
            }
        } else {
            controller.load_part_at(part, None, Begin::Playing);
        }

        controller.start_ticking();
        controller.restart_hide_timer();
        controller.follow_device();
        #[cfg(mobile)]
        controller.follow_small_window();

        Ok(controller)
    }

    fn load_part(&self, index: usize) {
        self.load_part_at(index, None, self.begin_in_sight(Begin::Playing));
    }

    fn begin_in_sight(&self, begin: Begin) -> Begin {
        if self.ctx.app.device().condition().is_watched() {
            begin
        } else {
            Begin::Paused
        }
    }

    fn load_part_at(&self, index: usize, position: Option<Duration>, begin: Begin) {
        if self.failure_shown.get() {
            self.ctx.failure.clear(&self.ctx);
        }
        self.previous_entry
            .set(self.session.snapshot().playlist_entry_id);
        self.failure_shown.set(false);
        self.begun.set((position, begin));
        self.recovery.borrow_mut().loads();

        let playback = self.playback.borrow();
        let mut media = playback.parts[index].source.clone();

        if let Some(position) = position {
            media = media.starting_at(position);
        }
        if self.host.is_some() || begin == Begin::Paused {
            let pause = if begin == Begin::Paused { "yes" } else { "no" };

            media
                .file_options
                .push(("pause".to_owned(), pause.to_owned()));
        }

        let previews = previews::Previews::open(
            &self.ctx.storyboards,
            &self.ctx.runtime,
            &playback,
            index,
            &playback.parts[index].source,
            self.host.is_none(),
            form::is_touched(&self.ctx.ui),
        );

        if self.ctx.app.device().condition().spares_power()
            && let Some(previews) = &previews
        {
            previews.show_only_what_is_asked_for();
        }

        self.part.set(index);
        self.selected.set(false);
        self.binge.borrow_mut().last_auto_skip = None;
        self.seeks.store(0, Ordering::Relaxed);
        self.previews.replace(previews);
        self.chrome.borrow_mut().still_request = None;
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            apply_preview(&data, previews::PreviewUpdate::Clear);
            if self.host.is_none() {
                data.set_still(Image::default());
            }
            data.set_preview_time(SharedString::new());
            data.set_preview_chapter(SharedString::new());
        }

        if let Some(host) = &self.host {
            host.report
                .borrow_mut()
                .started
                .get_or_insert_with(Instant::now);
        }

        self.now_playing.borrow_mut().loading(
            self.session.snapshot().playlist_entry_id,
            position.is_some(),
        );

        if playback.remote.is_none() {
            for subtitle in &mut media.external_subtitles {
                subtitle.shown = false;
            }
        }
        media = media.with_tracks(self.recall_tracks(&playback));
        self.apply_shader(false);
        drop(self.session.load(media));
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<VideoData>();
        let with = |action: fn(&Self)| {
            let weak = Rc::downgrade(self);

            move || {
                if let Some(controller) = weak.upgrade() {
                    action(&controller);
                }
            }
        };

        self.connect_touch(ui);
        data.on_back(with(|controller| controller.control(BACK)));
        data.on_toggle_pause(with(|controller| {
            controller.apply(PlayerAction::TogglePause)
        }));
        data.on_pause(with(|controller| controller.send(PlayerCommand::Pause)));
        data.on_toggle_mute(with(|controller| {
            controller.apply(PlayerAction::ToggleMute)
        }));
        data.on_toggle_fullscreen(with(|controller| {
            controller.apply(PlayerAction::ToggleFullscreen)
        }));
        data.on_toggle_pip(with(|controller| {
            controller.apply(PlayerAction::TogglePictureInPicture)
        }));
        data.on_skip_marker(with(|controller| {
            controller.send(PlayerCommand::SkipMarker)
        }));

        data.on_play_next(with(Self::play_next));
        data.on_play_previous(with(|controller| {
            controller.apply(PlayerAction::PreviousEpisode);
        }));
        data.on_toggle_episodes(with(Self::toggle_episodes));
        data.on_look_further(with(Self::look_further));
        data.on_cancel_next(with(Self::cancel_next));

        let weak = Rc::downgrade(self);

        data.on_set_volume(move |volume| {
            if let Some(controller) = weak.upgrade() {
                controller.send(PlayerCommand::SetVolume(f64::from(volume)));
            }
        });

        let numbered = |action: fn(&Self, i32)| {
            let weak = Rc::downgrade(self);

            move |value| {
                if let Some(controller) = weak.upgrade() {
                    action(&controller, value);
                }
            }
        };

        data.on_pick_audio(numbered(|controller, row| {
            controller.pick_track(TrackKind::Audio, row);
        }));
        data.on_pick_subtitle(numbered(|controller, row| {
            controller.pick_track(TrackKind::Subtitle, row);
        }));
        data.on_change_subtitle_size(numbered(|controller, steps| {
            controller.tune(Tuning::SubtitleSize, steps);
        }));
        data.on_change_subtitle_delay(numbered(|controller, steps| {
            controller.tune(Tuning::SubtitleDelay, steps);
        }));
        data.on_change_audio_delay(numbered(|controller, steps| {
            controller.tune(Tuning::AudioDelay, steps);
        }));
        data.on_jump(numbered(Self::jump));
        data.on_choose_season(numbered(Self::choose_season));
        data.on_open_related(numbered(Self::open_related));
        data.on_play_chapter(numbered(Self::play_chapter));

        let weak = Rc::downgrade(self);

        data.on_chapters_seen(move |first, count| {
            if let Some(controller) = weak.upgrade() {
                controller.see_chapters(first, count);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_save_episode(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.save_episode(&key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_play_episode(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.play_episode(&key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_nudge_volume(move |change| {
            if let Some(controller) = weak.upgrade() {
                controller.nudge_volume(f64::from(change), false);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_seek_to(move |fraction| {
            if let Some(controller) = weak.upgrade() {
                controller.send(PlayerCommand::Seek {
                    target: SeekTarget::Percent(f64::from(fraction) * 100.0),
                    mode: SeekMode::Exact,
                });
            }
        });

        let weak = Rc::downgrade(self);

        data.on_hover_at(move |fraction| {
            if let Some(controller) = weak.upgrade() {
                controller.hover(fraction);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_hover_ended(move || {
            if let Some(controller) = weak.upgrade() {
                controller.hover_ended();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_menu(move |kind| {
            if let Some(controller) = weak.upgrade() {
                controller.open_menu(kind);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_pick(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.pick(key);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_pointer_moved(move |x, y| {
            if let Some(controller) = weak.upgrade() {
                controller.pointer_moved(x, y);
            }
        });
    }

    fn resolve_next(&self, manual: bool) {
        if !manual && self.binge.borrow().queried {
            return;
        }

        let playback = self.playback.borrow();

        if playback.trailer.is_some() || playback.web.is_some() {
            return;
        }

        let session = playback
            .remote
            .as_ref()
            .map(|remote| remote.session().clone());
        let series = playback.series.clone();
        let streaming = playback
            .streaming
            .as_ref()
            .map(|streaming| streaming.item.clone());

        drop(playback);

        if session.is_none() && streaming.is_none() && (!manual || !self.ctx.app.has_queued_items())
        {
            return;
        }

        let mut binge = self.binge.borrow_mut();

        binge.play_when_ready |= manual;
        if binge.task.is_some() {
            return;
        }

        let app = Arc::downgrade(&self.ctx.app);
        let weak = self.me.clone();

        binge.invalidate();

        let ticket = binge.ticket.clone();

        binge.queried = true;
        binge.task = Some(self.ctx.spawn(
            async move {
                let Some(app) = app.upgrade() else {
                    return Ok(None);
                };

                if let Some(item) = streaming {
                    if !item.target.available(&app)
                        || !matches!(item.episode.reference, akaru_app::EpisodeRef::Main { .. })
                    {
                        return Ok(None);
                    }
                    return Ok(item
                        .next_episode()
                        .map(|next| NextItem::Stream(Box::new(next))));
                }

                let next = match &session {
                    Some(session) => app.resolve_up_next(session).await,
                    None => app.resolve_queued_next().await,
                }
                .map_err(akaru_app::PlayLinkError::from)?;

                let Some(next) = next else {
                    return Ok(None);
                };

                let series = session
                    .is_some_and(|session| session.shares_series(&next.playback))
                    .then_some(series);
                let prepared = playback::remote(&app, next.playback.clone(), series, None).await?;

                Ok::<_, playback::PlayError>(Some(NextItem::Server(Box::new((next, prepared)))))
            },
            move |result| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                let mut binge = controller.binge.borrow_mut();

                if !binge.current(&ticket) {
                    return;
                }
                binge.task.take();
                match result {
                    Ok(Some(ready)) => {
                        if let NextItem::Stream(item) = &ready
                            && (!item.target.available(&controller.ctx.app)
                                || controller.ctx.is_offline())
                        {
                            binge.play_when_ready = false;
                            return;
                        }
                        if !binge.play_when_ready {
                            controller.prepare_card(&mut binge, &ready);
                        }
                        binge.ready = Some(ready);
                    }
                    Ok(None) if binge.play_when_ready => {
                        controller.ctx.toast("There is no next episode.");
                    }
                    Err(_) if binge.play_when_ready => controller
                        .ctx
                        .toast("Couldn’t play what comes next. Try again."),
                    _ => {}
                }

                let play = std::mem::take(&mut binge.play_when_ready) && binge.ready.is_some();

                drop(binge);

                if play {
                    controller.play_next();
                }
            },
        ));
    }

    fn play_next(&self) {
        if self.playback.borrow().trailer.is_some() || self.playback.borrow().web.is_some() {
            return;
        }
        if self.step_live_channel(1) {
            return;
        }

        let ready = self.binge.borrow_mut().ready.take();

        let (next, prepared) = match ready {
            Some(NextItem::Server(ready)) => *ready,
            Some(NextItem::Stream(item)) => {
                self.play_stream_next(*item);
                return;
            }
            None => {
                self.resolve_next(true);
                return;
            }
        };

        match self.ctx.app.claim_up_next(&next) {
            Ok(true) => {}
            Ok(false) => {
                self.binge.replace(Binge::default()).invalidate();
                if let Some(ui) = self.ctx.ui.upgrade() {
                    up_next::clear(&ui.global::<VideoData>());
                }
                self.rebuild(self.menu_open());
                self.resolve_next(false);
                return;
            }
            Err(error) => {
                self.ctx.toast(&crate::text::explain(&error));
                return;
            }
        }

        self.remember_previous();

        self.replace_playback(prepared);
    }

    fn play_stream_next(&self, item: StreamItem) {
        self.cancel_next();
        if self.ctx.is_offline() || !item.target.available(&self.ctx.app) {
            self.ctx.toast("Open the title again to choose a source.");
            return;
        }
        if item.requires_choice() {
            self.ctx.command(Command::StreamSources(item.target));
            return;
        }

        let target = item.target.clone();
        let weak = self.me.clone();
        let app = self.ctx.app.clone();
        let mut binge = self.binge.borrow_mut();

        let ticket = binge.ticket.clone();

        binge.task = Some(
            self.ctx
                .spawn(async move { item.prepare(&app).await }, move |result| {
                    let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                        return;
                    };
                    let mut binge = controller.binge.borrow_mut();

                    if !binge.current(&ticket) {
                        return;
                    }
                    binge.task.take();
                    binge.play_when_ready = false;
                    drop(binge);
                    if controller.ctx.is_offline() || !target.available(&controller.ctx.app) {
                        return;
                    }
                    match result {
                        Ok(prepared) => {
                            controller.remember_previous();
                            controller.replace_playback(prepared);
                        }
                        Err(_) => {
                            controller
                                .ctx
                                .toast("Choose another source for the next episode.");
                            controller.ctx.command(Command::StreamSources(target));
                        }
                    }
                }),
        );
    }

    fn replace_playback(&self, prepared: Prepared) {
        self.begin_another(prepared, Begin::Playing);
    }

    fn begin_another(&self, prepared: Prepared, begin: Begin) {
        if let Some((torrent, _)) = prepared
            .streaming
            .as_ref()
            .and_then(|streaming| streaming.torrent.as_ref())
            && let Some(host) = &self.host
            && let Err(error) = host.register_torrent(torrent)
        {
            self.ctx.toast(&crate::text::explain(&error));
            return;
        }

        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            let playback = self.playback.borrow();
            let index = self.part.get();
            let snapshot = self.session.snapshot();

            let part = &playback.parts[index];
            let offered = self.binge.borrow().offered && index + 1 == playback.parts.len();

            timeline.observe(playback.remote.as_ref(), part, &snapshot, false);
            timeline.finish_replacement(offered);
        }

        let part = prepared.initial_part;
        let timeline = Timeline::new(&self.ctx, &prepared);

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            labels::publish_titles(&data, &prepared);
            publish_kind(&data, &prepared);
            data.set_skip_label("".into());
            up_next::clear(&data);
            self.forget_title(&data);
        }

        self.ctx.presence.clear();
        self.timeline.replace(timeline);
        self.playback.replace(prepared);
        self.restore_shader();
        self.shelf.change_item();
        self.cast_follows_the_item();
        self.close_episodes();
        self.disturb();
        if self.menu_open() {
            self.close_menu();
        }
        self.binge.replace(Binge::default()).invalidate();
        self.lie_open(self.about.is_beside());
        self.now_playing.borrow_mut().change_track();
        self.forget_what_was_parked();

        self.recovery.replace(recovery::Recovery::default()).stop();
        self.load_part_at(part, None, self.begin_in_sight(begin));
        self.rebuild(self.menu_open());
    }

    pub(super) fn step_live_channel(&self, step: isize) -> bool {
        let mut playback = self.playback.borrow_mut();

        let Some(live) = playback.live.as_mut() else {
            return false;
        };

        if self.tuning.borrow().is_some() {
            return true;
        }

        let count = live.channels().len();

        if count < 2 {
            drop(playback);
            self.ctx.toast("There is no other channel.");
            return true;
        }

        let selected = live
            .selected()
            .checked_add_signed(step)
            .map_or(count - 1, |index| index % count);
        let channels = live.channels().to_vec();
        let released = live.release();

        let label = playback::channel_label(&channels[selected].channel);

        drop(playback);
        self.send(PlayerCommand::Stop);

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            data.set_series_title(label.into());
            data.set_episode_title("Tuning…".into());
        }

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        let task = self.ctx.spawn(
            async move { playback::live_channel(&app, channels, selected, released).await },
            move |result| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };

                controller.tuning.take();

                match result {
                    Ok(prepared) => controller.replace_playback(prepared),
                    Err(error) => {
                        if let Some(ui) = controller.ctx.ui.upgrade() {
                            ui.global::<VideoData>()
                                .set_episode_title("Channel not available".into());
                        }

                        controller.ctx.toast(&crate::text::explain(&error));
                    }
                }
            },
        );

        self.tuning.replace(Some(task));
        true
    }

    fn cancel_next(&self) {
        let mut binge = self.binge.borrow_mut();

        binge.countdown.cancel();
        binge.offered = false;
        binge.play_when_ready = false;
        binge.invalidate();
        drop(binge);

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            up_next::clear(&data);
        }

        self.rebuild(self.menu_open());
    }

    fn update_binge(&self, snapshot: &PlayerSnapshot) {
        let playback = self.playback.borrow();

        if playback.remote.is_none() && playback.streaming.is_none() {
            return;
        }

        let part = &playback.parts[self.part.get()];

        if snapshot.path.as_deref() != Some(&part.source.uri)
            || !matches!(snapshot.phase, PlaybackPhase::Ready | PlaybackPhase::Ended)
        {
            return;
        }

        let session = playback.remote.as_ref().map(Remote::session);
        let duration = session
            .and_then(|session| session.duration())
            .map(Duration::from)
            .or(part.duration)
            .or_else(|| {
                (playback.parts.len() == 1)
                    .then_some(snapshot.duration)
                    .flatten()
            })
            .unwrap_or_default();
        let ended = snapshot.has_ended() && self.part.get() + 1 == playback.parts.len();

        let position = if ended && !duration.is_zero() {
            duration
        } else {
            part.offset.saturating_add(snapshot.position)
        };
        let credits = up_next::credit_gate(
            session
                .into_iter()
                .flat_map(|session| &session.source.cues)
                .filter(|cue| cue.kind == "credits")
                .map(|cue| (Duration::from(cue.start), Duration::from(cue.end))),
            duration,
        );

        drop(playback);

        if ended || BingeCountdown::prefetch_at(position, duration) {
            self.resolve_next(false);
        }

        let preferences = self.preferences.get();
        let mut binge = self.binge.borrow_mut();
        let mut action = NextAction::Hidden;

        let choose_source = binge.ready.as_ref().is_some_and(NextItem::choose_source);

        if binge.ready.is_some() && binge.card.is_some() {
            action = binge.countdown.update(
                Instant::now(),
                position,
                duration,
                credits,
                ((snapshot.paused || snapshot.buffering) && !ended)
                    || !self.ctx.app.device().condition().is_watched(),
                preferences.auto_play_next && !choose_source,
            );
        }

        binge.offered = action != NextAction::Hidden;
        drop(binge);

        if action == NextAction::Advance {
            self.play_next();
            return;
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();
            let shown = action != NextAction::Hidden;

            let changed = shown == data.get_up_next().is_empty();

            if shown {
                data.set_next_choose_source(choose_source);
                if let Some(card) = &self.binge.borrow().card {
                    card.publish(&data, self.secrets());
                }
            } else if changed {
                up_next::clear(&data);
            }
            data.set_countdown(match action {
                NextAction::Countdown(seconds) => i32::try_from(seconds).unwrap_or_default(),
                _ => 0,
            });

            if changed {
                self.rebuild(self.menu_open());
            }
        }
    }

    fn auto_skip(&self, snapshot: &PlayerSnapshot) {
        if snapshot.phase != PlaybackPhase::Ready || snapshot.paused || snapshot.buffering {
            return;
        }

        let marker = markers::active_marker(&snapshot.markers, snapshot.position);
        let mut binge = self.binge.borrow_mut();

        if let Some(marker) = marker {
            if binge.last_auto_skip != Some(marker.end)
                && automatic_skip(marker.kind.segment_title(), self.preferences.get())
            {
                binge.last_auto_skip = Some(marker.end);
                self.send(PlayerCommand::SkipMarker);
            }
        } else {
            binge.last_auto_skip = None;
        }
    }

    fn sync_preferences(&self, data: &VideoData<'_>) {
        let preferences = self.preferences.get();
        let values = [
            ("Auto-skip intro", preferences.auto_skip_intro),
            ("Auto-skip recap", preferences.auto_skip_recap),
            ("Auto-skip credits", preferences.auto_skip_credits),
            ("Auto-play next", preferences.auto_play_next),
            ("Use OpenGL after restart", preferences.force_opengl),
        ];

        let mut rows = self.speed_row().into_iter().collect::<Vec<_>>();
        let switches = values
            .into_iter()
            .enumerate()
            .filter(|(index, _)| *index != 4 || preferences.force_opengl)
            .map(|(index, (label, selected))| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: label.into(),
                detail: if selected { "On".into() } else { "Off".into() },
                selected,
                heading: false,
            });
        let touched = form::is_touched(&self.ctx.ui);
        let shaded = self.shaders_supported();

        rows.extend(switches);
        if shaded || !touched {
            rows.push(MenuRow {
                key: SHADERS_ROW,
                label: "Shaders".into(),
                detail: if shaded {
                    self.shaders.borrow().preset.name.into()
                } else {
                    "Not available".into()
                },
                selected: false,
                heading: false,
            });
        }

        rows.push(MenuRow {
            key: PICTURE_ROW,
            label: "Picture".into(),
            detail: self.ctx.video_fit.get().label().into(),
            selected: false,
            heading: false,
        });

        let playback = self.playback.borrow();

        if self.track_memory.borrow().has_choice() {
            rows.push(MenuRow {
                key: TRACK_MEMORY_ROW,
                label: "Audio and subtitles".into(),
                detail: "Back to defaults".into(),
                selected: false,
                heading: false,
            });
        }

        let chrome = self.chrome.borrow();

        if data.get_can_seek()
            && (chrome.spans.len() > 1 || chrome.spans.first().is_some_and(|s| !s.label.is_empty()))
        {
            rows.push(MenuRow {
                key: CHAPTERS_ROW,
                label: "Chapters and markers".into(),
                detail: chrome.spans.len().to_string().into(),
                selected: false,
                heading: false,
            });
        }
        drop(chrome);

        if data.get_tight() && !data.get_compact() && !touched {
            rows.push(action_row(PIP_ROW, "Picture in picture"));
        }

        if !data.get_compact() {
            let snapshot = self.session.snapshot();
            let filmed = snapshot.video.is_some() && !labels::audio(&playback, &snapshot);

            if playback.live.is_none() && self.playing_title().is_some() {
                rows.push(action_row(CAST_ROW, "Characters"));
            }
            if filmed && !touched {
                rows.push(action_row(CAPTURE_ROW, "Save a picture of the video"));
            }
            rows.push(action_row(STATISTICS_ROW, "Playback details"));
        }

        data.set_menu_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }

    fn shaders_supported(&self) -> bool {
        self.host
            .as_ref()
            .and_then(|host| host.presenter())
            .is_none_or(|presenter| {
                !matches!(
                    presenter.path(),
                    PresentationPath::AvFoundationLayer | PresentationPath::Software
                )
            })
    }

    fn restore_shader(&self) {
        let saved = self
            .playback
            .borrow()
            .shader_preferences()
            .map(|preferences| preferences.get());

        let preset = match saved.transpose() {
            Ok(id) => id
                .flatten()
                .as_deref()
                .and_then(BuiltinShaderPreset::from_id)
                .unwrap_or(&OFF),
            Err(error) => {
                self.ctx.toast(&crate::text::explain(&error));
                &OFF
            }
        };
        let mut shaders = PlaybackShaders::default();

        match preset.materialize() {
            Ok(chain) => {
                shaders.preset = preset;
                shaders.chain = chain;

                if !preset.is_off() {
                    shaders.last_enabled = preset;
                }
            }
            Err(error) => self.ctx.toast(&crate::text::explain(&error)),
        }

        self.shaders.replace(shaders);
    }

    fn pick_shader(&self, preset: &'static BuiltinShaderPreset, remember: bool) {
        let chain = match preset.materialize() {
            Ok(chain) => chain,
            Err(error) => {
                self.ctx.toast(&crate::text::explain(&error));
                return;
            }
        };
        let playback = self.playback.borrow();
        let snapshot = self.session.snapshot();

        let sdr = Self::is_sdr_frame(&snapshot, &playback.parts[self.part.get()].source.uri);

        if remember
            && let Some(preferences) = playback.shader_preferences()
            && let Err(error) = preferences.set((!preset.is_off()).then_some(preset.id))
        {
            self.ctx.toast(&crate::text::explain(&error));
            return;
        }

        let mut shaders = self.shaders.borrow_mut();

        shaders.preset = preset;
        shaders.chain = chain;

        if !preset.is_off() {
            shaders.last_enabled = preset;
        } else if remember {
            shaders.last_enabled = &SHADER_PRESETS[1];
        }

        drop(shaders);
        self.apply_shader(sdr);
    }

    fn is_sdr_frame(snapshot: &PlayerSnapshot, uri: &str) -> bool {
        snapshot.phase == PlaybackPhase::Ready
            && snapshot.path.as_deref() == Some(uri)
            && snapshot.video.as_ref().is_some_and(|video| {
                !video.dynamic_range.is_hdr()
                    && video.primaries.as_deref() != Some("bt.2020")
                    && !video
                        .colormatrix
                        .as_deref()
                        .is_some_and(|matrix| matrix.starts_with("bt.2020"))
            })
    }

    fn apply_shader(&self, sdr: bool) {
        let mut shaders = self.shaders.borrow_mut();

        let enabled = self.shaders_supported()
            && shaders.chain.is_some()
            && (!shaders.preset.skip_on_hdr || sdr);
        let chain = enabled.then(|| shaders.chain.clone()).flatten();

        shaders.applied = enabled;
        self.send(PlayerCommand::ApplyShaderPreset(chain));
    }

    fn toggle_shader(&self) {
        if !self.shaders_supported() {
            self.ctx
                .toast("Shaders need hardware video. Turn it on in Settings.");
            return;
        }

        let shaders = self.shaders.borrow();
        let preset = if shaders.preset.is_off() {
            shaders.last_enabled
        } else {
            &OFF
        };

        drop(shaders);
        self.pick_shader(preset, !preset.is_off());
        self.show_controls();
    }

    fn toggle_preference(&self, index: i32) {
        let Some(profile) = self.ctx.app.active_profile() else {
            return;
        };

        if self.settings_busy.replace(true) {
            return;
        }

        let mut preferences = self.preferences.get();

        let value = match index {
            0 => &mut preferences.auto_skip_intro,
            1 => &mut preferences.auto_skip_recap,
            2 => &mut preferences.auto_skip_credits,
            3 => &mut preferences.auto_play_next,
            4 if preferences.force_opengl => &mut preferences.force_opengl,
            _ => {
                self.settings_busy.set(false);
                return;
            }
        };

        *value = !*value;

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move { app.set_playback_preferences(profile.id, preferences).await },
            move |result| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };

                controller.settings_busy.set(false);

                match result {
                    Ok(()) => {
                        controller.preferences.set(preferences);
                        if controller.menu.get() == VideoMenuKind::Settings
                            && let Some(ui) = controller.ctx.ui.upgrade()
                        {
                            controller.sync_preferences(&ui.global::<VideoData>());
                            if index == 4 {
                                controller.rebuild(true);
                            }
                        }
                    }
                    Err(error) => controller.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn send(&self, command: PlayerCommand) {
        self.look_closely();
        drop(self.session.send(command));
        #[cfg(mobile)]
        self.sync_small_window_soon();
    }

    fn rebuild(&self, menu: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let shown = Self::controls_shown(&data, form::is_touched(&self.ctx.ui));

        self.shown_controls.set(shown);

        let mut rows = vec![Row::new(
            self.controls_row,
            Flow::Horizontal,
            focus::keyed(controls::keys(data.get_style(), shown)),
        )];

        if menu && self.tracks_open() {
            let (column, count) = if self.track_column.get() == TrackKind::Audio {
                (self.audio_row, data.get_audio_tracks().row_count())
            } else {
                (self.subtitles_row, data.get_subtitle_tracks().row_count())
            };

            rows.push(Row::new(column, Flow::Vertical, focus::indexed(count)));
            rows.push(Row::new(
                self.tuning_row,
                Flow::Horizontal,
                focus::indexed(sound_and_text::TUNING_STEPS.len()),
            ));
        } else if self.shelf.is_open() {
            let seasons = data.get_seasons().row_count();

            if seasons > 1 {
                rows.push(Row::new(
                    self.seasons_row,
                    Flow::Vertical,
                    focus::indexed(seasons),
                ));
            }
            rows.push(Row::new(
                self.episodes_row,
                Flow::Vertical,
                focus::indexed(data.get_episodes().row_count()),
            ));
        } else if menu {
            rows.push(Row::new(
                self.menu_row,
                Flow::Vertical,
                focus::keyed(data.get_menu_rows().iter().map(|row| row.key)),
            ));
        }

        let mut focus = self.focus.borrow_mut();

        focus.set_rows(rows);

        let content = focus.content();

        focus.prefer(Target::item(content, self.controls_row, ItemKey(1)));
        focus.sync(&ui);
    }

    fn controls_shown(data: &VideoData<'_>, touched: bool) -> controls::Shown {
        controls::Shown {
            back: data.get_can_go_back(),
            live: data.get_live(),
            jumps: data.get_can_seek(),
            episodes: data.get_episodes_available(),
            tight: data.get_tight(),
            small_window: if touched {
                data.get_small_window_offered()
            } else {
                !data.get_tight()
            },
            skip: !data.get_skip_label().is_empty(),
            up_next: !data.get_up_next().is_empty(),
            compact: data.get_compact(),
            in_sheet: data.get_trailer() && !data.get_fullscreen() && !data.get_compact(),
        }
    }

    fn sync_controls(&self, data: &VideoData<'_>) {
        let back = self.playback.borrow().live.as_ref().map_or_else(
            || self.now_playing.borrow().can_go_previous(),
            |live| live.channels().len() > 1,
        );
        let episodes = self.has_episodes();

        if data.get_can_go_back() != back {
            data.set_can_go_back(back);
        }
        if data.get_episodes_available() != episodes {
            data.set_episodes_available(episodes);
        }
        if self.shown_controls.get() != Self::controls_shown(data, form::is_touched(&self.ctx.ui)) {
            self.rebuild(self.menu_open());
        }
    }

    fn focus_item(&self, row: RowId, item: ItemKey) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.focus_on(Target::item(content, row, item));
        focus.sync(&ui);
    }

    fn focus_control(&self, control: i32) {
        self.focus_item(self.controls_row, focus::key_of(control));
    }

    fn focus_tracks(&self, kind: TrackKind) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        let column = Self::filled_column(&data, kind);
        let row = if column == TrackKind::Audio {
            self.audio_row
        } else {
            self.subtitles_row
        };

        self.track_column.set(column);
        self.rebuild(true);
        self.focus_item(row, focus::key(self.chosen_track(&data, column)));
    }

    fn filled_column(data: &VideoData<'_>, wanted: TrackKind) -> TrackKind {
        if wanted == TrackKind::Audio && data.get_audio_tracks().row_count() == 0 {
            TrackKind::Subtitle
        } else {
            wanted
        }
    }

    fn focus_current_episode(&self) {
        let current = self
            .ctx
            .ui
            .upgrade()
            .map(|ui| ui.global::<VideoData>().get_current_episode())
            .and_then(|current| usize::try_from(current).ok())
            .unwrap_or_default();

        self.focus_item(self.episodes_row, focus::key(current));
    }

    fn disturb(&self) {
        self.rest.borrow_mut().disturb();

        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            if data.get_resting() {
                data.set_resting(false);
                self.forget_pause(&data);
            }
        }
    }

    fn sync_rest(&self, data: &VideoData<'_>, snapshot: &PlayerSnapshot) {
        let playback = self.playback.borrow();
        let audio = labels::audio(&playback, snapshot);

        let stillness = rest::Stillness {
            enabled: self.pause_screen,
            paused: snapshot.paused
                && snapshot.phase == PlaybackPhase::Ready
                && !snapshot.buffering
                && !snapshot.seeking,
            plain_video: playback.live.is_none()
                && playback.trailer.is_none()
                && !audio
                && !data.get_small_window()
                && self.pip.borrow().is_none(),
            covered: self.menu_open()
                || self.shelf.is_open()
                || self.cast_open()
                || self.statistics_open(),
            pointer_on_controls: data.get_pointer_on_controls(),
        };

        drop(playback);

        let resting = self.rest.borrow_mut().observe(Instant::now(), stillness);

        if resting == data.get_resting() {
            return;
        }

        if resting {
            self.ask_for_shelf();
            self.describe_pause(data);
        } else {
            self.forget_pause(data);
        }
        data.set_resting(resting);
    }

    fn jump(&self, seconds: i32) {
        self.send(PlayerCommand::Seek {
            target: SeekTarget::Relative(f64::from(seconds)),
            mode: SeekMode::Exact,
        });
        self.show_jump(f64::from(seconds));
        self.disturb();
        self.show_controls();
    }

    fn show_jump(&self, seconds: f64) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<VideoData>();

            data.set_jump_amount(seconds as i32);
            data.set_jump_count(data.get_jump_count().wrapping_add(1));
        }
    }

    fn nudge_volume(&self, change: f64, repeated: bool) {
        let snapshot = self.session.snapshot();

        let target = if change > 0.0 {
            self.loud_stop
                .borrow_mut()
                .raise(Instant::now(), snapshot.volume, change, repeated)
        } else {
            Some(snapshot.volume + change)
        };

        if let Some(volume) = target {
            self.send(PlayerCommand::SetVolume(volume));
        }

        self.disturb();
        self.show_controls();
    }

    fn apply(&self, action: PlayerAction) {
        let snapshot = self.session.snapshot();

        self.disturb();

        if let Some(command) = action.player_command(&snapshot) {
            if let PlayerCommand::Seek {
                target: SeekTarget::Relative(seconds),
                ..
            } = &command
            {
                self.show_jump(*seconds);
            }
            if let PlayerCommand::CycleTrack(kind) = &command {
                self.track_memory.borrow_mut().cycle(&snapshot, *kind);
            }
            self.send(command);
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        match action {
            PlayerAction::TogglePause => self.flash(&ui),
            PlayerAction::ToggleFullscreen if self.pip_compact() => {
                self.restore_compact(
                    &ui,
                    WindowMode {
                        fullscreen: true,
                        ..self.entry_mode
                    },
                );
            }
            PlayerAction::ToggleFullscreen => self.set_fullscreen(&ui, !form::fills_screen(&ui)),
            PlayerAction::Escape if self.pip_compact() => self.toggle_pip(),
            PlayerAction::Escape if self.player_fullscreen(&ui) => self.set_fullscreen(&ui, false),
            PlayerAction::Escape => self.ctx.back(),
            PlayerAction::CycleSubtitle | PlayerAction::CycleAudio => self.show_controls(),
            PlayerAction::ToggleShader => self.toggle_shader(),
            PlayerAction::NextEpisode if self.step_live_channel(1) => {}
            PlayerAction::PreviousEpisode if self.step_live_channel(-1) => {}
            PlayerAction::PreviousEpisode if self.now_playing.borrow().can_go_previous() => {
                self.play_previous();
            }
            PlayerAction::NextEpisode if ui.global::<VideoData>().get_can_advance() => {
                self.play_next();
            }
            PlayerAction::PreviousEpisode | PlayerAction::NextEpisode => {
                self.ctx.toast("There is no other episode.");
            }
            PlayerAction::TogglePictureInPicture => self.toggle_pip(),
            PlayerAction::ToggleEpisodes
            | PlayerAction::CharacterStrip
            | PlayerAction::Statistics
                if self.pip_compact() => {}
            PlayerAction::ToggleEpisodes => self.toggle_episodes(),
            PlayerAction::CharacterStrip => self.toggle_cast(),
            PlayerAction::Statistics => self.toggle_statistics(),
            PlayerAction::Screenshot if !form::is_touched(&self.ctx.ui) => self.save_picture(),
            _ => self.show_controls(),
        }
    }

    fn player_fullscreen(&self, ui: &AppWindow) -> bool {
        !self.entry_mode.fullscreen && form::fills_screen(ui)
    }

    fn set_fullscreen(&self, ui: &AppWindow, fullscreen: bool) {
        if !fullscreen && !self.entry_mode.fullscreen {
            self.entry_mode.restore(ui);
        } else {
            form::fill_screen(ui, fullscreen);
        }
        #[cfg(mobile)]
        crate::mobile::lie_sideways(ui, fullscreen);
    }

    fn flash(&self, ui: &AppWindow) {
        ui.global::<VideoData>().set_flash_visible(true);

        let weak = self.ctx.ui.clone();

        self.flash_timer
            .start(TimerMode::SingleShot, FLASH_FOR, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<VideoData>().set_flash_visible(false);
                }
            });
    }

    fn pointer_moved(&self, x: f32, y: f32) {
        let reveal = {
            let mut chrome = self.chrome.borrow_mut();

            chrome.pointer = (x, y);

            if chrome.visible {
                chrome.anchor = (x, y);
                false
            } else {
                let distance =
                    ((x - chrome.anchor.0).powi(2) + (y - chrome.anchor.1).powi(2)).sqrt();

                distance >= REVEAL_DISTANCE
            }
        };

        if self
            .ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<VideoData>().get_pointer_on_controls())
        {
            self.disturb();
        }

        if reveal || self.chrome.borrow().visible {
            self.show_controls();
        }
    }

    fn show_controls(&self) {
        let changed = {
            let mut chrome = self.chrome.borrow_mut();

            chrome.anchor = chrome.pointer;
            !std::mem::replace(&mut chrome.visible, true)
        };

        if changed && let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<VideoData>().set_controls_visible(true);
        }

        self.restart_hide_timer();
    }

    fn restart_hide_timer(&self) {
        let me = self.me.clone();
        let rest = if form::is_touched(&self.ctx.ui) {
            HIDE_AFTER_TOUCH
        } else {
            HIDE_AFTER
        };

        self.hide_timer.start(TimerMode::SingleShot, rest, move || {
            if let Some(controller) = me.upgrade() {
                controller.hide_controls();
            }
        });
    }

    fn hide_controls(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let keyboard = ui.global::<FocusState>().get_visible();
        let busy = self.session.snapshot().paused || self.menu_open() || self.shelf.is_open();
        let held = data.get_pointer_on_controls();
        let elsewhere = data.get_small_window();

        if busy || keyboard || held || elsewhere {
            self.restart_hide_timer();
            return;
        }

        self.put_controls_away();
    }

    fn put_controls_away(&self) {
        {
            let mut chrome = self.chrome.borrow_mut();

            chrome.visible = false;
            chrome.anchor = chrome.pointer;
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<VideoData>().set_controls_visible(false);
        }
    }

    fn hover(&self, fraction: f32) {
        let snapshot = self.session.snapshot();
        let Some(duration) = snapshot.duration.filter(|duration| !duration.is_zero()) else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let at = duration.mul_f64(f64::from(fraction.clamp(0.0, 1.0)));

        let (is_another_part, chapter) = {
            let mut chrome = self.chrome.borrow_mut();

            let part = chrome.spans.partition_point(|span| span.end <= at);
            let last_part = chrome.previewed_part.replace(part);

            (
                last_part.is_some_and(|last| last != part),
                chrome
                    .spans
                    .get(part)
                    .map(|span| span.label.clone())
                    .unwrap_or_default(),
            )
        };

        data.set_preview_time(clock::short_time(at).into());
        if is_another_part && self.preview_timer.running() {
            crate::motor::chapter_passes(&ui);
        }
        data.set_preview_chapter(chapter.into());

        if let Some(previews) = self.previews.borrow_mut().as_mut() {
            apply_preview(&data, previews.hover(at));
        }
        if !self.preview_timer.running() {
            let hovering = self.me.clone();

            self.preview_timer
                .start(TimerMode::Repeated, PREVIEW_TICK, move || {
                    if let Some(controller) = hovering.upgrade() {
                        controller.poll_preview();
                    }
                });
        }
    }

    fn poll_preview(&self) {
        if let Some(previews) = self.previews.borrow_mut().as_mut()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            apply_preview(&ui.global::<VideoData>(), previews.refresh());
        }
    }

    fn hover_ended(&self) {
        self.preview_timer.stop();
        if let Some(previews) = self.previews.borrow_mut().as_mut() {
            previews.leave();
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            apply_preview(&ui.global::<VideoData>(), previews::PreviewUpdate::Clear);
        }
    }

    fn refresh_preview(&self, snapshot: &PlayerSnapshot) {
        let mut previews = self.previews.borrow_mut();

        let Some(previews) = previews.as_mut() else {
            return;
        };

        previews.observe(snapshot);
    }

    fn capture_resume_frame(&self, playback: &Prepared) {
        let Some(key) = playback.remote.as_ref().map(Remote::key) else {
            return;
        };
        let snapshot = self.session.snapshot();
        let part = &playback.parts[self.part.get()];

        if snapshot.phase != PlaybackPhase::Ready
            || snapshot.path.as_deref() != Some(&part.source.uri)
        {
            return;
        }

        let Some(capture) = self
            .ctx
            .cards
            .frames
            .target(key, part.offset + snapshot.position)
        else {
            return;
        };

        if let Some(directory) = capture.partial.parent()
            && std::fs::create_dir_all(directory).is_err()
        {
            return;
        }

        let written = self.session.send(PlayerCommand::Screenshot {
            path: capture.partial.clone(),
            include_subtitles: false,
        });

        thread::spawn(move || {
            capture.finish(written.wait(FRAME_WAIT).is_ok());
        });
    }

    fn request_still(&self, duration: Duration) {
        let previews = self.previews.borrow();
        let Some(thumbnailer) = previews.as_ref().and_then(previews::Previews::thumbnailer) else {
            return;
        };

        if self.chrome.borrow().still_request.is_some() {
            return;
        }

        let request = Rc::new(());

        self.chrome.borrow_mut().still_request = Some(request.clone());

        let ticket = thumbnailer.request(ThumbnailRequest {
            at: duration.mul_f64(0.25),
            width: STILL_SIZE.0,
            height: STILL_SIZE.1,
        });

        drop(previews);

        let weak = self.me.clone();

        self.ctx.spawn(
            async move {
                let frame = tokio::time::timeout(STILL_WAIT, ticket.completion)
                    .await
                    .ok()?
                    .ok()?;
                Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                    &frame.pixels,
                    frame.width,
                    frame.height,
                ))
            },
            move |buffer| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                if controller
                    .chrome
                    .borrow()
                    .still_request
                    .as_ref()
                    .is_some_and(|id| Rc::ptr_eq(id, &request))
                    && let (Some(buffer), Some(ui)) = (buffer, controller.ctx.ui.upgrade())
                {
                    ui.global::<VideoData>()
                        .set_still(Image::from_rgba8(buffer));
                }
            },
        );
    }

    fn open_menu(&self, kind: VideoMenuKind) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        if kind == VideoMenuKind::None || self.menu.get() == kind {
            self.close_menu();
            return;
        }

        self.close_episodes();
        self.disturb();

        if matches!(kind, VideoMenuKind::Subtitles | VideoMenuKind::Audio) {
            let snapshot = self.session.snapshot();

            self.sync_tracks(&data, &snapshot);
            self.menu.set(kind);
            data.set_menu(kind);
            self.focus_tracks(if kind == VideoMenuKind::Audio {
                TrackKind::Audio
            } else {
                TrackKind::Subtitle
            });
            self.show_controls();
            return;
        }

        if kind == VideoMenuKind::Settings {
            self.menu.set(kind);
            data.set_menu(kind);
            self.sync_preferences(&data);
            self.rebuild(true);
            self.show_controls();
            return;
        }

        let rows = if kind == VideoMenuKind::Chapters {
            let position = self.session.snapshot().position;
            let mut chrome = self.chrome.borrow_mut();

            let rows = chrome
                .spans
                .iter()
                .enumerate()
                .map(|(index, span)| MenuRow {
                    key: index as i32,
                    label: if span.label.is_empty() {
                        format!("Section {}", index + 1)
                    } else {
                        span.label.clone()
                    }
                    .into(),
                    detail: clock::short_time(span.start).into(),
                    selected: span.start <= position && position < span.end,
                    heading: false,
                })
                .collect::<Vec<_>>();

            chrome.chapter_targets = chrome.spans.iter().map(|span| span.start).collect();
            rows
        } else if kind == VideoMenuKind::Shaders {
            self.shader_menu_rows()
        } else if kind == VideoMenuKind::Speed {
            self.speed_menu_rows()
        } else {
            self.fit_menu_rows()
        };
        let selected = rows.iter().position(|row| row.selected).unwrap_or_default();

        self.menu.set(kind);
        data.set_menu_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
        data.set_menu(kind);
        self.rebuild(true);

        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.focus_on(Target::item(content, self.menu_row, focus::key(selected)));
        focus.sync(&ui);
        drop(focus);
        self.show_controls();
    }

    fn fit_menu_rows(&self) -> Vec<MenuRow> {
        let active = self.ctx.video_fit.get();
        VideoFit::ALL
            .iter()
            .enumerate()
            .map(|(index, fit)| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: fit.label().into(),
                detail: fit.detail().into(),
                selected: active == *fit,
                heading: false,
            })
            .collect()
    }

    fn restore_fit(&self) {
        let fit = self.ctx.video_fit.get();

        if !self.fitted_by_presenter(fit) && fit != VideoFit::default() {
            self.send(PlayerCommand::SetVideoFit(fit));
        }
    }

    fn fit_video(&self, fit: VideoFit) {
        self.ctx.video_fit.set(fit);

        if !self.fitted_by_presenter(fit) {
            self.send(PlayerCommand::SetVideoFit(fit));
        }
    }

    fn fitted_by_presenter(&self, fit: VideoFit) -> bool {
        self.host
            .as_ref()
            .and_then(|host| host.presenter())
            .is_some_and(|presenter| presenter.fit_video(fit))
    }

    fn return_to_settings(&self, row: i32) {
        self.open_menu(VideoMenuKind::Settings);

        if let Some(ui) = self.ctx.ui.upgrade() {
            let mut focus = self.focus.borrow_mut();

            let content = focus.content();

            focus.focus_on(Target::item(
                content,
                self.menu_row,
                focus::key(usize::try_from(row).unwrap_or_default()),
            ));
            focus.sync(&ui);
        }
    }

    fn shader_menu_rows(&self) -> Vec<MenuRow> {
        let active = self.shaders.borrow().preset.id;
        SHADER_PRESETS
            .iter()
            .enumerate()
            .map(|(index, preset)| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: preset.name.into(),
                detail: if preset.skip_on_hdr {
                    "SDR only".into()
                } else {
                    SharedString::new()
                },
                selected: active == preset.id,
                heading: false,
            })
            .collect()
    }

    fn close_menu(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let control = match self.menu.get() {
            VideoMenuKind::Audio => AUDIO,
            VideoMenuKind::Settings
            | VideoMenuKind::Shaders
            | VideoMenuKind::Picture
            | VideoMenuKind::Speed
            | VideoMenuKind::Chapters => SETTINGS,
            _ => SUBTITLES,
        };

        self.menu.set(VideoMenuKind::None);
        ui.global::<VideoData>().set_menu(VideoMenuKind::None);
        self.rebuild(false);

        let control =
            if control == AUDIO && ui.global::<VideoData>().get_style() != PlayerStyle::BigType {
                SUBTITLES
            } else {
                control
            };

        self.focus_control(control);
        self.disturb();
    }

    fn pick(&self, key: i32) {
        match self.menu.get() {
            VideoMenuKind::Chapters => {
                let target = usize::try_from(key)
                    .ok()
                    .and_then(|index| self.chrome.borrow().chapter_targets.get(index).copied());

                if let Some(position) = target {
                    self.send(PlayerCommand::Seek {
                        target: SeekTarget::Absolute(position),
                        mode: SeekMode::Exact,
                    });
                }
                self.close_menu();
            }
            VideoMenuKind::Settings => {
                if key == CHAPTERS_ROW {
                    self.open_menu(VideoMenuKind::Chapters);
                } else if key == PIP_ROW {
                    self.toggle_pip();
                } else if key == TRACK_MEMORY_ROW {
                    self.forget_tracks();
                } else if key == CAST_ROW {
                    self.close_menu();
                    self.toggle_cast();
                } else if key == CAPTURE_ROW {
                    self.close_menu();
                    self.save_picture();
                } else if key == STATISTICS_ROW {
                    self.close_menu();
                    self.toggle_statistics();
                } else if key == PICTURE_ROW {
                    self.open_menu(VideoMenuKind::Picture);
                } else if key == SPEED_ROW {
                    self.open_menu(VideoMenuKind::Speed);
                } else if key == SHADERS_ROW {
                    if self.shaders_supported() {
                        self.open_menu(VideoMenuKind::Shaders);
                    } else {
                        self.ctx
                            .toast("Shaders need hardware video. Turn it on in Settings.");
                    }
                } else {
                    self.toggle_preference(key);
                }
            }
            VideoMenuKind::Shaders => {
                if let Some(preset) = usize::try_from(key)
                    .ok()
                    .and_then(|index| SHADER_PRESETS.get(index))
                {
                    self.pick_shader(preset, true);
                }

                self.return_to_settings(SHADERS_ROW);
            }
            VideoMenuKind::Picture => {
                if let Some(fit) = usize::try_from(key)
                    .ok()
                    .and_then(|index| VideoFit::ALL.get(index).copied())
                {
                    self.fit_video(fit);
                }

                self.return_to_settings(PICTURE_ROW);
            }
            VideoMenuKind::Speed => {
                self.pick_speed(key);
                self.close_menu();
            }
            _ => {}
        }
    }

    fn control(&self, key: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        match key {
            BACK if self.pip_compact() => self.ctx.back_or(crate::navigation::Page::Home),
            BACK => self.ctx.back(),
            PLAY => self.apply(PlayerAction::TogglePause),
            PREVIOUS => self.apply(PlayerAction::PreviousEpisode),
            NEXT => self.apply(PlayerAction::NextEpisode),
            VOLUME => self.apply(PlayerAction::ToggleMute),
            SUBTITLES => data.invoke_open_menu(VideoMenuKind::Subtitles),
            AUDIO => data.invoke_open_menu(VideoMenuKind::Audio),
            FULLSCREEN => self.apply(PlayerAction::ToggleFullscreen),
            PICTURE_IN_PICTURE => self.apply(PlayerAction::TogglePictureInPicture),
            SETTINGS => data.invoke_open_menu(VideoMenuKind::Settings),
            JUMP_BACK => self.jump(-JUMP),
            JUMP_FORWARD => self.jump(JUMP),
            EPISODES => self.toggle_episodes(),
            SKIP_MARKER => self.send(PlayerCommand::SkipMarker),
            PLAY_NEXT => self.play_next(),
            CANCEL_NEXT => self.cancel_next(),
            _ => {}
        }
    }

    pub fn sync(&self) {
        if self.away.is_parked() {
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let snapshot = self.session.snapshot();
        let playback = self.playback.borrow();
        let uri = &playback.parts[self.part.get()].source.uri;
        let live = playback.is_live();
        let shaders = self.shaders.borrow();

        let sdr = Self::is_sdr_frame(&snapshot, uri);
        let reapply = shaders.preset.skip_on_hdr && shaders.applied != sdr;

        drop(shaders);
        drop(playback);

        if reapply {
            self.apply_shader(sdr);
        }

        let duration = snapshot.duration.unwrap_or_default();
        let fraction = |time: Duration| {
            if duration.is_zero() {
                0.0
            } else {
                (time.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0) as f32
            }
        };
        let status = match snapshot.phase {
            _ if self.is_reconnecting() => "Reconnecting…",
            PlaybackPhase::Idle | PlaybackPhase::Loading => "Loading…",
            PlaybackPhase::Failed => "Couldn’t play this file",
            PlaybackPhase::Ready | PlaybackPhase::Ended if snapshot.buffering => "Buffering…",
            _ => "",
        };

        data.set_status(status.into());
        data.set_paused(snapshot.paused);

        if !form::is_touched(&self.ctx.ui) || about::shows_the_next_second(&data, &snapshot) {
            data.set_progress(fraction(snapshot.position));
            data.set_buffered(fraction(snapshot.buffered_until.unwrap_or_default()));
        }

        if let Some(ratio) = film_ratio(&snapshot) {
            data.set_film_ratio(ratio);
        }

        data.set_time_text(if live {
            live_time_text(&snapshot).into()
        } else {
            format!(
                "{} / {}",
                format_time(snapshot.position),
                format_time(duration)
            )
            .into()
        });
        data.set_can_seek(!live || (snapshot.seekable && !duration.is_zero()));
        self.measure_reach(duration);
        data.set_muted(snapshot.muted);
        data.set_volume(snapshot.volume as f32);
        data.set_volume_limit(snapshot.volume_limit() as f32);
        if let Some(presenter) = self.host.as_ref().and_then(|host| host.presenter()) {
            data.set_video_moves(presenter.moves_video());
            presenter.follow_film();
        }
        clock::publish(&data, &snapshot, live);
        self.sync_tracks(&data, &snapshot);
        self.sync_controls(&data);
        self.follow_progress(&data);
        self.follow_chapters(&data, snapshot.position);
        self.follow_makings(&data, &snapshot);

        let skip = markers::active_marker(&snapshot.markers, snapshot.position)
            .map_or("", |marker| marker.kind.skip_label());
        let skip_changed = skip.is_empty() != data.get_skip_label().is_empty();

        data.set_skip_label(skip.into());
        if skip_changed {
            self.rebuild(self.menu_open());
        }

        let unchanged = self
            .chrome
            .borrow()
            .segments
            .as_ref()
            .is_some_and(|segments| Arc::ptr_eq(segments, &snapshot.segments));

        if !unchanged {
            let spans = chapters::timeline(&snapshot.segments, &snapshot.markers, duration);
            let segments: Vec<SeekSegment> = spans
                .iter()
                .map(|span| SeekSegment {
                    start: fraction(span.start),
                    end: fraction(span.end),
                    title: span.label.as_str().into(),
                    cue: span.cue,
                })
                .collect();

            data.set_segments(ModelRc::from(Rc::new(VecModel::from(segments))));
            self.list_chapters(&data, &snapshot);

            let mut chrome = self.chrome.borrow_mut();

            chrome.segments = Some(Arc::clone(&snapshot.segments));
            chrome.spans = spans;
        }

        if self.host.is_none() && !duration.is_zero() {
            self.request_still(duration);
        }
    }

    fn renew_web_stream(&self, renewal: Renewal, begin: Begin) {
        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        self.ctx
            .toast("This link has expired. Akaru is getting a new one.");

        let task = self
            .ctx
            .spawn(async move { renewal.prepare(&app).await }, move |result| {
                let Some(controller) = weak.upgrade().filter(|c| !c.left.get()) else {
                    return;
                };

                controller.tuning.borrow_mut().take();
                match result {
                    Ok(prepared) => controller.begin_another(prepared, begin),
                    Err(error) => {
                        let cause = Cause::classify(&error, controller.ctx.is_offline());

                        controller.ctx.toast(&crate::text::explain(&error));
                        controller.give_up(&controller.playback.borrow(), 0, Duration::ZERO, cause);
                    }
                }
            });

        self.tuning.replace(Some(task));
    }

    fn tick(&self) {
        if self.left.get() || self.away.is_parked() {
            return;
        }

        self.refresh_statistics();

        if self.is_reconnecting() {
            self.sync();
            return;
        }

        let snapshot = self.session.snapshot();
        let index = self.part.get();
        let playback = self.playback.borrow();

        let part = &playback.parts[index];
        let current = snapshot.path.as_deref() == Some(&part.source.uri);

        let loaded = snapshot.playlist_entry_id.is_some()
            && snapshot.playlist_entry_id != self.previous_entry.get();
        let failed = snapshot.phase == PlaybackPhase::Failed && loaded;
        let cut_off = current && snapshot.is_cut_off();

        let (asked_for, begin) = self.begun.get();
        let start = asked_for.or(part.source.start);

        let renewal = playback
            .web
            .as_ref()
            .filter(|_| current || failed)
            .and_then(|web| web.renewal(&snapshot, start));

        if current && snapshot.phase == PlaybackPhase::Ready {
            let begin = if snapshot.paused {
                Begin::Paused
            } else {
                Begin::Playing
            };

            self.recovery
                .borrow_mut()
                .played_to(snapshot.position, begin);

            if self.failure_shown.replace(false) {
                self.ctx.failure.clear(&self.ctx);
            }
        }

        if (failed || cut_off || renewal.is_some()) && !self.failure_shown.replace(true) {
            if let Some(renewal) = renewal {
                self.renew_web_stream(renewal, if failed { begin } else { Begin::Playing });
            } else {
                self.interrupted(
                    &playback,
                    index,
                    cut_off.then_some(snapshot.position),
                    Cause::of_stream(&snapshot),
                );
            }
        }
        if self.is_reconnecting() {
            drop(playback);
            self.sync();
            return;
        }

        if self.host.as_ref().is_some_and(|host| host.is_stuck()) && !self.gave_up.replace(true) {
            self.ctx.toast(
                "This device’s video decoder stopped answering. Akaru plays without it now.",
            );
            self.ctx.play_again();
        }

        self.ctx.power.player(
            self.host.is_some()
                && current
                && snapshot.phase == PlaybackPhase::Ready
                && !snapshot.paused,
            !labels::audio(&playback, &snapshot),
        );

        if current {
            self.refresh_preview(&snapshot);
            self.picture_chapters();

            let remote = playback.remote.as_ref();

            if let Some(remote) = remote
                && snapshot.phase == PlaybackPhase::Ready
                && !snapshot.tracks.is_empty()
                && !self.selected.replace(true)
            {
                remote.apply_selection(&self.session, &snapshot);
            }
            if snapshot.phase == PlaybackPhase::Ready && !snapshot.tracks.is_empty() {
                self.remember_cycled_tracks(&snapshot);
            }

            let seeked = self
                .seeks
                .compare_exchange(2, 0, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok();

            self.sync_now_playing(&playback, &snapshot, seeked);

            self.show_presence(&playback, &snapshot);

            let mut timeline = self.timeline.borrow_mut();

            if let Some(timeline) = timeline.as_mut() {
                timeline.observe(remote, part, &snapshot, seeked);
            }

            if timeline.is_some() && snapshot.has_ended() {
                if index + 1 < playback.parts.len() {
                    self.load_part(index + 1);
                } else if let Some(timeline) = timeline.as_mut() {
                    timeline.finish(true);
                }
            } else if (snapshot.is_cut_off()
                || matches!(
                    snapshot.phase,
                    PlaybackPhase::Failed | PlaybackPhase::Condemned | PlaybackPhase::Closed
                ))
                && let Some(timeline) = timeline.as_mut()
            {
                timeline.finish(false);
            }
        }

        if snapshot.has_ended() && index + 1 == playback.parts.len() {
            self.ctx.presence.clear();
        }

        if matches!(
            snapshot.phase,
            PlaybackPhase::Idle
                | PlaybackPhase::Failed
                | PlaybackPhase::Condemned
                | PlaybackPhase::Closed
        ) {
            self.now_playing.borrow_mut().unpublish();

            self.ctx.presence.clear();
        }

        drop(playback);

        if current {
            self.auto_skip(&snapshot);
        }
        self.update_binge(&snapshot);
        self.sync_pip(&snapshot);
        #[cfg(mobile)]
        self.sync_small_window(&snapshot);

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.sync_rest(&ui.global::<VideoData>(), &snapshot);
        }

        match &self.host {
            Some(host) => {
                host.mark_baseline(&snapshot);
                host.tell_frame_rate(&snapshot);

                if !host.redraws_with_video() || self.pip_native() {
                    self.sync();
                }

                if let Some(ui) = self.ctx.ui.upgrade() {
                    host.replace_failed(&ui);

                    let failure = host
                        .presenter()
                        .and_then(|presenter| presenter.failure())
                        .or_else(|| host.attach_error.borrow().as_ref().map(ToString::to_string));
                    if let Some(failure) = failure {
                        ui.global::<VideoData>().set_status(failure.into());
                    }
                }
            }
            None => self.sync(),
        }

        self.settle_tick(&snapshot);
    }

    fn change_track_column(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let tuning =
            self.focus.borrow().focus().is_some_and(|focus| {
                focus.row == self.tuning_row || focus.row == self.controls_row
            });
        let column = match pressed.focus_key() {
            Key::Left => TrackKind::Audio,
            Key::Right => TrackKind::Subtitle,
            _ => return false,
        };

        if tuning || !ui.global::<FocusState>().get_visible() {
            return false;
        }

        if self.track_column.get() != Self::filled_column(&ui.global::<VideoData>(), column) {
            self.focus_tracks(column);
        }
        true
    }

    fn menu_open(&self) -> bool {
        self.menu.get() != VideoMenuKind::None
    }

    fn pip_compact(&self) -> bool {
        self.pip.borrow().as_ref().is_some_and(pip::Pip::is_compact)
    }

    fn pip_native(&self) -> bool {
        self.pip
            .borrow()
            .as_ref()
            .is_some_and(|pip| !pip.is_compact())
    }

    fn toggle_pip(&self) {
        let active = self.pip.borrow_mut().take();

        match active {
            Some(active) => self.end_pip(active),
            None => self.start_pip(),
        }
    }

    fn start_pip(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if ui.global::<VideoData>().get_window_transition() {
            return;
        }

        let Some(host) = &self.host else {
            self.ctx.toast("Picture in picture doesn’t work here.");
            return;
        };
        let snapshot = self.session.snapshot();
        let video = pip::video_size(&snapshot);

        if self.menu_open() {
            self.close_menu();
        }

        #[cfg(mobile)]
        if self.toggle_small_window() {
            return;
        }

        #[cfg(target_os = "macos")]
        if pip::native_supported()
            && let Some(presenter) = host.presenter()
        {
            let playback = pip::Playback::of(&snapshot);

            if let Ok(native) =
                pip::NativePip::start(&ui, presenter, playback, video, self.pip_handler())
            {
                self.pip_restored.set(false);
                self.pip.replace(Some(pip::Pip::Native(native)));
                return;
            }
        }

        #[cfg(not(target_os = "macos"))]
        let _ = host;

        self.enter_compact(&ui, video);
    }

    fn enter_compact(&self, ui: &AppWindow, video: (u32, u32)) {
        self.close_episodes();
        self.close_cast();
        ui.global::<VideoData>().set_facts_open(false);
        match pip::Compact::enter(ui, pip::aspect(video), self.me.clone()) {
            Some(compact) => {
                self.pip.replace(Some(pip::Pip::Compact(compact)));
                self.show_controls();
            }
            None => self.ctx.toast("Picture in picture doesn’t work here."),
        }
    }

    fn restore_compact(&self, ui: &AppWindow, mode: WindowMode) {
        if let Some(pip::Pip::Compact(compact)) = self.pip.take() {
            compact.exit(ui, Some(mode));
            self.show_controls();
        }
    }

    fn end_pip(&self, active: pip::Pip) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        match active {
            #[cfg(target_os = "macos")]
            pip::Pip::Native(native) => {
                native.stop();
                ui.global::<VideoData>().set_pip_active(false);
            }
            pip::Pip::Compact(compact) => compact.exit(&ui, None),
        }

        self.show_controls();
    }

    fn sync_pip(&self, snapshot: &PlayerSnapshot) {
        let finished = {
            let active = self.pip.borrow();
            let Some(active) = active.as_ref() else {
                return;
            };
            let playback = self.playback.borrow();

            #[cfg(target_os = "macos")]
            if let pip::Pip::Native(native) = active {
                native.sync(pip::Playback::of(snapshot), pip::video_size(snapshot));
            }

            match active {
                pip::Pip::Compact(compact) => {
                    if snapshot.video.is_some()
                        && let Some(ui) = self.ctx.ui.upgrade()
                    {
                        compact.sync(&ui, pip::aspect(pip::video_size(snapshot)));
                    }
                }
                #[cfg(target_os = "macos")]
                pip::Pip::Native(_) => {}
            }

            let last_part = self.part.get() + 1 >= playback.parts.len();
            let nothing_next = self
                .ctx
                .ui
                .upgrade()
                .is_none_or(|ui| ui.global::<VideoData>().get_up_next().is_empty());

            match snapshot.phase {
                PlaybackPhase::Ended => last_part && nothing_next,
                PlaybackPhase::Failed | PlaybackPhase::Condemned | PlaybackPhase::Closed => true,
                _ => false,
            }
        };

        if finished {
            let active = self.pip.borrow_mut().take();

            if let Some(active) = active {
                self.end_pip(active);
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn pip_handler(&self) -> pip::Handler {
        let me = self.me.clone();

        Rc::new(move |event| {
            let me = me.clone();

            Timer::single_shot(Duration::ZERO, move || {
                if let Some(controller) = me.upgrade().filter(|page| !page.left.get()) {
                    controller.pip_event(event);
                }
            });
        })
    }

    #[cfg(target_os = "macos")]
    fn pip_event(&self, event: pip::Event) {
        if !self.pip_native() {
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        match event {
            pip::Event::Started => ui.global::<VideoData>().set_pip_active(true),
            pip::Event::Restore => {
                self.pip_restored.set(true);
                pip::restore_window(&ui);
            }
            pip::Event::Stopped => {
                let restored = self.pip_restored.replace(false);
                let active = self.pip.borrow_mut().take();

                if let Some(active) = active {
                    self.end_pip(active);
                }
                if !restored {
                    self.send(PlayerCommand::Pause);
                }
            }
            pip::Event::Failed(_) => {
                let active = self.pip.borrow_mut().take();

                if let Some(active) = active {
                    self.end_pip(active);
                }
                self.enter_compact(&ui, pip::video_size(&self.session.snapshot()));
            }
            pip::Event::SetPlaying(playing) => self.send(if playing {
                PlayerCommand::Play
            } else {
                PlayerCommand::Pause
            }),
        }
    }
}

impl Controller for PlayerController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        self.disturb();
        self.show_controls();

        let action = pressed.chord().and_then(|chord| self.keymap.resolve(chord));

        if self.pip_compact()
            && matches!(
                action,
                Some(PlayerAction::TogglePictureInPicture | PlayerAction::Escape)
            )
        {
            self.toggle_pip();
            return Some(true);
        }

        if self.tracks_open() && self.change_track_column(ui, pressed) {
            return Some(true);
        }

        let listing = self.shelf.is_open() && pressed.focus_key() != Key::Other;

        if self.menu_open() || listing || ui.global::<FocusState>().get_visible() {
            return None;
        }

        let action = action?;

        if matches!(action, PlayerAction::VolumeUp | PlayerAction::VolumeBoostUp) {
            self.nudge_volume(VOLUME_STEP, pressed.repeat);
        } else {
            self.apply(action);
        }
        Some(true)
    }

    fn artwork(&self, url: &str, image: &Image) {
        self.shelf.artwork(url, image);
        self.cast.artwork(url, image);
        self.about.artwork(url, image);
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        if focus.row == self.menu_row {
            self.pick(focus::item_value(focus));
        } else if focus.row == self.audio_row {
            self.pick_track(TrackKind::Audio, focus::item_value(focus));
        } else if focus.row == self.subtitles_row {
            self.pick_track(TrackKind::Subtitle, focus::item_value(focus));
        } else if focus.row == self.tuning_row {
            self.tune_at(focus::item_value(focus));
        } else if focus.row == self.seasons_row {
            self.choose_season(focus::item_value(focus));
        } else if focus.row == self.episodes_row {
            self.play_listed(focus::item_index(focus));
        } else {
            self.control(focus::item_value(focus));
        }

        true
    }

    fn back(&self) -> bool {
        if self.keeps_the_lock() {
            return true;
        }

        if self.menu_open() {
            self.close_menu();
            return true;
        }

        if self.shelf.is_open() {
            self.close_episodes();
            return true;
        }

        if self.cast_open() {
            self.close_cast();
            return true;
        }

        if self.statistics_open() {
            self.toggle_statistics();
            return true;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let state = ui.global::<FocusState>();

        if state.get_visible() {
            state.set_visible(false);
            return true;
        }

        if self.pip_compact() {
            self.toggle_pip();
            return true;
        }

        if self.player_fullscreen(&ui) {
            self.set_fullscreen(&ui, false);
            return true;
        }

        false
    }

    fn is_playing(&self, title: &TitleKey, version: Option<&VersionId>) -> bool {
        if self.is_over() {
            return false;
        }

        self.playback
            .borrow()
            .remote
            .as_ref()
            .map(Remote::session)
            .is_some_and(|playing| {
                playing.key() == title
                    && version.is_none_or(|version| playing.source.version == *version)
            })
    }

    fn is_over(&self) -> bool {
        let has_failed = self.failure_shown.get() && !self.is_reconnecting();
        let is_stuck = self.host.as_ref().is_some_and(|host| host.is_stuck());

        has_failed || is_stuck || self.session.snapshot().has_ended()
    }

    fn keep_watching(&self) {
        self.send(PlayerCommand::Play);
    }

    fn hold(&self) -> Option<oneshot::Receiver<()>> {
        let snapshot = self.session.snapshot();

        if !snapshot.paused && snapshot.phase == PlaybackPhase::Ready {
            self.holds_for_navigation.set(true);
            self.send(PlayerCommand::Pause);
        }

        let mut timeline = self.timeline.borrow_mut();

        let timeline = timeline.as_mut()?;
        let playback = self.playback.borrow();
        let index = self.part.get();

        let part = &playback.parts[index];

        timeline.observe(playback.remote.as_ref(), part, &snapshot, false);
        if index + 1 == playback.parts.len()
            && snapshot.has_ended()
            && snapshot.path.as_deref() == Some(&part.source.uri)
        {
            timeline.finish(true);
        }

        Some(timeline.settle())
    }

    fn stay(&self) {
        if self.holds_for_navigation.replace(false) {
            self.send(PlayerCommand::Play);
        }
    }

    fn leave(&self) {
        let compact = self.pip_compact();

        if compact && let Some(ui) = self.ctx.ui.upgrade() {
            self.restore_compact(&ui, self.entry_mode);
        } else if let Some(pip) = self.pip.take() {
            self.end_pip(pip);
        }

        #[cfg(mobile)]
        self.leave_small_window();
        self.left.set(true);
        self.shelf.change_item();
        self.cast.change_item();
        self.about.leave();
        self.ctx.presence.clear();
        self.ctx.power.player(false, false);

        self.now_playing.borrow_mut().change_track();

        self.binge.borrow_mut().invalidate();
        if let Some(ui) = self.ctx.ui.upgrade() {
            up_next::clear(&ui.global::<VideoData>());
            #[cfg(mobile)]
            {
                form::fill_screen(&ui, false);
                crate::mobile::lie_sideways(&ui, false);
                self.give_light_back(&ui);
            }
        }
        if let Some(task) = self.tuning.borrow_mut().take() {
            task.abort();
        }
        self.recovery.borrow_mut().stop();

        let playback = self.playback.borrow();

        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            let snapshot = self.session.snapshot();
            let index = self.part.get();
            let part = &playback.parts[index];

            timeline.observe(playback.remote.as_ref(), part, &snapshot, false);
            timeline.finish(
                index + 1 == playback.parts.len()
                    && snapshot.has_ended()
                    && snapshot.path.as_deref() == Some(&part.source.uri),
            );
        }

        self.capture_resume_frame(&playback);
        self.send(PlayerCommand::Stop);
        self.tick_timer.stop();
        self.preview_timer.stop();
        self.hide_timer.stop();
        self.previews.take();
        self.chrome.borrow_mut().still_request = None;

        if let Some(presenter) = self.host.as_ref().and_then(|host| host.presenter()) {
            presenter.set_visible(false);
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            if !compact {
                self.entry_mode.restore(&ui);
            }

            let video = ui.global::<VideoData>();

            video.set_menu(VideoMenuKind::None);
            video.set_episodes_open(false);
            video.set_resting(false);
            apply_preview(&video, previews::PreviewUpdate::Clear);
            video.set_still(Image::default());
            video.set_frost_regions(ModelRc::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_minutes_or_hours() {
        assert_eq!(format_time(Duration::from_secs(75)), "01:15");
        assert_eq!(format_time(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn a_frame_over_the_whole_window_leaves_the_video_untouched() {
        let window = [1440.0, 900.0];

        assert_eq!(
            framed_video([0.0, 0.0, 1440.0, 900.0, 0.0], window, 2.0),
            None
        );
        assert_eq!(
            framed_video([0.2, 0.1, 1439.7, 899.8, 0.3], window, 2.0),
            None
        );
        assert_eq!(framed_video([40.0, 40.0, 0.0, 0.0, 0.0], window, 2.0), None);
    }

    #[test]
    fn a_smaller_frame_is_placed_in_the_pixels_of_the_screen() {
        assert_eq!(
            framed_video([40.0, 180.0, 960.0, 540.0, 18.0], [1440.0, 900.0], 1.5),
            Some(VideoFrame {
                x: 60.0,
                y: 270.0,
                width: 1440.0,
                height: 810.0,
                radius: 27.0,
            })
        );
    }

    #[test]
    fn summaries_compare_presented_frames_with_the_clip_rate() {
        let summary = Summary {
            renderer: Some("AMD".to_owned()),
            path: PresentationPath::OpenGlUnderlay,
            fallback: None,
            first_frame: None,
            compositor_presented: None,
            compositor_discarded: None,
            video_frames: 240,
            dynamic_range: None,
            preferred_hdr_peak: None,
            hdr_output: false,
            played: Duration::from_secs(10),
            fps: Some(24.0),
            presented: 239,
            ui_frames: 600,
            dropped: 1,
            decoder_dropped: 0,
            delayed: 0,
            render_failures: 0,
            slowest_render: Duration::from_millis(2),
            hardware_decoder: None,
        };

        let text = summary.to_string();

        assert!(text.contains("239 of 240 expected"));
        assert!(text.contains("dropped: output 1, decoder 0, delayed 0"));
    }
}
