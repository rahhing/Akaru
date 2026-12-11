#![allow(deprecated)]

use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{self, NonNull},
    rc::Rc,
    sync::OnceLock,
    time::Duration,
};

use akaru_present::{DesktopPresenter, FrameCapture, fit_frame};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, Sel},
};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSResponder, NSView};
use objc2_av_foundation::AVSampleBufferDisplayLayer;
use objc2_core_foundation::{
    CFAllocator, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_media::{
    CMClock, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimebase, CMVideoFormatDescription,
    CMVideoFormatDescriptionCreateForImageBuffer, CMVideoFormatDescriptionMatchesImageBuffer,
    kCMTimeInvalid,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferPool, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess,
};
use objc2_foundation::{NSObject, NSObjectProtocol};
use objc2_quartz_core::CAAutoresizingMask;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};

use super::{Event, Handler, Playback};
use crate::AppWindow;

const MAX_BOUNDS: (u32, u32) = (1920, 1080);
const MIN_BOUNDS: (u32, u32) = (320, 180);
const TIMESCALE: i32 = 600;
const DRIFT: f64 = 0.5;
const FIRST_FRAME_POLL: Duration = Duration::from_millis(30);
const FIRST_FRAME_TRIES: u32 = 100;

const PIP_FRAMEWORK: &CStr = c"/System/Library/PrivateFrameworks/PIP.framework/PIP";
const RTLD_LAZY: c_int = 0x1;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C-unwind" {
    fn CMTimebaseCreateWithSourceClock(
        allocator: Option<&CFAllocator>,
        source_clock: &CMClock,
        timebase_out: NonNull<*mut CMTimebase>,
    ) -> i32;
}

#[derive(Debug, thiserror::Error)]
pub(in crate::pages::player) enum NativeError {
    #[error("picture in picture is not supported on this Mac")]
    Unsupported,
    #[error("the app window has no view to host picture in picture")]
    NoView,
    #[error("the video presenter cannot render frames for picture in picture")]
    NoCapture,
    #[error("picture in picture could not prepare its video layer")]
    Layer,
}

const REQUIRED: [&CStr; 6] = [
    c"presentViewControllerAsPictureInPicture:",
    c"dismissViewController:",
    c"setAspectRatio:",
    c"setPlaying:",
    c"setReplacementRect:",
    c"setReplacementWindow:",
];

fn controller_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();

    *CLASS.get_or_init(|| {
        if unsafe { dlopen(PIP_FRAMEWORK.as_ptr(), RTLD_LAZY) }.is_null() {
            return None;
        }

        let class = AnyClass::get(c"PIPViewController")?;

        REQUIRED
            .iter()
            .all(|name| class.instance_method(Sel::register(name)).is_some())
            .then_some(class)
    })
}

pub(in crate::pages::player) fn supported() -> bool {
    controller_class().is_some()
}

fn seconds(time: Duration) -> CMTime {
    unsafe { CMTime::with_seconds(time.as_secs_f64(), TIMESCALE) }
}

struct DelegateState {
    handler: RefCell<Option<Handler>>,
    window: Retained<AnyObject>,
    return_rect: Cell<CGRect>,
    stopping: Cell<bool>,
    closed: Cell<bool>,
}

impl DelegateState {
    fn emit(&self, event: Event) {
        let handler = self.handler.borrow().clone();

        if let Some(handler) = handler {
            handler(event);
        }
    }

