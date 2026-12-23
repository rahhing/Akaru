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
    BingeCountdown, NextAction, PlaybackPreferences, ResolvedNext, automatic_skip,
    link::{DriftCorrection, LINK_SCHEME, LinkPlayback, PlaybackSample, RemoteCommand},
    streaming::TorrentSession,
};
use akaru_focus::{Flow, Focus, ItemKey, Row, RowId, Target};
use akaru_player::{
    Completion, PlaybackPhase, PlayerCommand, PlayerError, PlayerEvent, PlayerSession,
    PlayerSnapshot, PreviewFrame, ProtocolStream, SeekMode, SeekTarget, SessionConfig,
    ShaderPreset, StartupProfile, ThumbnailRequest, TrackTarget, VideoFit,
    display::DynamicRange,
    keymap::{PlayerAction, PlayerKeymap},
    markers::{self, SeekSegment as CoreSegment},
    shaders::{BuiltinShaderPreset, OFF, SHADER_PRESETS},
    tracks::{Track, TrackKind},
};
use akaru_present::{
    DesktopPresenter, DesktopPresenterError, FrostRegion, PresentationPath, PresenterPreference,
};
use parking_lot::RwLock;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer,
    TimerMode, VecModel,
};

use super::{Command, Context, Controller};
use crate::{
    AppWindow, FocusState, Ids, MenuRow, SeekSegment, VideoData, VideoFrostRect, VideoMenuKind,
    focus::{self, PageFocus},
    keys::Pressed,
    playback::{self, Prepared, Remote, StreamItem, Timeline},
};

mod chapters;
mod labels;
mod mpris;
mod pip;
mod presence;
mod previews;
mod track_memory;
mod up_next;

