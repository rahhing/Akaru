use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_player::{PlayerError, PlayerSession, SwFormat, SwRenderContext};
use slint::{
    ComponentHandle, Image, PhysicalSize, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode,
};

use crate::{
    PresenterStatistics,
    capture::{FrameCapture, make_opaque},
    presenter::{FrameHook, ReadyHook},
};

#[derive(Default)]
struct State {
    visible: Cell<bool>,
    statistics: Cell<PresenterStatistics>,
    first_frame: Cell<Option<Instant>>,
    failure: RefCell<Option<PlayerError>>,
    hooks: RefCell<Vec<FrameHook>>,
    frame: RefCell<Option<FrameSink>>,
    buffers: RefCell<FrameBuffers>,
    capture: RefCell<Option<Box<dyn FrameCapture>>>,
    capture_pending: Cell<bool>,
}

type FrameSink = Box<dyn Fn(Image)>;

// The UI normally owns the most recent image. Alternate between two targets
// so rendering can reuse the previous allocation. If a viewer retains an
// older image, Slint's copy-on-write keeps its pixels intact.
#[derive(Default)]
struct FrameBuffers([Option<SharedPixelBuffer<Rgba8Pixel>>; 2]);

impl FrameBuffers {
    fn next(&mut self, width: u32, height: u32) -> &mut SharedPixelBuffer<Rgba8Pixel> {
        self.0.swap(0, 1);
        let slot = &mut self.0[0];
        if slot
            .as_ref()
            .is_some_and(|b| (b.width(), b.height()) != (width, height))
        {
            *slot = None;
        }
        slot.get_or_insert_with(|| SharedPixelBuffer::new(width, height))
    }
}

pub struct SoftwarePresenter {
    state: Rc<State>,
    _timer: Timer,
}

impl SoftwarePresenter {
    pub fn attach<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
    ) -> Result<Self, PlayerError> {
        let render = session.render_source().create_sw()?;
        let state = Rc::new(State::default());
        let tick = state.clone();
        let weak = component.as_weak();
        let session = session.clone();
        let timer = Timer::default();

        timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
            if tick.capture.borrow().is_some() {
                capture_frame(&tick, &render);
                return;
            }
            if !tick.visible.get() || !render.update().new_frame {
                return;
            }

            let Some(component) = weak.upgrade() else {
                return;
            };
            let snapshot = session.snapshot();
            let Some(video) = &snapshot.video else {
                return;
            };

            let Some((width, height)) = frame_size(
                component.window().size(),
                video.display_width,
                video.display_height,
            ) else {
                return;
            };
            let started = Instant::now();

            let frame = {
                let mut buffers = tick.buffers.borrow_mut();
                let buffer = buffers.next(width, height);
                render
                    .render_rgba_into(width, height, buffer.make_mut_bytes())
                    .map(|()| buffer.clone())
            };
            let mut statistics = tick.statistics.get();

            statistics.slowest_render = statistics.slowest_render.max(started.elapsed());
            match frame {
                Ok(buffer) => {
                    if let Some(sink) = tick.frame.borrow().as_ref() {
                        sink(Image::from_rgba8(buffer));
                    }
                    if tick.first_frame.get().is_none() {
                        tick.first_frame.set(Some(started));
                    }

                    statistics.video_frames += 1;
                    statistics.ui_frames += 1;
                    *tick.failure.borrow_mut() = None;

                    for hook in tick.hooks.borrow_mut().iter_mut() {
                        hook();
                    }
                }
                Err(error) => {
                    statistics.render_failures += 1;
                    *tick.failure.borrow_mut() = Some(error);
                }
            }

            tick.statistics.set(statistics);
        });

        Ok(Self {
            state,
            _timer: timer,
        })
    }

    pub fn start_capture(&self, capture: Box<dyn FrameCapture>) {
        *self.state.capture.borrow_mut() = Some(capture);
        self.state.capture_pending.set(true);
    }

    pub fn stop_capture(&self) {
        self.state.capture.borrow_mut().take();
    }

    pub fn set_sink(&self, sink: impl Fn(Image) + 'static) {
        *self.state.frame.borrow_mut() = Some(Box::new(sink));
    }

    pub(crate) fn when_ready(&self, hook: ReadyHook) {
        hook();
    }

    pub(crate) fn on_frame(&self, hook: FrameHook) {
        self.state.hooks.borrow_mut().push(hook);
    }

    pub fn set_visible(&self, visible: bool) {
        self.state.visible.set(visible);
        if !visible {
            *self.state.buffers.borrow_mut() = FrameBuffers::default();
        }
    }

    pub fn statistics(&self) -> PresenterStatistics {
        self.state.statistics.get()
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        self.state.first_frame.get()
    }

    pub fn failure(&self) -> Option<String> {
        self.state
            .failure
            .borrow()
            .as_ref()
            .map(ToString::to_string)
    }
}

fn capture_frame(state: &State, render: &SwRenderContext) {
    let forced = state.capture_pending.replace(false);

    if !render.update().new_frame && !forced {
        return;
    }

    let mut capture = state.capture.borrow_mut();

    let Some(capture) = capture.as_mut() else {
        return;
    };
    let Some((width, height)) = capture.frame_size() else {
        state.capture_pending.set(forced);
        return;
    };
    let started = Instant::now();
    let mut statistics = state.statistics.get();

    capture.deliver(
        width,
        height,
        &mut |pixels, stride| match render.render_into(
            width,
            height,
            SwFormat::Bgr0,
            stride,
            pixels,
        ) {
            Ok(()) => {
                make_opaque(pixels, width, height, stride);
                statistics.video_frames += 1;
                true
            }
            Err(_) => {
                statistics.render_failures += 1;
                false
            }
        },
    );

    statistics.slowest_render = statistics.slowest_render.max(started.elapsed());
    state.statistics.set(statistics);
}

fn frame_size(window: PhysicalSize, width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || window.width == 0 || window.height == 0 {
        return None;
    }

    let scale = (f64::from(window.width.min(1280)) / f64::from(width))
        .min(f64::from(window.height.min(720)) / f64::from(height))
        .min(1.0);

    Some((
        (f64::from(width) * scale).round().max(1.0) as u32,
        (f64::from(height) * scale).round().max(1.0) as u32,
    ))
}

#[cfg(test)]
mod tests {
    use slint::PhysicalSize;

    use super::{FrameBuffers, frame_size};

    #[test]
    fn software_targets_alternate_without_mutating_displayed_images() {
        let mut buffers = FrameBuffers::default();
        let first = buffers.next(4, 3).make_mut_bytes().as_ptr();
        let second = buffers.next(4, 3);
        second.make_mut_bytes().fill(42);
        let displayed = second.clone();
        assert_ne!(first, displayed.as_bytes().as_ptr());
        assert_eq!(first, buffers.next(4, 3).make_mut_bytes().as_ptr());
        buffers.next(4, 3).make_mut_bytes().fill(7);
        assert!(displayed.as_bytes().iter().all(|&b| b == 42));
        assert_eq!(buffers.next(10, 4).as_bytes().len(), 160);
    }

    #[test]
    fn keeps_video_aspect_ratio_and_caps_the_software_frame() {
        let window = PhysicalSize::new(1920, 1200);

        assert_eq!(frame_size(window, 2160, 3840), Some((405, 720)));
        assert_eq!(frame_size(window, 1920, 1080), Some((1280, 720)));
        assert_eq!(frame_size(window, 320, 240), Some((320, 240)));
        assert_eq!(frame_size(window, 0, 240), None);
    }
}