    fn set_return_target(&self, controller: &AnyObject) {
        unsafe {
            let _: () = msg_send![controller, setReplacementRect: self.return_rect.get()];
            let _: () = msg_send![controller, setReplacementWindow: &*self.window];
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruPictureInPictureDelegate"]
    #[ivars = DelegateState]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    impl Delegate {
        #[unsafe(method(pipShouldClose:))]
        fn should_close(&self, controller: &AnyObject) -> Bool {
            let state = self.ivars();

            state.set_return_target(controller);
            if !state.stopping.get() {
                state.emit(Event::Restore);
            }
            Bool::YES
        }

        #[unsafe(method(pipWillClose:))]
        fn will_close(&self, controller: &AnyObject) {
            self.ivars().set_return_target(controller);
        }

        #[unsafe(method(pipDidClose:))]
        fn did_close(&self, _controller: &AnyObject) {
            let state = self.ivars();

            if !state.closed.replace(true) {
                state.emit(Event::Stopped);
            }
        }

        #[unsafe(method(pipActionPlay:))]
        fn play(&self, _controller: &AnyObject) {
            self.ivars().emit(Event::SetPlaying(true));
        }

        #[unsafe(method(pipActionPause:))]
        fn pause(&self, _controller: &AnyObject) {
            self.ivars().emit(Event::SetPlaying(false));
        }

        #[unsafe(method(pipActionStop:))]
        fn stop(&self, _controller: &AnyObject) {
            self.ivars().stopping.set(true);
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker, handler: Handler, window: Retained<AnyObject>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateState {
            handler: RefCell::new(Some(handler)),
            window,
            return_rect: Cell::new(CGRect::ZERO),
            stopping: Cell::new(false),
            closed: Cell::new(false),
        });

        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruPictureInPictureView"]
    struct VideoView;

    impl VideoView {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: CGPoint) -> *mut NSView {
            ptr::null_mut()
        }
    }
);

impl VideoView {
    fn new(mtm: MainThreadMarker, layer: &AVSampleBufferDisplayLayer) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let frame = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(16.0, 9.0));

        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };

        this.setWantsLayer(true);
        if let Some(root) = this.layer() {
            layer.setFrame(root.bounds());
            layer.setAutoresizingMask(
                CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable,
            );
            root.addSublayer(layer);
        }
        this
    }
}

fn video_rect(bounds: CGRect, video: (u32, u32)) -> CGRect {
    let (width, height) = (f64::from(video.0), f64::from(video.1));

    if width <= 0.0 || height <= 0.0 || bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
        return bounds;
    }

    let scale = (bounds.size.width / width).min(bounds.size.height / height);
    let size = CGSize::new(width * scale, height * scale);

    CGRect::new(
        CGPoint::new(
            bounds.origin.x + (bounds.size.width - size.width) / 2.0,
            bounds.origin.y + (bounds.size.height - size.height) / 2.0,
        ),
        size,
    )
}

fn pixel_bounds(size: CGSize, scale: f64) -> (u32, u32) {
    let pixels = |points: f64, (min, max): (u32, u32)| {
        let value = (points * scale.max(1.0)).round();

        if value.is_finite() && value > 0.0 {
            (value as u32).clamp(min, max)
        } else {
            min
        }
    };

    (
        pixels(size.width, (MIN_BOUNDS.0, MAX_BOUNDS.0)),
        pixels(size.height, (MIN_BOUNDS.1, MAX_BOUNDS.1)),
    )
}

struct Shared {
    video: Cell<(u32, u32)>,
    bounds: Cell<(u32, u32)>,
    frames: Cell<u64>,
}

struct LayerFeed {
    shared: Rc<Shared>,
    layer: Retained<AVSampleBufferDisplayLayer>,
    timebase: CFRetained<CMTimebase>,
    pool: Option<(CFRetained<CVPixelBufferPool>, (u32, u32))>,
    format: Option<CFRetained<CMVideoFormatDescription>>,
    last_time: Option<f64>,
}

impl LayerFeed {
    fn pixel_buffer(&mut self, width: u32, height: u32) -> Option<CFRetained<CVPixelBuffer>> {
        if self
            .pool
            .as_ref()
            .is_none_or(|(_, size)| *size != (width, height))
        {
            self.pool = Some((pool(width, height)?, (width, height)));
            self.format = None;
        }

        let (pool, _) = self.pool.as_ref()?;
        let mut buffer: *mut CVPixelBuffer = ptr::null_mut();

        let status = unsafe {
            CVPixelBufferPool::create_pixel_buffer(None, pool, NonNull::from(&mut buffer))
        };

        if status != kCVReturnSuccess {
            return None;
        }
        NonNull::new(buffer).map(|buffer| unsafe { CFRetained::from_raw(buffer) })
    }

    fn format(&mut self, buffer: &CVPixelBuffer) -> Option<CFRetained<CMVideoFormatDescription>> {
        if let Some(format) = &self.format
            && unsafe { CMVideoFormatDescriptionMatchesImageBuffer(format, buffer) }
        {
            return Some(format.clone());
        }

        let mut format: *const CMVideoFormatDescription = ptr::null();

        let status = unsafe {
            CMVideoFormatDescriptionCreateForImageBuffer(None, buffer, NonNull::from(&mut format))
        };

        if status != 0 {
            return None;
        }

        let format = NonNull::new(format.cast_mut())
            .map(|format| unsafe { CFRetained::from_raw(format) })?;

        self.format = Some(format.clone());
        Some(format)
    }

