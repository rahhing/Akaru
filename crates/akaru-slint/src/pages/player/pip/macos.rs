//! The system picture-in-picture window on macOS, through AVKit.
//!
//! mpv renders frames off-window (see [`akaru_present::FrameCapture`]) into
//! IOSurface-backed `CVPixelBuffer`s, which are enqueued on an
//! `AVSampleBufferDisplayLayer` that `AVPictureInPictureController` shows in
//! the floating system window. The layer runs on a control timebase that
//! mirrors mpv's clock, so the system controls show progress and can pause,
//! play and skip.
//!
//! The layer's own queue methods are deprecated in favour of its
//! `sampleBufferRenderer`, which needs macOS 14; they still work and keep
//! macOS 12 and 13 supported.
#![allow(deprecated)]

use std::{
    cell::{Cell, RefCell},
    ptr::{self, NonNull},
    rc::Rc,
    time::Duration,
};

use akaru_present::{DesktopPresenter, FrameCapture, fit_frame};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
};
use objc2_app_kit::{NSResponder, NSView};
use objc2_av_foundation::AVSampleBufferDisplayLayer;
use objc2_av_kit::{
    AVPictureInPictureController, AVPictureInPictureControllerContentSource,
    AVPictureInPictureControllerDelegate, AVPictureInPictureSampleBufferPlaybackDelegate,
};
use objc2_core_foundation::{
    CFAllocator, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_media::{
    CMClock, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimeRange, CMTimebase,
    CMVideoDimensions, CMVideoFormatDescription, CMVideoFormatDescriptionCreateForImageBuffer,
    CMVideoFormatDescriptionMatchesImageBuffer, kCMTimeInvalid, kCMTimeNegativeInfinity,
    kCMTimePositiveInfinity, kCMTimeRangeInvalid,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferPool, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess,
};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};

use super::{Event, Handler, Playback};
use crate::AppWindow;

/// Frames start at this size and follow the system window's render size.
const DEFAULT_BOUNDS: (u32, u32) = (960, 540);
const MAX_BOUNDS: (u32, u32) = (1920, 1080);
const MIN_BOUNDS: (u32, u32) = (320, 180);
const TIMESCALE: i32 = 600;
/// How far the layer's timebase may drift from mpv before it is corrected.
const DRIFT: f64 = 0.5;
const POSSIBLE_POLL: Duration = Duration::from_millis(50);
const POSSIBLE_TRIES: u32 = 60;

#[derive(Debug, thiserror::Error)]
pub(in crate::pages::player) enum NativeError {
    #[error("picture in picture is not supported on this Mac")]
    Unsupported,
    #[error("the app window has no layer to host picture in picture")]
    NoLayer,
    #[error("the video presenter cannot render frames for picture in picture")]
    NoCapture,
    #[error("picture in picture could not prepare its video layer")]
    Layer,
}

pub(in crate::pages::player) fn supported() -> bool {
    unsafe { AVPictureInPictureController::isPictureInPictureSupported() }
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C-unwind" {
    fn CMTimebaseCreateWithSourceClock(
        allocator: Option<&CFAllocator>,
        source_clock: &CMClock,
        timebase_out: NonNull<*mut CMTimebase>,
    ) -> i32;
}

fn seconds(time: Duration) -> CMTime {
    unsafe { CMTime::with_seconds(time.as_secs_f64(), TIMESCALE) }
}

/// The time range the system controls show: the whole file, an open range
/// for live streams, or nothing before the duration is known.
fn time_range(playback: Playback) -> CMTimeRange {
    unsafe {
        match playback.duration {
            _ if playback.live => CMTimeRange {
                start: kCMTimeNegativeInfinity,
                duration: kCMTimePositiveInfinity,
            },
            Some(duration) if !duration.is_zero() => CMTimeRange {
                start: CMTime::with_seconds(0.0, TIMESCALE),
                duration: seconds(duration),
            },
            _ => kCMTimeRangeInvalid,
        }
    }
}

struct DelegateState {
    handler: RefCell<Option<Handler>>,
    playback: Cell<Playback>,
}

