use std::{
    fs::File,
    io::{self, BufWriter},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use satra_player::PlayerSnapshot;
use satra_present::{DesktopPresenter, PresentationPath, PresenterStatistics};
#[cfg(target_os = "linux")]
use satra_present::{
    subsurface::WaylandFeedback,
    wayland::{WaylandProbeError, WaylandReport, probe},
};
use slint::{PlatformError, Rgba8Pixel, SharedPixelBuffer, Window};

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("taking the window snapshot failed: {0}")]
    Snapshot(PlatformError),
    #[error("creating {path} failed: {source}")]
    Create { path: PathBuf, source: io::Error },
    #[error("encoding the PNG failed: {0}")]
    Encode(#[from] png::EncodingError),
    #[error("playback never started, so no frame statistics exist")]
    NeverStarted,
}

#[derive(Clone, Debug)]
struct Outcome {
    path: PresentationPath,
    played: Duration,
    fps: Option<f64>,
    first_frame: Option<Duration>,
    #[cfg(target_os = "linux")]
    feedback: Option<WaylandFeedback>,
    #[cfg(target_os = "linux")]
    preferred_hdr_peak: Option<u32>,
    #[cfg(target_os = "linux")]
    hdr_output: bool,
    statistics: PresenterStatistics,
    dropped: u64,
    decoder_dropped: u64,
    delayed: u64,
    mistimed: u64,
    hardware_decoder: Option<String>,
    video_size: Option<(u32, u32)>,
}

pub struct SpikeReport {
    created: Instant,
    renderer: Option<String>,
    fallback: Option<String>,
    #[cfg(target_os = "linux")]
    wayland: Option<Result<WaylandReport, WaylandProbeError>>,
    load_submitted: Option<Instant>,
    outcome: Option<Outcome>,
    screenshot: Option<Result<PathBuf, ReportError>>,
    controls: Vec<(Duration, bool)>,
}

impl Default for SpikeReport {
    fn default() -> Self {
        Self {
            created: Instant::now(),
            renderer: None,
            fallback: None,
            #[cfg(target_os = "linux")]
            wayland: None,
            load_submitted: None,
            outcome: None,
            screenshot: None,
            controls: Vec::new(),
        }
    }
}

fn encode_png(path: &Path, shot: &SharedPixelBuffer<Rgba8Pixel>) -> Result<(), ReportError> {
    let file = File::create(path).map_err(|source| ReportError::Create {
        path: path.to_owned(),
        source,
    })?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), shot.width(), shot.height());

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);

    let mut writer = encoder.write_header()?;

    writer.write_image_data(shot.as_bytes())?;
    writer.finish()?;
    Ok(())
}

impl SpikeReport {
    #[cfg(target_os = "linux")]
    pub fn probe_wayland(&mut self, window: &Window) {
        self.wayland = Some(probe(window));
    }

    #[cfg(not(target_os = "linux"))]
    pub fn probe_wayland(&mut self, _window: &Window) {}

    pub fn controls_changed(&mut self, visible: bool) {
        self.controls.push((self.created.elapsed(), visible));
    }

    pub fn mark_load(&mut self) {
        self.load_submitted = Some(Instant::now());
    }

    pub fn finish(&mut self, snapshot: &PlayerSnapshot, presenter: &DesktopPresenter) {
        self.renderer = presenter.renderer_name();

        let first_frame = presenter
            .first_video_frame()
            .zip(self.load_submitted)
            .map(|(frame, load)| frame.saturating_duration_since(load));
        #[cfg(target_os = "linux")]
        let mut preferred_hdr_peak = None;
        #[cfg(target_os = "linux")]
        let mut hdr_output = false;

        #[cfg(target_os = "linux")]
        {
            self.fallback = presenter.fallback().map(ToString::to_string);
            if let DesktopPresenter::Wayland(presenter) = presenter {
                preferred_hdr_peak = presenter.preferred_hdr_peak();
                hdr_output = presenter.hdr_output();
            }
        }

        self.outcome = Some(Outcome {
            path: presenter.path(),
            played: snapshot.position,
            fps: snapshot.statistics.container_fps,
            first_frame,
            #[cfg(target_os = "linux")]
            feedback: presenter.wayland_feedback(),
            #[cfg(target_os = "linux")]
            preferred_hdr_peak,
            #[cfg(target_os = "linux")]
            hdr_output,
            statistics: presenter.statistics(),
            dropped: snapshot.statistics.dropped_frames,
            decoder_dropped: snapshot.statistics.decoder_dropped_frames,
            delayed: snapshot.statistics.delayed_frames,
            mistimed: snapshot.statistics.mistimed_frames,
            hardware_decoder: snapshot.hardware_decoder.clone(),
            video_size: snapshot
                .video
                .as_ref()
                .map(|video| (video.width, video.height)),
        });
    }