    fn enqueue(&mut self, buffer: &CVPixelBuffer) {
        let Some(format) = self.format(buffer) else {
            return;
        };
        let now = unsafe { self.timebase.time() };
        let now_seconds = unsafe { now.seconds() };

        unsafe {
            if self.layer.requiresFlushToResumeDecoding()
                || self.last_time.is_some_and(|last| now_seconds <= last)
            {
                self.layer.flush();
            }
        }

        let mut timing = CMSampleTimingInfo {
            duration: unsafe { kCMTimeInvalid },
            presentationTimeStamp: now,
            decodeTimeStamp: unsafe { kCMTimeInvalid },
        };
        let mut sample: *mut CMSampleBuffer = ptr::null_mut();

        let status = unsafe {
            CMSampleBuffer::create_ready_with_image_buffer(
                None,
                buffer,
                &format,
                NonNull::from(&mut timing),
                NonNull::from(&mut sample),
            )
        };

        if status != 0 {
            return;
        }

        let Some(sample) =
            NonNull::new(sample).map(|sample| unsafe { CFRetained::from_raw(sample) })
        else {
            return;
        };

        unsafe { self.layer.enqueueSampleBuffer(&sample) };
        self.last_time = Some(now_seconds);
        self.shared.frames.set(self.shared.frames.get() + 1);
    }
}

impl FrameCapture for LayerFeed {
    fn frame_size(&mut self) -> Option<(u32, u32)> {
        fit_frame(self.shared.video.get(), self.shared.bounds.get())
    }

    fn deliver(&mut self, width: u32, height: u32, fill: &mut dyn FnMut(&mut [u8], usize) -> bool) {
        let Some(buffer) = self.pixel_buffer(width, height) else {
            return;
        };

        if unsafe { CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0)) }
            != kCVReturnSuccess
        {
            return;
        }

        let base = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
        let stride = CVPixelBufferGetBytesPerRow(&buffer);
        let rows = CVPixelBufferGetHeight(&buffer);

        let filled = !base.is_null()
            && rows >= height as usize
            && fill(
                unsafe { std::slice::from_raw_parts_mut(base, stride * rows) },
                stride,
            );

        unsafe { CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0)) };

        if filled {
            self.enqueue(&buffer);
        }
    }
}

fn pool(width: u32, height: u32) -> Option<CFRetained<CVPixelBufferPool>> {
    let format = CFNumber::new_i32(kCVPixelFormatType_32BGRA as i32);
    let width = CFNumber::new_i32(i32::try_from(width).ok()?);
    let height = CFNumber::new_i32(i32::try_from(height).ok()?);
    let surface = CFDictionary::<CFString, CFType>::from_slices(&[], &[]);

    let attributes = unsafe {
        CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferWidthKey,
                kCVPixelBufferHeightKey,
                kCVPixelBufferIOSurfacePropertiesKey,
            ],
            &[
                format.as_ref(),
                width.as_ref(),
                height.as_ref(),
                surface.as_opaque().as_ref(),
            ],
        )
    };
    let mut pool: *mut CVPixelBufferPool = ptr::null_mut();

    let status = unsafe {
        CVPixelBufferPool::create(
            None,
            None,
            Some(attributes.as_opaque()),
            NonNull::from(&mut pool),
        )
    };

    if status != kCVReturnSuccess {
        return None;
    }
    NonNull::new(pool).map(|pool| unsafe { CFRetained::from_raw(pool) })
}

fn timebase() -> Option<CFRetained<CMTimebase>> {
    let clock = unsafe { CMClock::host_time_clock() };
    let mut timebase: *mut CMTimebase = ptr::null_mut();

    let status =
        unsafe { CMTimebaseCreateWithSourceClock(None, &clock, NonNull::from(&mut timebase)) };

    if status != 0 {
        return None;
    }

    let timebase =
        NonNull::new(timebase).map(|timebase| unsafe { CFRetained::from_raw(timebase) })?;

    unsafe {
        timebase.set_time(CMTime::with_seconds(0.0, TIMESCALE));
        timebase.set_rate(0.0);
    }
    Some(timebase)
}