impl DelegateState {
    fn emit(&self, event: Event) {
        let handler = self.handler.borrow().clone();

        if let Some(handler) = handler {
            handler(event);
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

    unsafe impl AVPictureInPictureControllerDelegate for Delegate {
        #[unsafe(method(pictureInPictureControllerDidStartPictureInPicture:))]
        fn did_start(&self, _controller: &AVPictureInPictureController) {
            self.ivars().emit(Event::Started);
        }

        #[unsafe(method(pictureInPictureController:failedToStartPictureInPictureWithError:))]
        fn failed(&self, _controller: &AVPictureInPictureController, error: &NSError) {
            self.ivars()
                .emit(Event::Failed(error.localizedDescription().to_string()));
        }

        #[unsafe(method(pictureInPictureControllerDidStopPictureInPicture:))]
        fn did_stop(&self, _controller: &AVPictureInPictureController) {
            self.ivars().emit(Event::Stopped);
        }

        #[unsafe(method(pictureInPictureController:restoreUserInterfaceForPictureInPictureStopWithCompletionHandler:))]
        fn restore(
            &self,
            _controller: &AVPictureInPictureController,
            completion: &block2::DynBlock<dyn Fn(Bool)>,
        ) {
            self.ivars().emit(Event::Restore);
            completion.call((Bool::YES,));
        }
    }

    unsafe impl AVPictureInPictureSampleBufferPlaybackDelegate for Delegate {
        #[unsafe(method(pictureInPictureController:setPlaying:))]
        fn set_playing(&self, _controller: &AVPictureInPictureController, playing: bool) {
            self.ivars().emit(Event::SetPlaying(playing));
        }

        #[unsafe(method(pictureInPictureControllerTimeRangeForPlayback:))]
        fn time_range(&self, _controller: &AVPictureInPictureController) -> CMTimeRange {
            time_range(self.ivars().playback.get())
        }

        #[unsafe(method(pictureInPictureControllerIsPlaybackPaused:))]
        fn is_paused(&self, _controller: &AVPictureInPictureController) -> bool {
            self.ivars().playback.get().paused
        }

        #[unsafe(method(pictureInPictureController:didTransitionToRenderSize:))]
        fn render_size(&self, _controller: &AVPictureInPictureController, size: CMVideoDimensions) {
            let width = u32::try_from(size.width).unwrap_or_default();
            let height = u32::try_from(size.height).unwrap_or_default();

            self.ivars().emit(Event::RenderSize(width, height));
        }

        #[unsafe(method(pictureInPictureController:skipByInterval:completionHandler:))]
        fn skip(
            &self,
            _controller: &AVPictureInPictureController,
            interval: CMTime,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            let seconds = unsafe { interval.seconds() };

            if seconds.is_finite() {
                self.ivars().emit(Event::Skip(seconds));
            }
            completion.call(());
        }
    }
);

define_class!(
    /// Hosts the display layer over the in-app video. AVKit animates the
    /// system window out of, and back into, this view's frame. It ignores the
    /// mouse so the player controls drawn underneath keep working.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruPictureInPictureSource"]
    struct SourceView;

    impl SourceView {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: CGPoint) -> *mut NSView {
            ptr::null_mut()
        }
    }
);

impl SourceView {
    fn new(mtm: MainThreadMarker, layer: &AVSampleBufferDisplayLayer) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let frame = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1.0, 1.0));
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };

        // Setting the layer before `wantsLayer` makes this a layer-hosting
        // view, so AppKit leaves the display layer's content alone.
        this.setLayer(Some(layer));
        this.setWantsLayer(true);
        this
    }
}

/// The video's letterboxed rectangle inside `bounds`, centred, so the
/// system window grows out of the picture rather than the window edge.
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

impl Delegate {
    fn new(mtm: MainThreadMarker, handler: Handler) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateState {
            handler: RefCell::new(Some(handler)),
            playback: Cell::new(Playback::default()),
        });

        unsafe { msg_send![super(this), init] }
    }
}

/// What the capture and the controller share.
struct Shared {
    video: Cell<(u32, u32)>,
    bounds: Cell<(u32, u32)>,
}

/// Turns captured frames into sample buffers on the display layer.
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

/// An IOSurface-backed BGRA pool, so the layer can hand frames to the
/// window server without copying.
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

