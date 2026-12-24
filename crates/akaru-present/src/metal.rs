use std::{
    cell::{Cell, OnceCell, RefCell},
    mem::{self, ManuallyDrop},
    rc::{Rc, Weak},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use akaru_player::{PlayerCommand, PlayerSession, VideoFit};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::AnyObject, sel,
};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNotificationCenter, NSObject, NSObjectProtocol, NSString};
use objc2_quartz_core::{CALayer, CAMetalLayer, CATransaction};
use objc2_ui_kit::{
    UIApplicationDidEnterBackgroundNotification, UIApplicationWillEnterForegroundNotification,
    UIBlurEffect, UIBlurEffectStyle, UIColor, UIResponder, UIView, UIViewAutoresizing,
    UIVisualEffectView,
};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{FrostRegion, PresenterStatistics, VideoFrame, fitting::Fitting};

const BELOW_THE_INTERFACE: f64 = -1.0;
const PARKED: [f64; 2] = [16.0, 16.0];
const SETTLING: Duration = Duration::from_millis(400);
const PARTING: Duration = Duration::from_secs(1);
const FALLING_ASLEEP: Duration = Duration::from_millis(500);

#[derive(Debug, thiserror::Error)]
pub enum MetalError {
    #[error("the video layer belongs to the main thread")]
    OtherThread,
    #[error("the window has no handle: {0}")]
    WindowHandle(HandleError),
    #[error("the window has no view")]
    NoView,
}

#[derive(Default)]
struct Pictures {
    drawn: AtomicU64,
    first: OnceLock<Instant>,
}

define_class!(
    #[unsafe(super(CAMetalLayer, CALayer, NSObject))]
    #[name = "AkaruVideoLayer"]
    #[ivars = Arc<Pictures>]
    struct VideoLayer;

    impl VideoLayer {
        #[unsafe(method(setDrawableSize:))]
        fn resize(&self, size: CGSize) {
            if size.width > 1.0 && size.height > 1.0 {
                let _: () = unsafe { msg_send![super(self), setDrawableSize: size] };
            }
        }

        #[unsafe(method(naturalDrawableSizeMVK))]
        fn natural_size(&self) -> CGSize {
            self.drawableSize()
        }

        #[unsafe(method(setOpaque:))]
        fn stay_opaque(&self, _opaque: bool) {}

        #[unsafe(method(setMinificationFilter:))]
        fn stay_smooth_when_smaller(&self, _filter: &NSString) {}

        #[unsafe(method(setMagnificationFilter:))]
        fn stay_smooth_when_larger(&self, _filter: &NSString) {}

        #[unsafe(method(setWantsExtendedDynamicRangeContent:))]
        fn stay_in_the_usual_range(&self, _wanted: bool) {}

        #[unsafe(method_id(nextDrawable))]
        fn next_picture(&self) -> Option<Retained<AnyObject>> {
            let pictures = self.ivars();

            pictures.drawn.fetch_add(1, Ordering::Relaxed);
            pictures.first.get_or_init(Instant::now);

            unsafe { msg_send![super(self), nextDrawable] }
        }
    }
);

struct Film {
    layer: Retained<VideoLayer>,
    canvas: [f64; 2],
}

impl Film {
    fn new(canvas: [f64; 2], density: f64) -> Self {
        let layer = VideoLayer::alloc().set_ivars(Arc::default());
        let layer: Retained<VideoLayer> = unsafe { msg_send![super(layer), init] };
        let [width, height] = canvas;

        layer.setContentsScale(density);
        layer.setBounds(CGRect::new(CGPoint::ZERO, CGSize::new(width, height)));
        layer.setDrawableSize(CGSize::new(
            (width * density).round(),
            (height * density).round(),
        ));

        Self { layer, canvas }
    }

    fn address(&self) -> i64 {
        Retained::as_ptr(&self.layer) as i64
    }
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruVideoStage"]
    #[ivars = OnceCell<Weak<State>>]
    struct Stage;

    impl Stage {
        #[unsafe(method(layoutSubviews))]
        fn arranged(&self) {
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };

            if let Some(state) = self.state() {
                state.arrange();
            }
        }

        #[unsafe(method(fallAsleep))]
        fn fall_asleep(&self) {
            if let Some(state) = self.state() {
                let _late = state.session.show_video(false).wait(FALLING_ASLEEP);
            }
        }

        #[unsafe(method(wakeUp))]
        fn wake_up(&self) {
            if let Some(state) = self.state() {
                drop(state.session.show_video(true));
            }
        }
    }
);

impl Stage {
    fn behind(view: &UIView, main: MainThreadMarker) -> Retained<Self> {
        let stage = Self::alloc(main).set_ivars(OnceCell::new());
        let stage: Retained<Self> =
            unsafe { msg_send![super(stage), initWithFrame: view.bounds()] };

        stage.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        stage.setBackgroundColor(Some(&UIColor::blackColor()));
        stage.setUserInteractionEnabled(false);
        stage.setHidden(true);
        stage.layer().setZPosition(BELOW_THE_INTERFACE);
        view.insertSubview_atIndex(&stage, 0);

        let center = NSNotificationCenter::defaultCenter();

        unsafe {
            for (news, change) in [
                (
                    UIApplicationDidEnterBackgroundNotification,
                    sel!(fallAsleep),
                ),
                (UIApplicationWillEnterForegroundNotification, sel!(wakeUp)),
            ] {
                center.addObserver_selector_name_object(&stage, change, Some(news), None);
            }
        }

        stage
    }