fn window_view(ui: &AppWindow) -> Option<Retained<NSView>> {
    let view =
        ui.window()
            .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
                RawWindowHandle::AppKit(handle) => Some(handle.ns_view),
                _ => None,
            })??;
    let view: &NSView = unsafe { view.cast().as_ref() };

    Some(view.retain())
}

pub(in crate::pages::player) struct NativePip {
    controller: Retained<AnyObject>,
    content: Retained<AnyObject>,
    delegate: Retained<Delegate>,
    layer: Retained<AVSampleBufferDisplayLayer>,
    view: Retained<VideoView>,
    host: Retained<NSView>,
    timebase: CFRetained<CMTimebase>,
    presenter: Rc<DesktopPresenter>,
    shared: Rc<Shared>,
    open: Timer,
    presented: Rc<Cell<bool>>,
    rate: Cell<f64>,
    playing: Cell<Option<bool>>,
    aspect: Cell<(u32, u32)>,
}

impl NativePip {
    pub(in crate::pages::player) fn start(
        ui: &AppWindow,
        presenter: Rc<DesktopPresenter>,
        playback: Playback,
        video: (u32, u32),
        handler: Handler,
    ) -> Result<Self, NativeError> {
        let mtm = MainThreadMarker::new().ok_or(NativeError::Unsupported)?;
        let class = controller_class().ok_or(NativeError::Unsupported)?;

        if !presenter.supports_capture() {
            return Err(NativeError::NoCapture);
        }

        let host = window_view(ui).ok_or(NativeError::NoView)?;
        let window: Option<Retained<AnyObject>> = unsafe { msg_send![&*host, window] };
        let window = window.ok_or(NativeError::NoView)?;
        let timebase = timebase().ok_or(NativeError::Layer)?;
        let layer = unsafe { AVSampleBufferDisplayLayer::new() };

        unsafe { layer.setControlTimebase(Some(&timebase)) };

        let controller: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
        let content: Option<Retained<AnyObject>> =
            AnyClass::get(c"NSViewController").and_then(|class| unsafe { msg_send![class, new] });

        let (Some(controller), Some(content)) = (controller, content) else {
            return Err(NativeError::Unsupported);
        };
        let view = VideoView::new(mtm, &layer);
        let delegate = Delegate::new(mtm, handler.clone(), window);

        unsafe {
            let _: () = msg_send![&*content, setView: &*view];
            let _: () = msg_send![&*controller, setDelegate: &*delegate];
            let _: () = msg_send![&*controller, setUserCanResize: Bool::YES];
        }

        let shared = Rc::new(Shared {
            video: Cell::new(video),
            bounds: Cell::new(MAX_BOUNDS),
            frames: Cell::new(0),
        });
        let feed = LayerFeed {
            shared: shared.clone(),
            layer: layer.clone(),
            timebase: timebase.clone(),
            pool: None,
            format: None,
            last_time: None,
        };

        host.addSubview(&view);

        let pip = Self {
            controller,
            content,
            delegate,
            layer,
            view,
            host,
            timebase,
            presenter,
            shared,
            open: Timer::default(),
            presented: Rc::new(Cell::new(false)),
            rate: Cell::new(-1.0),
            playing: Cell::new(None),
            aspect: Cell::new((0, 0)),
        };

        pip.sync(playback, video);

        if !pip.presenter.start_capture(Box::new(feed)) {
            pip.view.removeFromSuperview();
            return Err(NativeError::NoCapture);
        }

        pip.open_after_first_frame(handler);
        Ok(pip)
    }

    fn open_after_first_frame(&self, handler: Handler) {
        let controller = self.controller.clone();
        let content = self.content.clone();
        let view = self.view.clone();
        let shared = self.shared.clone();
        let presented = self.presented.clone();
        let tries = Cell::new(0);

        self.open
            .start(TimerMode::Repeated, FIRST_FRAME_POLL, move || {
                if presented.get() {
                    return;
                }

                if shared.frames.get() > 0 {
                    presented.set(true);
                    unsafe {
                        let _: () = msg_send![
                            &*controller,
                            presentViewControllerAsPictureInPicture: &*content
                        ];
                    }
                    fill(&view);
                    handler(Event::Started);
                } else if tries.replace(tries.get() + 1) >= FIRST_FRAME_TRIES {
                    presented.set(true);
                    handler(Event::Failed(
                        "no video frame arrived for picture in picture".to_owned(),
                    ));
                }
            });
    }