const HIDE_AFTER: Duration = Duration::from_secs(1);
const REVEAL_DISTANCE: f32 = 15.0;
const FLASH_FOR: Duration = Duration::from_millis(400);
const TICK: Duration = Duration::from_millis(250);
const SHADERS_ROW: i32 = 5;
const TRACK_MEMORY_ROW: i32 = 6;
const CHAPTERS_ROW: i32 = 7;
const PICTURE_ROW: i32 = 8;
const WARM_UP: Duration = Duration::from_millis(500);
const STILL_SIZE: (u32, u32) = (1920, 1080);
const STILL_WAIT: Duration = Duration::from_secs(10);
const FRAME_WAIT: Duration = Duration::from_secs(10);
const CONTROL_KEYS: [i32; 10] = [0, 1, 2, 3, 4, 5, 6, PICTURE_IN_PICTURE, 7, 8];
const BACK: i32 = 0;
const PLAY: i32 = 1;
const PREVIOUS: i32 = 2;
const NEXT: i32 = 3;
const VOLUME: i32 = 4;
const SUBTITLES: i32 = 5;
const AUDIO: i32 = 6;
const FULLSCREEN: i32 = 7;
const SETTINGS: i32 = 8;
const SKIP_MARKER: i32 = 9;
const PLAY_NEXT: i32 = 10;
const CANCEL_NEXT: i32 = 11;
const PICTURE_IN_PICTURE: i32 = 12;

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
    report: RefCell<Report>,
    seeks: Arc<AtomicU8>,
    torrent: OnceCell<Arc<TorrentSession>>,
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
    pub fn start(_ui: &AppWindow) -> Result<Rc<Self>, PlayerSetupError> {
        let seeks = Arc::new(AtomicU8::new(0));
        let session = Arc::new(PlayerSession::start(config(
            StartupProfile::render_api(),
            seeks.clone(),
        ))?);

        Ok(Rc::new(Self {
            session,
            presenter: RefCell::default(),
            attaching: Cell::new(false),
            attach_error: RefCell::new(None),
            current: Rc::new(RefCell::new(Weak::new())),
            report: RefCell::new(Report::default()),
            seeks,
            torrent: OnceCell::new(),
            link: OnceCell::new(),
        }))
    }

    fn register_torrent(&self, torrent: &Arc<TorrentSession>) -> Result<(), PlayerSetupError> {
        if self.torrent.get().is_none() {
            torrent
                .register_protocol(&self.session)
                .map_err(PlayerSetupError::TorrentProtocol)?;

            let _ = self.torrent.set(torrent.clone());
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
                && !snapshot.paused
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

    fn install_presenter(&self, ui: &AppWindow, presenter: DesktopPresenter) {
        let dispatch = self.current.clone();

        presenter.set_visible(false);
        presenter.on_frame(move || {
            if let Some(controller) = dispatch.borrow().upgrade() {
                controller.sync();
            }
        });

        let video = ui.global::<VideoData>();
        let presenter = Rc::new(presenter);
        let weak = Rc::downgrade(&presenter);
        let update_frost = move |regions: ModelRc<VideoFrostRect>| {
            if let Some(presenter) = weak.upgrade() {
                let regions: Vec<_> = regions
                    .iter()
                    .filter(|region| {
                        region.width > 0.0 && region.height > 0.0 && region.strength > 0.0
                    })
                    .map(|region| FrostRegion {
                        x: region.x,
                        y: region.y,
                        width: region.width,
                        height: region.height,
                        radius: region.radius,
                        scale: region.scale,
                        strength: region.strength,
                    })
                    .collect();

                presenter.set_frost_regions((!regions.is_empty()).then(|| regions.into()));
            }
        };

        update_frost(video.get_frost_regions());
        if presenter.path() != PresentationPath::Software {
            video.on_frost_changed(update_frost);
        }

        let weak = ui.as_weak();

        presenter.on_software_frame(move |image| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<VideoData>().set_still(image);
            }
        });

        self.presenter.replace(Some(presenter));
    }

    fn try_software(&self, ui: &AppWindow) {
        let Some(presenter) = self.presenter() else {
            return;
        };

        if presenter.path() != PresentationPath::OpenGlUnderlay || presenter.failure().is_none() {
            return;
        }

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

        data.set_subsurface(presenter.path() == PresentationPath::WaylandSubsurface);

        let details = controller
            .ctx
            .app
            .settings()
            .is_ok_and(|settings| settings.player.show_video_details);

        data.set_diagnostics(
            if details {
                self.diagnostics()
            } else {
                String::new()
            }
            .into(),
        );
        presenter.set_visible(true);

        let weak = Rc::downgrade(&controller);

        presenter.when_ready(move || {
            if let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) {
                controller.load_part(controller.part.get());
            }
        });
    }

    fn redraws_with_video(&self) -> bool {
        self.presenter()
            .is_some_and(|presenter| presenter.path() == PresentationPath::OpenGlUnderlay)
    }

    fn diagnostics(&self) -> String {
        let Some(presenter) = self.presenter() else {
            return String::new();
        };
        let path = match presenter.path() {
            PresentationPath::WaylandSubsurface => "Wayland subsurface",
            PresentationPath::OpenGlUnderlay => "OpenGL underlay",
            PresentationPath::Software => "Software video",
            _ => "Desktop video",
        };

        #[cfg(target_os = "linux")]
        if let Some(reason) = presenter.fallback() {
            return format!("{path} · {reason}");
        }

        path.to_owned()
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
            fullscreen: ui.window().is_fullscreen(),
            maximized: ui.window().is_maximized(),
        }
    }

    fn restore(self, ui: &AppWindow) {
        let window = ui.window();

        if window.is_fullscreen() != self.fullscreen {
            window.set_fullscreen(self.fullscreen);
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
    previous_entry: Cell<Option<i64>>,
    track_memory: RefCell<track_memory::Memory>,
    left: Cell<bool>,
    keymap: PlayerKeymap,
    chrome: RefCell<Chrome>,
    menu: Cell<VideoMenuKind>,
    shaders: RefCell<PlaybackShaders>,
    menu_targets: RefCell<Vec<TrackTarget>>,
    hide_timer: Timer,
    flash_timer: Timer,
    tick_timer: Timer,
    now_playing: RefCell<mpris::NowPlaying>,
    presence_artwork: RefCell<Option<(akaru_app::TitleKey, Option<String>)>>,
    tuning: RefCell<Option<tokio::task::AbortHandle>>,
    pip: RefCell<Option<pip::Pip>>,
    #[cfg(target_os = "macos")]
    pip_restored: Cell<bool>,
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
    let live = prepared.live.is_some();

    data.set_live(live);
    data.set_trailer(prepared.trailer.is_some());
    data.set_can_seek(!live);

    let stream_next = prepared
        .streaming
        .as_ref()
        .is_some_and(|stream| stream.item.next_card().is_some());

    data.set_can_advance(live || prepared.remote.is_some() || stream_next);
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
        previews::PreviewUpdate::Frame(frame) => {
            show_preview(data, &frame);
            data.set_thumbnails_ready(true);
        }
    }
}

