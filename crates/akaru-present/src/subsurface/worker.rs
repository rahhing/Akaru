use std::{
    ptr::NonNull,
    rc::Rc,
    sync::{
        Arc, Weak,
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

use akaru_player::{
    Completion, GlRenderContext, GlRenderOptions, GlTarget, PlayerSession,
    display::{
        ContentInfo, DisplayCapabilities, DisplayMatchSettings, DisplayMode, DolbyVisionMode,
        DynamicRange, decide,
    },
};
use wayland_client::EventQueue;

use crate::{
    frost::{FrostFrame, FrostPass, FrostRegion, VideoFrame},
    subsurface::{
        Geometry, Shared, SubsurfaceError,
        egl::EglWindow,
        protocol::{QueueState, Surface},
    },
};

const EVENT_PUMP: Duration = Duration::from_millis(10);

pub(super) fn run(
    surface: Surface,
    mut queue: EventQueue<QueueState>,
    mut state: QueueState,
    session: Weak<PlayerSession>,
    shared: &Arc<Shared>,
    signal: (SyncSender<()>, Receiver<()>),
    initialized: SyncSender<Result<String, SubsurfaceError>>,
) {
    let (wake, updates) = signal;
    let result = (|| {
        let session = session.upgrade().ok_or(SubsurfaceError::SessionClosed)?;
        let egl = EglWindow::new(&surface.child, surface.native_display)?;
        let renderer = egl.renderer();
        let software = ["llvmpipe", "softpipe", "software"]
            .iter()
            .any(|marker| renderer.to_ascii_lowercase().contains(marker));
        let options = GlRenderOptions {
            block_for_target_time: true,
            wayland_display: (!software)
                .then(|| NonNull::new(surface.native_display as *mut _))
                .flatten(),
        };

        let mut render = session
            .render_source()
            .create_gl(&|name| egl.proc_address(name), options)
            .map_err(SubsurfaceError::RenderContext)?;

        let requests = Arc::clone(shared);

        render.set_update_callback(move || {
            requests
                .redraw_requests
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

            let _ = wake.try_send(());
        });

        Ok((egl, render, renderer))
    })();

    let (egl, render) = match result {
        Ok((egl, render, renderer)) => {
            if initialized.send(Ok(renderer)).is_err() {
                return;
            }
            (egl, render)
        }
        Err(error) => {
            let _ = initialized.send(Err(error));

            return;
        }
    };
    let gl =
        Rc::new(unsafe { glow::Context::from_loader_function_cstr(|name| egl.proc_address(name)) });
    let mut worker = Worker {
        gl,
        frost: FrostPass::default(),
        frost_regions: None,
        video_frame: None,
        geometry: None,
        mapped: false,
        color: OutputColor::default(),
        first_submission: None,
        submitted: 0,
    };
    let qh = queue.handle();

    loop {
        let step = (|| {
            queue
                .dispatch_pending(&mut state)
                .map_err(SubsurfaceError::Dispatch)?;

            if let Some(color) = &surface.color {
                color.request_preferred(&mut state.color, &qh);
            }

            let _ = queue.flush();

            let control = shared.control.lock().clone();

            if control.closed {
                return Ok(false);
            }

            let Some(session) = session.upgrade() else {
                return Ok(false);
            };

            worker.frame(
                &egl, &render, &surface, &state, &session, shared, &qh, control,
            )?;

            let mut status = shared.status.lock();

            status.preferred_peak = state.color.preferred_peak;
            status.first_frame = if surface.presentation.is_some() {
                status.feedback = Some(state.feedback);
                state.feedback.first_frame
            } else {
                worker.first_submission
            };
            Ok(true)
        })();

        match step {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                let mut status = shared.status.lock();

                status.failure = Some(error);
                status.statistics.render_failures += 1;
                break;
            }
        }
        match updates.recv_timeout(EVENT_PUMP) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    drop(worker);
    drop(render);
    drop(egl);
    drop(state);
    drop(surface);

    let _ = queue.flush();
}

#[derive(Default)]
struct OutputColor {
    applied: Option<Option<u32>>,
    pending: Option<(Option<u32>, Completion<()>)>,
    needs_commit: bool,
}

impl OutputColor {
    fn synchronize(
        &mut self,
        desired: Option<u32>,
        session: &PlayerSession,
    ) -> Result<bool, SubsurfaceError> {
        if let Some((_, completion)) = &self.pending {
            if !completion.is_ready() {
                return Ok(false);
            }

            let (target, completion) = self.pending.take().expect("pending color change");

            completion
                .wait(Duration::ZERO)
                .map_err(SubsurfaceError::RenderOutput)?;
            self.applied = Some(target);
            self.needs_commit = true;
        }

        if self.applied != Some(desired) {
            self.pending = Some((desired, session.set_render_output(desired)));
            return Ok(false);
        }
        Ok(true)
    }
}

struct Worker {
    gl: Rc<glow::Context>,
    frost: FrostPass,
    frost_regions: Option<Arc<[FrostRegion]>>,
    video_frame: Option<VideoFrame>,
    geometry: Option<Geometry>,
    mapped: bool,
    color: OutputColor,
    first_submission: Option<Instant>,
    submitted: u64,
}

impl Worker {
    #[expect(clippy::too_many_arguments)]
    fn frame(
        &mut self,
        egl: &EglWindow,
        render: &GlRenderContext,
        surface: &Surface,
        state: &QueueState,
        session: &PlayerSession,
        shared: &Shared,
        queue: &wayland_client::QueueHandle<QueueState>,
        control: super::Control,
    ) -> Result<(), SubsurfaceError> {
        let desired = hdr_target(egl, state, session, &control.settings);
        let color_ready = self.color.synchronize(desired, session)?;
        let geometry_changed = self.geometry != control.geometry;
        let frost_changed = match (&self.frost_regions, &control.frost_regions) {
            (Some(current), Some(requested)) => !Arc::ptr_eq(current, requested),
            (None, None) => false,
            _ => true,
        };
        let moved = self.video_frame != control.video_frame;
        let has_update = render.update().new_frame;

        let Some(geometry) = control.geometry else {
            if self.mapped {
                surface.unmap();
                self.mapped = false;
            }
            self.geometry = None;
            self.frost_regions = None;
            self.video_frame = None;
            return skip_if_updated(render, has_update);
        };

        if !color_ready {
            return skip_if_updated(render, has_update);
        }
        if !(has_update
            || geometry_changed
            || frost_changed
            || moved
            || !self.mapped
            || self.color.needs_commit)
        {
            return Ok(());
        }

        if geometry_changed || !self.mapped {
            egl.resize(geometry.pixel_width, geometry.pixel_height);
            surface
                .viewport
                .set_destination(geometry.width, geometry.height);
        }

        let started = Instant::now();
        let next = has_update.then(|| render.next_frame()).flatten();
        let new_frame = next.is_some_and(|frame| !frame.redraw && !frame.repeat);

        render
            .render_with_format(
                GlTarget {
                    framebuffer: 0,
                    width: geometry.pixel_width,
                    height: geometry.pixel_height,
                    flip_y: true,
                },
                egl.format(),
            )
            .map_err(SubsurfaceError::RenderFrame)?;

        if control.frost_regions.is_some() || control.video_frame.is_some() {
            self.frost.draw(
                &self.gl,
                FrostFrame {
                    framebuffer: None,
                    size: [geometry.pixel_width, geometry.pixel_height],
                    origin: geometry.pixel_origin.map(|edge| edge as f32),
                    format: egl.format() as u32,
                },
                control.video_frame,
                control.frost_regions.as_deref().unwrap_or_default(),
            );
        }

        if self.color.needs_commit
            && let Some(color) = &surface.color
        {
            color.apply(desired.and(state.color.hdr_description.as_ref()));
        }
        self.submitted += u64::from(new_frame);

        if self.submitted > 0 {
            surface.request_feedback(queue, self.submitted);
        }

        egl.swap()?;
        render.report_swap();

        self.mapped = true;
        self.geometry = Some(geometry);
        self.frost_regions = control.frost_regions;
        self.video_frame = control.video_frame;
        self.color.needs_commit = false;

        let mut status = shared.status.lock();

        if new_frame {
            status.statistics.video_frames += 1;
            self.first_submission.get_or_insert_with(Instant::now);
        }
        status.statistics.slowest_render = status.statistics.slowest_render.max(started.elapsed());
        status.hdr_output = desired.is_some();
        status.fixed_picture = self.frost.failed();
        Ok(())
    }
}

fn skip_if_updated(render: &GlRenderContext, has_update: bool) -> Result<(), SubsurfaceError> {
    if has_update {
        render.skip_frame().map_err(SubsurfaceError::RenderFrame)?;
        render.report_swap();
    }
    Ok(())
}

fn hdr_target(
    egl: &EglWindow,
    state: &QueueState,
    session: &PlayerSession,
    settings: &DisplayMatchSettings,
) -> Option<u32> {
    let snapshot = session.snapshot();
    let video = snapshot.video.as_ref()?;

    let content = ContentInfo {
        width: video.width,
        height: video.height,
        frame_rate: snapshot.statistics.container_fps,
        dynamic_range: video.dynamic_range,
    };
    let mode = DisplayMode {
        width: 0,
        height: 0,
        refresh_hz: snapshot
            .statistics
            .estimated_display_fps
            .unwrap_or_default(),
    };

    hdr_output_peak(
        &content,
        video.peak_nits,
        mode,
        egl.ten_bit() && state.color.hdr_description.is_some(),
        state.color.preferred_peak,
        settings,
    )
}

fn hdr_output_peak(
    content: &ContentInfo,
    source_peak: Option<f64>,
    mode: DisplayMode,
    pq_surface: bool,
    preferred_peak: Option<u32>,
    settings: &DisplayMatchSettings,
) -> Option<u32> {
    let display = DisplayCapabilities {
        current: mode,
        modes: Vec::new(),
        hdr_supported: pq_surface && preferred_peak.is_some(),
        dolby_vision_supported: false,
        peak_nits: preferred_peak.map(f64::from),
    };
    let settings = DisplayMatchSettings {
        dolby_vision: match (content.dynamic_range, settings.dolby_vision) {
            (DynamicRange::DolbyVision { profile: 5 }, _) | (_, DolbyVisionMode::Passthrough) => {
                DolbyVisionMode::ToneMapToSdr
            }
            _ => settings.dolby_vision,
        },
        ..*settings
    };

    let decision = decide(content, &display, &settings);
    let source_peak = source_peak.unwrap_or(1000.0).clamp(100.0, 10000.0) as u32;

    decision.hdr_output.then_some(source_peak)
}

#[cfg(test)]
mod tests {
    use akaru_player::display::{ContentInfo, DisplayMatchSettings, DisplayMode, DynamicRange};

    use super::hdr_output_peak;

    #[test]
    fn hdr10_engages_for_pq_surface_with_preferred_peak() {
        let content = ContentInfo {
            width: 1920,
            height: 1080,
            frame_rate: Some(24.0),
            dynamic_range: DynamicRange::Hdr10,
        };
        let mode = DisplayMode {
            width: 2560,
            height: 1440,
            refresh_hz: 120.0,
        };
        let settings = DisplayMatchSettings::default();

        assert_eq!(
            hdr_output_peak(&content, Some(1000.0), mode, true, Some(600), &settings),
            Some(1000)
        );
        assert_eq!(
            hdr_output_peak(&content, None, mode, true, None, &settings),
            None
        );
        assert_eq!(
            hdr_output_peak(&content, None, mode, false, Some(600), &settings),
            None
        );
    }
}