    pub fn save_screenshot(
        &mut self,
        path: &Path,
        shot: Result<SharedPixelBuffer<Rgba8Pixel>, PlatformError>,
    ) {
        let saved = shot
            .map_err(ReportError::Snapshot)
            .and_then(|shot| encode_png(path, &shot))
            .map(|()| path.to_owned());

        self.screenshot = Some(saved);
    }

    pub fn print(&self) {
        println!(
            "renderer: {}",
            self.renderer.as_deref().unwrap_or("unknown")
        );
        if let Some(reason) = &self.fallback {
            println!("OpenGL fallback: {reason}");
        }
        #[cfg(target_os = "linux")]
        match &self.wayland {
            Some(Ok(report)) => {
                let support = report.subsurface_support();

                println!("wayland: {support:?}");
                println!(
                    "wayland subsurface path available: {}",
                    support.subsurface_path_available()
                );
                println!(
                    "wayland HDR path available: {}",
                    support.hdr_path_available()
                );
            }
            Some(Err(error)) => println!("wayland: probe failed: {error}"),
            None => {}
        }
        if let Some(outcome) = &self.outcome {
            println!("presenter: {:?}", outcome.path);
            println!(
                "video: {:?} at {:?} fps, hardware decoder {}",
                outcome.video_size,
                outcome.fps,
                outcome.hardware_decoder.as_deref().unwrap_or("none")
            );
            println!(
                "frames: submitted {} over {:.2} s of playback, ui frames {}",
                outcome.statistics.video_frames,
                outcome.played.as_secs_f64(),
                outcome.statistics.ui_frames,
            );
            println!(
                "first frame after load: {}",
                outcome.first_frame.map_or_else(
                    || "none".into(),
                    |elapsed| { format!("{:.1} ms", elapsed.as_secs_f64() * 1000.0) }
                ),
            );
            #[cfg(target_os = "linux")]
            if outcome.path == PresentationPath::WaylandSubsurface {
                println!(
                    "Wayland compositor preferred HDR peak: {:?} nits, video HDR10: {}",
                    outcome.preferred_hdr_peak, outcome.hdr_output,
                );
                if let Some(feedback) = outcome.feedback {
                    println!(
                        "Wayland feedback: {} presented, {} discarded",
                        feedback.presented, feedback.discarded,
                    );
                }
            }
            println!(
                "mpv drops: vo {} decoder {} delayed {} mistimed {}",
                outcome.dropped, outcome.decoder_dropped, outcome.delayed, outcome.mistimed
            );
            println!(
                "presenter: slowest render {:.2} ms, render failures {}, redraw requests {}",
                outcome.statistics.slowest_render.as_secs_f64() * 1000.0,
                outcome.statistics.render_failures,
                outcome.statistics.redraw_requests
            );
        }
        for (at, visible) in &self.controls {
            println!(
                "controls {} at {:.2} s",
                if *visible { "shown" } else { "hidden" },
                at.as_secs_f64()
            );
        }
        match &self.screenshot {
            Some(Ok(path)) => println!("screenshot: {}", path.display()),
            Some(Err(error)) => println!("screenshot: failed: {error}"),
            None => {}
        }
    }

    pub fn take_failure(&mut self) -> Option<ReportError> {
        if self
            .outcome
            .as_ref()
            .is_some_and(|outcome| outcome.first_frame.is_none())
        {
            return Some(ReportError::NeverStarted);
        }
        match self.screenshot.take() {
            Some(Err(error)) => Some(error),
            other => {
                self.screenshot = other;
                None
            }
        }
    }
}