fn show_preview(data: &VideoData<'_>, frame: &PreviewFrame) {
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &frame.image.pixels,
        frame.image.width,
        frame.image.height,
    );

    data.set_preview_image(Image::from_rgba8(buffer));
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

fn track_label(track: &Track) -> String {
    let title = track.title.clone().filter(|title| !title.is_empty());
    let language = track
        .language
        .clone()
        .filter(|language| !language.is_empty());

    match (title, language) {
        (Some(title), Some(language)) => format!("{title} ({language})"),
        (Some(title), None) => title,
        (None, Some(language)) => language,
        (None, None) => format!("Track {}", track.id.0),
    }
}

fn track_detail(track: &Track) -> String {
    [
        track.codec.clone(),
        track.channels.map(|channels| format!("{channels} ch")),
        track.is_forced.then(|| "forced".to_owned()),
        track.is_external.then(|| "external".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub fn menu_rows(snapshot: &PlayerSnapshot, kind: TrackKind) -> (Vec<MenuRow>, Vec<TrackTarget>) {
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    let tracks: Vec<&Track> = snapshot.tracks_of(kind).collect();

    if kind == TrackKind::Subtitle {
        rows.push(MenuRow {
            key: 0,
            label: "Off".into(),
            detail: SharedString::new(),
            selected: !tracks.iter().any(|track| track.is_selected),
            heading: false,
        });
        targets.push(TrackTarget::Off);
    }

    for track in tracks {
        rows.push(MenuRow {
            key: i32::try_from(targets.len()).unwrap_or_default(),
            label: track_label(track).into(),
            detail: track_detail(track).into(),
            selected: track.is_selected,
            heading: false,
        });
        targets.push(TrackTarget::Track(track.id));
    }

    (rows, targets)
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
        let (session, host) = match surface {
            Surface::Live(host) => (host.session.clone(), Some(host)),
            #[cfg(test)]
            Surface::Headless => (
                Arc::new(PlayerSession::start(config(
                    StartupProfile::headless(),
                    seeks.clone(),
                ))?),
                None,
            ),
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

        let timeline = reporting.then(|| Timeline::new(ctx, &playback)).flatten();
        let part = playback.initial_part;
        let series = playback.series.as_str().into();
        let episode = playback.episode.as_str().into();

        let controller = Rc::new_cyclic(|me: &Weak<Self>| Self {
            entry_mode: WindowMode::capture(ui),
            ctx: ctx.clone(),
            me: me.clone(),
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_player()))),
            controls_row: focus::row(ids.get_player_controls_row()),
            menu_row: focus::row(ids.get_player_menu_row()),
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
            previous_entry: Cell::new(None),
            track_memory: RefCell::default(),
            left: Cell::new(false),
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
            menu_targets: RefCell::new(Vec::new()),
            hide_timer: Timer::default(),
            flash_timer: Timer::default(),
            tick_timer: Timer::default(),
            now_playing: RefCell::default(),
            presence_artwork: RefCell::default(),
            tuning: RefCell::default(),
            pip: RefCell::default(),
            #[cfg(target_os = "macos")]
            pip_restored: Cell::new(false),
        });
        let data = ui.global::<VideoData>();

        data.set_series_title(series);
        data.set_episode_title(episode);
        data.set_controls_visible(true);
        data.set_flash_visible(false);
        data.set_menu(VideoMenuKind::None);
        data.set_fullscreen(controller.entry_mode.fullscreen);
        data.set_thumbnails_ready(false);
        data.set_still(Image::default());
        data.set_status("Loading…".into());
        data.set_subsurface(false);
        data.set_diagnostics("".into());
        up_next::clear(&data);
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
        controller.connect(ui);
        controller.rebuild(false);

        if let Some(host) = &controller.host {
            *host.current.borrow_mut() = Rc::downgrade(&controller);
            *host.report.borrow_mut() = Report::default();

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
            controller.load_part(part);
        }

        let ticking = Rc::downgrade(&controller);

        controller
            .tick_timer
            .start(TimerMode::Repeated, TICK, move || {
                if let Some(controller) = ticking.upgrade() {
                    controller.tick();
                }
            });
        controller.restart_hide_timer();

        Ok(controller)
    }

    fn load_part(&self, index: usize) {
        self.load_part_at(index, None);
    }

    fn load_part_at(&self, index: usize, position: Option<Duration>) {
        if self.failure_shown.get() {
            self.ctx.failure.clear(&self.ctx);
        }
        self.previous_entry
            .set(self.session.snapshot().playlist_entry_id);
        self.failure_shown.set(false);

        let playback = self.playback.borrow();
        let mut media = playback.parts[index].source.clone();

        if let Some(position) = position {
            media = media.starting_at(position);
        }
        if self.host.is_some() {
            media
                .file_options
                .push(("pause".to_owned(), "no".to_owned()));
        }

        let previews = previews::Previews::open(
            &self.ctx.storyboards,
            &self.ctx.runtime,
            &playback,
            index,
            &playback.parts[index].source,
            self.host.is_none(),
        );

        self.part.set(index);
        self.selected.set(false);
        self.binge.borrow_mut().last_auto_skip = None;
        self.track_memory
            .replace(track_memory::Memory::load(&playback));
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

        data.on_back(with(|controller| controller.ctx.back()));
        data.on_toggle_pause(with(|controller| {
            controller.apply(PlayerAction::TogglePause)
        }));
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
            controller.step_live_channel(-1);
        }));
        data.on_cancel_next(with(Self::cancel_next));

        let weak = Rc::downgrade(self);

        data.on_set_volume(move |volume| {
            if let Some(controller) = weak.upgrade() {
                controller.send(PlayerCommand::SetVolume(f64::from(volume)));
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

        if playback.trailer.is_some() {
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
                                || controller.ctx.offline.get())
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
        if self.playback.borrow().trailer.is_some() {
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
        if self.ctx.offline.get() || !item.target.available(&self.ctx.app) {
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
                    if controller.ctx.offline.get() || !target.available(&controller.ctx.app) {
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

            data.set_series_title(prepared.series.as_str().into());
            data.set_episode_title(prepared.episode.as_str().into());
            publish_kind(&data, &prepared);
            data.set_skip_label("".into());
            up_next::clear(&data);
        }

        self.ctx.presence.clear();
        self.timeline.replace(timeline);
        self.playback.replace(prepared);
        self.restore_shader();
        if self.menu_open() {
            self.close_menu();
        }
        self.binge.replace(Binge::default()).invalidate();
        self.now_playing.borrow_mut().change_track();

        self.load_part(part);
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
        let ended =
            snapshot.phase == PlaybackPhase::Ended && self.part.get() + 1 == playback.parts.len();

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
                (snapshot.paused || snapshot.buffering) && !ended,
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
                    card.publish(&data, &ui.global::<crate::SettingsData>());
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

        let mut rows = values
            .into_iter()
            .enumerate()
            .filter(|(index, _)| *index != 4 || preferences.force_opengl)
            .map(|(index, (label, selected))| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: label.into(),
                detail: if selected { "On".into() } else { "Off".into() },
                selected,
                heading: false,
            })
            .collect::<Vec<_>>();

        rows.push(MenuRow {
            key: SHADERS_ROW,
            label: "Shaders".into(),
            detail: if self.shaders_supported() {
                self.shaders.borrow().preset.name.into()
            } else {
                "Not available".into()
            },
            selected: false,
            heading: false,
        });

        rows.push(MenuRow {
            key: PICTURE_ROW,
            label: "Picture".into(),
            detail: self.ctx.video_fit.get().label().into(),
            selected: false,
            heading: false,
        });

        let playback = self.playback.borrow();

        if playback.shader_preferences().is_some() {
            let enabled = self.track_memory.borrow().saved.is_some();

            rows.push(MenuRow {
                key: TRACK_MEMORY_ROW,
                label: if playback.episode.is_empty() {
                    "Remember tracks for this title"
                } else {
                    "Remember tracks for this show"
                }
                .into(),
                detail: if enabled { "On" } else { "Off" }.into(),
                selected: enabled,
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
        data.set_menu_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }

    fn shaders_supported(&self) -> bool {
        self.host
            .as_ref()
            .and_then(|host| host.presenter())
            .is_none_or(|presenter| presenter.path() != PresentationPath::Software)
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
            self.ctx.toast("Shaders need hardware video. Turn it on in Settings.");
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
        drop(self.session.send(command));
    }

    fn rebuild(&self, menu: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let mut controls = CONTROL_KEYS.to_vec();

        if !data.get_skip_label().is_empty() {
            controls.push(SKIP_MARKER);
        }
        if !data.get_up_next().is_empty() {
            controls.extend([PLAY_NEXT, CANCEL_NEXT]);
        }

        let mut rows = vec![Row::new(
            self.controls_row,
            Flow::Horizontal,
            focus::keyed(controls),
        )];

        if menu {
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

    fn apply(&self, action: PlayerAction) {
        let snapshot = self.session.snapshot();

        if let Some(command) = action.player_command(&snapshot) {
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
                self.toggle_pip();
                self.set_fullscreen(&ui, true);
            }
            PlayerAction::ToggleFullscreen => {
                self.set_fullscreen(&ui, !ui.window().is_fullscreen())
            }
            PlayerAction::Escape if self.pip_compact() => self.toggle_pip(),
            PlayerAction::Escape if self.player_fullscreen(&ui) => self.set_fullscreen(&ui, false),
            PlayerAction::Escape => self.ctx.back(),
            PlayerAction::CycleSubtitle | PlayerAction::CycleAudio => self.show_controls(),
            PlayerAction::ToggleShader => self.toggle_shader(),
            PlayerAction::NextEpisode if self.step_live_channel(1) => {}
            PlayerAction::PreviousEpisode if self.step_live_channel(-1) => {}
            PlayerAction::NextEpisode if self.playback.borrow().remote.is_some() => {
                self.play_next();
            }
            PlayerAction::PreviousEpisode | PlayerAction::NextEpisode => {
                self.ctx.toast("There is no other episode.");
            }
            PlayerAction::TogglePictureInPicture => self.toggle_pip(),
            PlayerAction::CharacterStrip => {
                self.ctx.toast("The character list isn’t available yet")
            }
            _ => self.show_controls(),
        }
    }

    fn player_fullscreen(&self, ui: &AppWindow) -> bool {
        !self.entry_mode.fullscreen && ui.window().is_fullscreen()
    }

    fn set_fullscreen(&self, ui: &AppWindow, fullscreen: bool) {
        if !fullscreen && !self.entry_mode.fullscreen {
            self.entry_mode.restore(ui);
        } else {
            ui.window().set_fullscreen(fullscreen);
            ui.global::<VideoData>().set_fullscreen(fullscreen);
        }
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

        self.hide_timer
            .start(TimerMode::SingleShot, HIDE_AFTER, move || {
                if let Some(controller) = me.upgrade() {
                    controller.hide_controls();
                }
            });
    }

    fn hide_controls(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let keyboard = ui.global::<FocusState>().get_visible();
        let busy = self.session.snapshot().paused || self.menu.get() != VideoMenuKind::None;

        if busy || keyboard {
            self.restart_hide_timer();
            return;
        }

        {
            let mut chrome = self.chrome.borrow_mut();

            chrome.visible = false;
            chrome.anchor = chrome.pointer;
        }

        ui.global::<VideoData>().set_controls_visible(false);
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

        let chapter = {
            let chrome = self.chrome.borrow();
            let index = chrome.spans.partition_point(|span| span.end <= at);
            chrome
                .spans
                .get(index)
                .map(|span| span.label.clone())
                .unwrap_or_default()
        };

        data.set_preview_time(format_time(at).into());
        data.set_preview_chapter(chapter.into());

        if let Some(previews) = self.previews.borrow_mut().as_mut() {
            apply_preview(&data, previews.hover(at));
        }
    }

    fn hover_ended(&self) {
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
        if let Some(ui) = self.ctx.ui.upgrade() {
            apply_preview(&ui.global::<VideoData>(), previews.refresh());
        }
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

        if kind == VideoMenuKind::Settings {
            self.menu.set(kind);
            data.set_menu(kind);
            self.sync_preferences(&data);
            self.rebuild(true);
            self.show_controls();
            return;
        }

        let (rows, targets) = if kind == VideoMenuKind::Chapters {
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
                    detail: format_time(span.start).into(),
                    selected: span.start <= position && position < span.end,
                    heading: false,
                })
                .collect::<Vec<_>>();

            chrome.chapter_targets = chrome.spans.iter().map(|span| span.start).collect();
            (rows, vec![])
        } else if kind == VideoMenuKind::Shaders {
            self.shader_menu_rows()
        } else if kind == VideoMenuKind::Picture {
            self.fit_menu_rows()
        } else {
            let track_kind = if kind == VideoMenuKind::Subtitles {
                TrackKind::Subtitle
            } else {
                TrackKind::Audio
            };

            menu_rows(&self.session.snapshot(), track_kind)
        };
        let selected = rows.iter().position(|row| row.selected).unwrap_or_default();

        *self.menu_targets.borrow_mut() = targets;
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

    fn fit_menu_rows(&self) -> (Vec<MenuRow>, Vec<TrackTarget>) {
        let active = self.ctx.video_fit.get();
        let rows = VideoFit::ALL
            .iter()
            .enumerate()
            .map(|(index, fit)| MenuRow {
                key: i32::try_from(index).unwrap_or_default(),
                label: fit.label().into(),
                detail: fit.detail().into(),
                selected: active == *fit,
                heading: false,
            })
            .collect();

        (rows, Vec::new())
    }

    fn restore_fit(&self) {
        let fit = self.ctx.video_fit.get();

        if fit != VideoFit::default() {
            self.send(PlayerCommand::SetVideoFit(fit));
        }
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

    fn shader_menu_rows(&self) -> (Vec<MenuRow>, Vec<TrackTarget>) {
        let active = self.shaders.borrow().preset.id;
        let rows = SHADER_PRESETS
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
            .collect();

        (rows, Vec::new())
    }

    fn close_menu(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let opened = std::mem::take(&mut *self.menu_targets.borrow_mut());
        let control = match self.menu.get() {
            VideoMenuKind::Audio => AUDIO,
            VideoMenuKind::Settings
            | VideoMenuKind::Shaders
            | VideoMenuKind::Picture
            | VideoMenuKind::Chapters => SETTINGS,
            _ => SUBTITLES,
        };

        self.menu.set(VideoMenuKind::None);
        ui.global::<VideoData>().set_menu(VideoMenuKind::None);
        self.rebuild(false);

        if !opened.is_empty() || control == SETTINGS {
            let mut focus = self.focus.borrow_mut();

            let content = focus.content();

            focus.focus_on(Target::item(
                content,
                self.controls_row,
                ItemKey(u64::from(control.unsigned_abs())),
            ));
            focus.sync(&ui);
        }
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
                return;
            }
            VideoMenuKind::Settings => {
                if key == CHAPTERS_ROW {
                    self.open_menu(VideoMenuKind::Chapters);
                } else if key == TRACK_MEMORY_ROW {
                    self.toggle_tracks();
                } else if key == PICTURE_ROW {
                    self.open_menu(VideoMenuKind::Picture);
                } else if key == SHADERS_ROW {
                    if self.shaders_supported() {
                        self.open_menu(VideoMenuKind::Shaders);
                    } else {
                        self.ctx.toast("Shaders need hardware video. Turn it on in Settings.");
                    }
                } else {
                    self.toggle_preference(key);
                }
                return;
            }
            VideoMenuKind::Shaders => {
                if let Some(preset) = usize::try_from(key)
                    .ok()
                    .and_then(|index| SHADER_PRESETS.get(index))
                {
                    self.pick_shader(preset, true);
                }

                self.return_to_settings(SHADERS_ROW);
                return;
            }
            VideoMenuKind::Picture => {
                if let Some(fit) = usize::try_from(key)
                    .ok()
                    .and_then(|index| VideoFit::ALL.get(index).copied())
                {
                    self.ctx.video_fit.set(fit);
                    self.send(PlayerCommand::SetVideoFit(fit));
                }

                self.return_to_settings(PICTURE_ROW);
                return;
            }
            _ => {}
        }

        let kind = if self.menu.get() == VideoMenuKind::Audio {
            TrackKind::Audio
        } else {
            TrackKind::Subtitle
        };
        let target = usize::try_from(key)
            .ok()
            .and_then(|index| self.menu_targets.borrow().get(index).copied());

        if let Some(target) = target {
            self.remember_choice(kind, target, &self.session.snapshot());
            self.send(PlayerCommand::SelectTrack { kind, target });
        }

        self.close_menu();
    }

    fn control(&self, key: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        match key {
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
            SKIP_MARKER => self.send(PlayerCommand::SkipMarker),
            PLAY_NEXT => self.play_next(),
            CANCEL_NEXT => self.cancel_next(),
            _ => {}
        }
    }

    pub fn sync(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();
        let snapshot = self.session.snapshot();
        let playback = self.playback.borrow();
        let uri = &playback.parts[self.part.get()].source.uri;
        let live = playback.live.is_some();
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
            PlaybackPhase::Idle | PlaybackPhase::Loading => "Loading…",
            PlaybackPhase::Failed => "Couldn’t play this file",
            PlaybackPhase::Ready | PlaybackPhase::Ended if snapshot.buffering => "Buffering…",
            _ => "",
        };

        data.set_status(status.into());
        data.set_paused(snapshot.paused);
        data.set_progress(fraction(snapshot.position));
        data.set_buffered(fraction(snapshot.buffered_until.unwrap_or_default()));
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
        data.set_muted(snapshot.muted);
        data.set_volume(snapshot.volume as f32);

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

            let mut chrome = self.chrome.borrow_mut();

            chrome.segments = Some(Arc::clone(&snapshot.segments));
            chrome.spans = spans;
        }

        if self.host.is_none() && !duration.is_zero() {
            self.request_still(duration);
        }
    }

    fn tick(&self) {
        if self.left.get() {
            return;
        }

        let snapshot = self.session.snapshot();
        let index = self.part.get();
        let playback = self.playback.borrow();

        let part = &playback.parts[index];
        let current = snapshot.path.as_deref() == Some(&part.source.uri);

        if snapshot.phase == PlaybackPhase::Failed
            && (current
                || (snapshot.playlist_entry_id.is_some()
                    && snapshot.playlist_entry_id != self.previous_entry.get()))
            && !self.failure_shown.replace(true)
        {
            crate::playback_failure::stopped(&self.ctx, &playback, index, snapshot.position);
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

            let remote = playback.remote.as_ref();

            if let Some(remote) = remote
                && snapshot.phase == PlaybackPhase::Ready
                && !snapshot.tracks.is_empty()
                && !self.selected.replace(true)
            {
                remote.apply_selection(&self.session, &snapshot);
            }
            if snapshot.phase == PlaybackPhase::Ready && !snapshot.tracks.is_empty() {
                self.restore_tracks(&snapshot);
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

            if timeline.is_some() && snapshot.phase == PlaybackPhase::Ended {
                if index + 1 < playback.parts.len() {
                    self.load_part(index + 1);
                } else if let Some(timeline) = timeline.as_mut() {
                    timeline.finish(true);
                }
            } else if matches!(
                snapshot.phase,
                PlaybackPhase::Failed | PlaybackPhase::Condemned | PlaybackPhase::Closed
            ) && let Some(timeline) = timeline.as_mut()
            {
                timeline.finish(false);
            }
        }

        if snapshot.phase == PlaybackPhase::Ended && index + 1 == playback.parts.len() {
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

        match &self.host {
            Some(host) => {
                host.mark_baseline(&snapshot);

                if !host.redraws_with_video() || self.pip_native() {
                    self.sync();
                }

                if let Some(ui) = self.ctx.ui.upgrade() {
                    host.try_software(&ui);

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
        let Some(host) = &self.host else {
            self.ctx.toast("Picture in picture doesn’t work here.");
            return;
        };
        let snapshot = self.session.snapshot();
        let video = pip::video_size(&snapshot);

        if self.menu_open() {
            self.close_menu();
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
        match pip::Compact::enter(ui, pip::aspect(video)) {
            Some(compact) => {
                self.pip.replace(Some(pip::Pip::Compact(compact)));
                self.show_controls();
            }
            None => self.ctx.toast("Picture in picture doesn’t work here."),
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
            pip::Pip::Compact(compact) => compact.exit(&ui),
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

            #[cfg(not(target_os = "macos"))]
            let _ = active;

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
        self.show_controls();

        if self.menu_open() || ui.global::<FocusState>().get_visible() {
            return None;
        }

        let action = pressed
            .chord()
            .and_then(|chord| self.keymap.resolve(chord))?;

        self.apply(action);
        Some(true)
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        if focus.row == self.menu_row {
            self.pick(focus::item_value(focus));
        } else {
            self.control(focus::item_value(focus));
        }

        true
    }

    fn back(&self) -> bool {
        if self.menu_open() {
            self.close_menu();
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

    fn leave(&self) {
        let pip = self.pip.borrow_mut().take();

        if let Some(pip) = pip {
            self.end_pip(pip);
        }

        self.left.set(true);
        self.ctx.presence.clear();
        self.ctx.power.player(false, false);

        self.now_playing.borrow_mut().change_track();

        self.binge.borrow_mut().invalidate();
        if let Some(ui) = self.ctx.ui.upgrade() {
            up_next::clear(&ui.global::<VideoData>());
        }
        if let Some(task) = self.tuning.borrow_mut().take() {
            task.abort();
        }

        let playback = self.playback.borrow();

        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            let snapshot = self.session.snapshot();
            let index = self.part.get();
            let part = &playback.parts[index];

            timeline.observe(playback.remote.as_ref(), part, &snapshot, false);
            timeline.finish(
                index + 1 == playback.parts.len()
                    && snapshot.phase == PlaybackPhase::Ended
                    && snapshot.path.as_deref() == Some(&part.source.uri),
            );
        }

        self.capture_resume_frame(&playback);
        self.send(PlayerCommand::Stop);
        self.tick_timer.stop();
        self.hide_timer.stop();
        self.previews.take();
        self.chrome.borrow_mut().still_request = None;

        if let Some(presenter) = self.host.as_ref().and_then(|host| host.presenter()) {
            presenter.set_visible(false);
        }

        if let Some(ui) = self.ctx.ui.upgrade() {
            self.entry_mode.restore(&ui);

            let video = ui.global::<VideoData>();

            video.set_menu(VideoMenuKind::None);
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