    fn state(&self) -> Option<Rc<State>> {
        self.ivars().get()?.upgrade()
    }
}

struct State {
    session: Arc<PlayerSession>,
    view: Retained<UIView>,
    stage: Retained<Stage>,
    clip: Retained<CALayer>,
    parked: Film,
    film: RefCell<Option<Film>>,
    window: Cell<[f64; 2]>,
    frame: Cell<Option<VideoFrame>>,
    aspect: Cell<Option<f64>>,
    wanted: Cell<VideoFit>,
    told: Cell<Option<(VideoFit, bool)>>,
    regions: RefCell<Option<Arc<[FrostRegion]>>>,
    glasses: RefCell<Vec<Retained<UIVisualEffectView>>>,
    visible: Cell<bool>,
    settling: Timer,
    parting: Timer,
    main: MainThreadMarker,
}

impl State {
    fn density(&self) -> f64 {
        self.view.contentScaleFactor().max(1.0)
    }

    fn canvas(&self) -> [f64; 2] {
        let [width, height] = lengths(self.stage.bounds());

        [width.max(height), width.min(height)]
    }

    fn frame(&self) -> CGRect {
        let density = self.density();

        self.frame.get().map_or_else(
            || self.stage.bounds(),
            |frame| rect([frame.x, frame.y, frame.width, frame.height], density),
        )
    }

    fn arrange(self: &Rc<Self>) {
        let window = lengths(self.stage.bounds());

        if self.window.replace(window) == window {
            return;
        }

        self.place();

        let state = Rc::downgrade(self);

        self.settling
            .start(TimerMode::SingleShot, SETTLING, move || {
                if let Some(state) = state.upgrade() {
                    state.settle();
                }
            });
    }

    fn settle(&self) {
        let outgrown = self
            .film
            .borrow()
            .as_ref()
            .is_some_and(|film| film.canvas != self.canvas());

        if self.visible.get() && outgrown {
            self.renew();
        }
        self.open_interface(self.visible.get());
    }

    fn show(self: &Rc<Self>, visible: bool) {
        if self.visible.replace(visible) == visible {
            return;
        }

        if visible {
            self.parting.stop();
            self.aspect.set(None);
            self.renew();
        } else {
            let state = Rc::downgrade(self);

            self.parting.start(TimerMode::SingleShot, PARTING, move || {
                if let Some(state) = state.upgrade() {
                    state.exchange(None);
                }
            });
        }

        self.stage.setHidden(!visible);
        self.open_interface(visible);
    }

    fn renew(&self) {
        let film = Film::new(self.canvas(), self.density());

        at_once(|| self.clip.addSublayer(&film.layer));
        self.exchange(Some(film));
        self.place();
    }

    fn exchange(&self, next: Option<Film>) {
        let address = next.as_ref().unwrap_or(&self.parked).address();
        let moved = self.session.draw_into_layer(address);
        let Some(last) = self.film.replace(next).map(ManuallyDrop::new) else {
            return;
        };

        at_once(|| last.layer.removeFromSuperlayer());

        let _task = slint::spawn_local(async move {
            if moved.await.is_ok() {
                drop(ManuallyDrop::into_inner(last));
            }
        });
    }

    fn place(&self) {
        let film = self.film.borrow();
        let Some(film) = film.as_ref() else {
            return;
        };
        let frame = self.frame();
        let [width, height] = lengths(frame);
        let radius = self.frame.get().map_or(0.0, |frame| frame.radius);
        let fitting = Fitting::new(
            film.canvas,
            self.aspect.get(),
            [width, height],
            self.wanted.get(),
        );

        at_once(|| {
            self.clip.setFrame(frame);
            self.clip
                .setCornerRadius(f64::from(radius) / self.density());
            film.layer
                .setPosition(CGPoint::new(width / 2.0, height / 2.0));
            film.layer.setAffineTransform(CGAffineTransform {
                a: fitting.scale,
                b: 0.0,
                c: 0.0,
                d: fitting.scale,
                tx: 0.0,
                ty: 0.0,
            });
        });

        let told = Some((fitting.fit, fitting.whole));

        if self.told.replace(told) != told {
            drop(self.session.send(PlayerCommand::SetVideoFit(fitting.fit)));
            drop(self.session.write_beside_the_picture(fitting.whole));
        }
        self.frost();
    }