/// The app window's content view, which the source view is added to.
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
    controller: Retained<AVPictureInPictureController>,
    delegate: Retained<Delegate>,
    layer: Retained<AVSampleBufferDisplayLayer>,
    source: Retained<SourceView>,
    host: Retained<NSView>,
    timebase: CFRetained<CMTimebase>,
    presenter: Rc<DesktopPresenter>,
    shared: Rc<Shared>,
    start: Timer,
    settled: Rc<Cell<bool>>,
    rate: Cell<f64>,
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

        if !supported() {
            return Err(NativeError::Unsupported);
        }
        if !presenter.supports_capture() {
            return Err(NativeError::NoCapture);
        }

        let host = window_view(ui).ok_or(NativeError::NoLayer)?;
        let timebase = timebase().ok_or(NativeError::Layer)?;
        let layer = unsafe { AVSampleBufferDisplayLayer::new() };

        unsafe { layer.setControlTimebase(Some(&timebase)) };

        let view = SourceView::new(mtm, &layer);

        place(&host, &view, &layer, video);
        host.addSubview(&view);

        let delegate = Delegate::new(mtm, handler.clone());
        let source = unsafe {
            AVPictureInPictureControllerContentSource::initWithSampleBufferDisplayLayer_playbackDelegate(
                AVPictureInPictureControllerContentSource::alloc(),
                &layer,
                ProtocolObject::from_ref(&*delegate),
            )
        };
        let controller = unsafe {
            AVPictureInPictureController::initWithContentSource(
                AVPictureInPictureController::alloc(),
                &source,
            )
        };

        unsafe { controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };

        let shared = Rc::new(Shared {
            video: Cell::new(video),
            bounds: Cell::new(DEFAULT_BOUNDS),
        });
        let feed = LayerFeed {
            shared: shared.clone(),
            layer: layer.clone(),
            timebase: timebase.clone(),
            pool: None,
            format: None,
            last_time: None,
        };

        if !presenter.start_capture(Box::new(feed)) {
            view.removeFromSuperview();
            return Err(NativeError::NoCapture);
        }

        let pip = Self {
            controller,
            delegate,
            layer,
            source: view,
            host,
            timebase,
            presenter,
            shared,
            start: Timer::default(),
            settled: Rc::new(Cell::new(false)),
            rate: Cell::new(-1.0),
        };

        pip.sync(playback, video);
        pip.start_when_possible(handler);
        Ok(pip)
    }

    /// AVKit needs the layer to have content before it allows starting,
    /// which takes a frame or two once capture begins.
    fn start_when_possible(&self, handler: Handler) {
        let controller = self.controller.clone();
        let tries = Cell::new(0);
        let settled = self.settled.clone();

        self.start
            .start(TimerMode::Repeated, POSSIBLE_POLL, move || {
                if settled.get() {
                    return;
                }

                if unsafe { controller.isPictureInPicturePossible() } {
                    unsafe { controller.startPictureInPicture() };
                } else if tries.replace(tries.get() + 1) < POSSIBLE_TRIES {
                    return;
                } else {
                    handler(Event::Failed(
                        "picture in picture did not become available".to_owned(),
                    ));
                }

                settled.set(true);
            });
    }

    /// Mirrors mpv's clock and state onto the layer's timebase and the
    /// system controls.
    pub(in crate::pages::player) fn sync(&self, playback: Playback, video: (u32, u32)) {
        if self.settled.get() && self.start.running() {
            self.start.stop();
        }

        if video.0 > 0 && video.1 > 0 {
            self.shared.video.set(video);
        }

        place(
            &self.host,
            &self.source,
            &self.layer,
            self.shared.video.get(),
        );

        let previous = self.delegate.ivars().playback.replace(playback);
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
            if previous.paused != playback.paused
                || previous.live != playback.live
                || previous.duration != playback.duration
            {
                self.controller.invalidatePlaybackState();
            }
        }
    }

    pub(in crate::pages::player) fn resize(&self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }

        self.shared.bounds.set((
            width.clamp(MIN_BOUNDS.0, MAX_BOUNDS.0),
            height.clamp(MIN_BOUNDS.1, MAX_BOUNDS.1),
        ));
    }

    pub(in crate::pages::player) fn stop(self) {
        self.start.stop();
        self.delegate.ivars().handler.borrow_mut().take();

        unsafe {
            if self.controller.isPictureInPictureActive() {
                self.controller.stopPictureInPicture();
            }
        }

        self.presenter.stop_capture();

        unsafe { self.layer.flushAndRemoveImage() };
        self.source.removeFromSuperview();
    }
}

/// Keeps the source view over the video as the window resizes.
fn place(host: &NSView, source: &NSView, layer: &AVSampleBufferDisplayLayer, video: (u32, u32)) {
    let frame = video_rect(host.bounds(), video);

    if source.frame() != frame {
        source.setFrame(frame);
        layer.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), frame.size));
    }
}

/// Brings the app back in front when the user returns from the system
/// window.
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
    use std::time::Duration;

    use objc2_core_media::CMTimeFlags;

    use super::{Playback, time_range};

    #[test]
    fn system_controls_see_the_file_range_or_an_open_live_range() {
        let file = time_range(Playback {
            duration: Some(Duration::from_secs(1440)),
            ..Playback::default()
        });
        let live = time_range(Playback {
            live: true,
            ..Playback::default()
        });
        let unknown = time_range(Playback::default());

        assert_eq!(unsafe { file.duration.seconds() }, 1440.0);
        assert_eq!(unsafe { file.start.seconds() }, 0.0);
        assert!(live.duration.flags.contains(CMTimeFlags::PositiveInfinity));
        assert!(!unknown.start.flags.contains(CMTimeFlags::Valid));
    }
}