    pub(in crate::pages::player) fn sync(&self, playback: Playback, video: (u32, u32)) {
        if self.presented.get() && self.open.running() {
            self.open.stop();
        }

        if video.0 > 0 && video.1 > 0 {
            self.shared.video.set(video);
        }

        let video = self.shared.video.get();
        let in_app = video_rect(self.host.bounds(), video);
        let scale: f64 = unsafe { msg_send![&*self.delegate.ivars().window, backingScaleFactor] };

        if self.in_host() {
            if self.view.frame() != in_app {
                self.view.setFrame(in_app);
            }
        } else {
            self.fill_panel();
        }

        self.delegate
            .ivars()
            .return_rect
            .set(self.host.convertRect_toView(in_app, None));
        self.shared
            .bounds
            .set(pixel_bounds(self.view.bounds().size, scale));

        unsafe {
            if self.aspect.replace(video) != video {
                let size = CGSize::new(f64::from(video.0), f64::from(video.1));
                let _: () = msg_send![&*self.controller, setAspectRatio: size];
            }

            let playing = !playback.paused;

            if self.playing.replace(Some(playing)) != Some(playing) {
                let _: () = msg_send![&*self.controller, setPlaying: Bool::new(playing)];
            }
        }

        let position = playback.position.as_secs_f64();
        let rate = if playback.paused { 0.0 } else { playback.speed };

        unsafe {
            let current = self.timebase.time().seconds();

            if !current.is_finite() || (current - position).abs() > DRIFT {
                if current.is_finite() && position < current {
                    self.layer.flush();
                }
                self.timebase.set_time(seconds(playback.position));
            }
            if (self.rate.get() - rate).abs() > f64::EPSILON {
                self.timebase.set_rate(rate);
                self.rate.set(rate);
            }
        }
    }

    fn in_host(&self) -> bool {
        let superview = unsafe { self.view.superview() };

        superview.is_some_and(|superview| *superview == *self.host)
    }

    fn fill_panel(&self) {
        fill(&self.view);
    }

    pub(in crate::pages::player) fn stop(self) {
        self.open.stop();

        let state = self.delegate.ivars();

        state.handler.borrow_mut().take();
        state.stopping.set(true);

        let open = self.presented.get() && !state.closed.get();

        if open {
            state.set_return_target(&self.controller);
            unsafe {
                let _: () = msg_send![&*self.controller, dismissViewController: &*self.content];
            }
        }

        self.presenter.stop_capture();

        if !open {
            unsafe { self.layer.flushAndRemoveImage() };
        }
        if self.in_host() {
            self.view.removeFromSuperview();
        }
    }
}

fn fill(view: &NSView) {
    let Some(superview) = (unsafe { view.superview() }) else {
        return;
    };
    let bounds = superview.bounds();

    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    if view.frame() != bounds {
        view.setFrame(bounds);
    }
}

pub(in crate::pages::player) fn restore_window(ui: &AppWindow) {
    ui.window().with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });

    if let Some(mtm) = MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);

        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    use super::{MAX_BOUNDS, MIN_BOUNDS, pixel_bounds, video_rect};

    #[test]
    fn the_video_rectangle_is_letterboxed_and_centred() {
        let bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1440.0, 900.0));
        let rect = video_rect(bounds, (1920, 1080));

        assert_eq!(rect.size, CGSize::new(1440.0, 810.0));
        assert_eq!(rect.origin, CGPoint::new(0.0, 45.0));
        assert_eq!(video_rect(bounds, (0, 1080)), bounds);
    }

    #[test]
    fn frames_follow_the_panel_in_pixels_within_limits() {
        assert_eq!(pixel_bounds(CGSize::new(480.0, 270.0), 2.0), (960, 540));
        assert_eq!(pixel_bounds(CGSize::new(1440.0, 810.0), 2.0), MAX_BOUNDS);
        assert_eq!(pixel_bounds(CGSize::new(16.0, 9.0), 1.0), MIN_BOUNDS);
        assert_eq!(
            pixel_bounds(CGSize::new(f64::NAN, 9.0), 2.0).0,
            MIN_BOUNDS.0
        );
    }
}