    fn frost(&self) {
        let regions = self.regions.borrow();
        let density = self.density();
        let film = self.frame();
        let mut glasses = self.glasses.borrow_mut();
        let mut shown = 0;

        for region in regions.iter().flat_map(|regions| regions.iter()) {
            let place = rect([region.x, region.y, region.width, region.height], density);

            if !meets(place, film) {
                continue;
            }
            if shown == glasses.len() {
                glasses.push(self.glass());
            }

            let glass = &glasses[shown];
            let [width, height] = lengths(place);
            let radius = (f64::from(region.radius) / density).min(width.min(height) / 2.0);

            glass.setFrame(place);
            glass.layer().setCornerRadius(radius);
            glass.setAlpha(f64::from(region.strength.min(1.0)));
            glass.setHidden(false);
            shown += 1;
        }

        for glass in &glasses[shown..] {
            glass.setHidden(true);
        }
    }

    fn glass(&self) -> Retained<UIVisualEffectView> {
        let effect = UIBlurEffect::effectWithStyle(
            UIBlurEffectStyle::SystemUltraThinMaterialDark,
            self.main,
        );
        let glass =
            UIVisualEffectView::initWithEffect(UIVisualEffectView::alloc(self.main), Some(&effect));

        glass.setClipsToBounds(true);
        self.stage.addSubview(&glass);

        glass
    }

    fn open_interface(&self, open: bool) {
        let layers = unsafe { self.view.layer().sublayers() };

        for layer in layers.iter().flat_map(|layers| layers.iter()) {
            if layer.isKindOfClass(CAMetalLayer::class()) {
                layer.setOpaque(!open);
            }
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stage.removeFromSuperview();
        mem::forget(self.parked.layer.clone());
        if let Some(film) = self.film.take() {
            mem::forget(film);
        }
    }
}

fn at_once(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

fn lengths(area: CGRect) -> [f64; 2] {
    [area.size.width, area.size.height]
}

fn rect(pixels: [f32; 4], density: f64) -> CGRect {
    let [x, y, width, height] = pixels.map(|edge| f64::from(edge) / density);

    CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
}

fn meets(one: CGRect, other: CGRect) -> bool {
    one.origin.x < other.origin.x + other.size.width
        && other.origin.x < one.origin.x + one.size.width
        && one.origin.y < other.origin.y + other.size.height
        && other.origin.y < one.origin.y + one.size.height
}

pub struct MetalPresenter {
    state: Rc<State>,
}

impl MetalPresenter {
    pub fn attach<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
    ) -> Result<Self, MetalError> {
        let main = MainThreadMarker::new().ok_or(MetalError::OtherThread)?;
        let window = component.window().window_handle();
        let handle = window.window_handle().map_err(MetalError::WindowHandle)?;
        let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
            return Err(MetalError::NoView);
        };
        let view = unsafe { Retained::retain(handle.ui_view.cast::<UIView>().as_ptr()) }
            .ok_or(MetalError::NoView)?;

        let stage = Stage::behind(&view, main);
        let clip = CALayer::new();

        clip.setMasksToBounds(true);
        stage.layer().addSublayer(&clip);

        let state = Rc::new(State {
            session: Arc::clone(session),
            parked: Film::new(PARKED, 1.0),
            film: RefCell::default(),
            window: Cell::new(lengths(stage.bounds())),
            frame: Cell::default(),
            aspect: Cell::default(),
            wanted: Cell::default(),
            told: Cell::default(),
            regions: RefCell::default(),
            glasses: RefCell::default(),
            visible: Cell::default(),
            settling: Timer::default(),
            parting: Timer::default(),
            view,
            stage,
            clip,
            main,
        });

        let _set = state.stage.ivars().set(Rc::downgrade(&state));
        drop(session.draw_into_layer(state.parked.address()));

        Ok(Self { state })
    }

    pub fn set_visible(&self, visible: bool) {
        self.state.show(visible);
    }

    pub fn set_video_frame(&self, frame: Option<VideoFrame>) {
        if self.state.frame.replace(frame) != frame {
            self.state.place();
        }
    }

    pub fn set_frost_regions(&self, regions: Option<Arc<[FrostRegion]>>) {
        self.state.regions.replace(regions);
        self.state.frost();
    }

    pub fn fit_video(&self, fit: VideoFit) {
        if self.state.wanted.replace(fit) != fit {
            self.state.place();
        }
    }

    pub fn follow_film(&self) {
        let snapshot = self.state.session.snapshot();
        let aspect = snapshot.video.as_ref().and_then(|video| video.aspect());

        if aspect.is_some() && self.state.aspect.replace(aspect) != aspect {
            self.state.place();
        }
    }

    pub fn statistics(&self) -> PresenterStatistics {
        let film = self.state.film.borrow();

        PresenterStatistics {
            video_frames: film
                .as_ref()
                .map_or(0, |film| film.layer.ivars().drawn.load(Ordering::Relaxed)),
            ..PresenterStatistics::default()
        }
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        let film = self.state.film.borrow();

        film.as_ref()?.layer.ivars().first.get().copied()
    }

    pub fn failure(&self) -> Option<String> {
        self.state
            .session
            .snapshot()
            .output_refused
            .then(|| "the graphics chip could not show the video".into())
    }
}
