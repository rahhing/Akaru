use std::{
    cell::{Cell, OnceCell, RefCell},
    mem,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_player::{
    PlayerCommand, PlayerSession, SeekMode, SeekTarget, VideoFit, tracks::TrackKind,
};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, sel,
};
use objc2_av_foundation::{
    AVLayerVideoGravityResize, AVLayerVideoGravityResizeAspect,
    AVLayerVideoGravityResizeAspectFill, AVSampleBufferDisplayLayer,
};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNotificationCenter, NSObject, NSObjectProtocol};
use objc2_quartz_core::{CALayer, CAMetalLayer, CATransaction};
use objc2_ui_kit::{
    UIApplicationDidEnterBackgroundNotification, UIApplicationWillEnterForegroundNotification,
    UIBlurEffect, UIBlurEffectStyle, UIColor, UIResponder, UIView, UIViewAutoresizing,
    UIVisualEffectView,
};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    FrostRegion, PresenterStatistics, VideoFrame,
    fitting::{Film, Fitting},
};

const BELOW_THE_INTERFACE: f64 = -1.0;
const SETTLING: Duration = Duration::from_millis(400);
const PARTING: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum AvFoundationError {
    #[error("the video layer belongs to the main thread")]
    OtherThread,
    #[error("the window has no handle: {0}")]
    WindowHandle(HandleError),
    #[error("the window has no view")]
    NoView,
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
                state.go_behind(true);
            }
        }

        #[unsafe(method(wakeUp))]
        fn wake_up(&self) {
            if let Some(state) = self.state() {
                state.go_behind(false);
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
    layer: Retained<AVSampleBufferDisplayLayer>,
    window: Cell<[f64; 2]>,
    frame: Cell<Option<VideoFrame>>,
    film: Cell<Option<Film>>,
    first: OnceCell<Instant>,
    wanted: Cell<VideoFit>,
    regions: RefCell<Option<Arc<[FrostRegion]>>>,
    glasses: RefCell<Vec<Retained<UIVisualEffectView>>>,
    visible: Cell<bool>,
    floating: Cell<bool>,
    behind: Cell<bool>,
    asleep: Cell<bool>,
    settling: Timer,
    parting: Timer,
    main: MainThreadMarker,
}

impl State {
    fn density(&self) -> f64 {
        self.view.contentScaleFactor().max(1.0)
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
                    state.open_interface();
                }
            });
    }

    fn show(self: &Rc<Self>, visible: bool) {
        if self.visible.replace(visible) == visible {
            return;
        }

        if visible {
            if self.parting.running() {
                self.parting.stop();
                self.forget_the_last_picture();
            }
            self.film.set(None);
            self.place();
        } else {
            let state = Rc::downgrade(self);

            self.parting.start(TimerMode::SingleShot, PARTING, move || {
                if let Some(state) = state.upgrade() {
                    state.forget_the_last_picture();
                }
            });
        }

        self.reveal();
    }

    fn float(&self, floating: bool) {
        if self.floating.replace(floating) == floating {
            return;
        }

        self.reveal();
        self.rest();
    }

    fn reveal(&self) {
        self.stage
            .setHidden(!self.visible.get() && !self.floating.get());
        self.open_interface();
    }

    fn go_behind(&self, behind: bool) {
        self.behind.set(behind);
        self.rest();
    }

    fn rest(&self) {
        let asleep = self.behind.get() && !self.floating.get();

        if self.asleep.replace(asleep) == asleep {
            return;
        }

        drop(self.session.show_video(!asleep));

        if !asleep && self.session.snapshot().paused {
            drop(self.session.send(PlayerCommand::Seek {
                target: SeekTarget::Relative(0.0),
                mode: SeekMode::Exact,
            }));
        }
    }

    #[expect(deprecated)]
    fn follow(&self, film: Film) {
        if self.film.replace(Some(film)) == Some(film) {
            return;
        }

        self.first.get_or_init(Instant::now);
        at_once(|| self.layer.setWantsExtendedDynamicRangeContent(film.glows));
        self.place();
    }

    #[expect(deprecated)]
    fn forget_the_last_picture(&self) {
        if !self.floating.get() {
            unsafe { self.layer.flushAndRemoveImage() };
        }
    }

    fn place(&self) {
        let frame = self.frame();
        let [width, height] = lengths(frame);
        let radius = self.frame.get().map_or(0.0, |frame| frame.radius);
        let fit = self.wanted.get();
        let density = self.density();

        let Fitting {
            bounds: [film_width, film_height],
            scale,
            turn,
        } = Fitting::new([width, height], self.film.get(), fit, density);
        let gravity = unsafe {
            match fit {
                VideoFit::Fit | VideoFit::Original => AVLayerVideoGravityResizeAspect,
                VideoFit::Fill => AVLayerVideoGravityResizeAspectFill,
                VideoFit::Stretch => AVLayerVideoGravityResize,
            }
        };

        at_once(|| {
            self.clip.setFrame(frame);
            self.clip.setCornerRadius(f64::from(radius) / density);
            self.layer.setContentsScale(density);
            self.layer.setBounds(CGRect::new(
                CGPoint::ZERO,
                CGSize::new(film_width, film_height),
            ));
            self.layer
                .setPosition(CGPoint::new(width / 2.0, height / 2.0));
            self.layer.setAffineTransform(CGAffineTransform {
                a: turn.cos() * scale,
                b: turn.sin() * scale,
                c: -turn.sin() * scale,
                d: turn.cos() * scale,
                tx: 0.0,
                ty: 0.0,
            });
            if let Some(gravity) = gravity {
                unsafe { self.layer.setVideoGravity(gravity) };
            }
        });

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

    fn open_interface(&self) {
        let layers = unsafe { self.view.layer().sublayers() };

        for layer in layers.iter().flat_map(|layers| layers.iter()) {
            if layer.isKindOfClass(CAMetalLayer::class()) {
                layer.setOpaque(!self.visible.get());
            }
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stage.removeFromSuperview();
        mem::forget(self.layer.clone());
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

pub struct AvFoundationPresenter {
    state: Rc<State>,
}

impl AvFoundationPresenter {
    pub fn attach<C: ComponentHandle + 'static>(
        component: &C,
        session: &Arc<PlayerSession>,
    ) -> Result<Self, AvFoundationError> {
        let main = MainThreadMarker::new().ok_or(AvFoundationError::OtherThread)?;
        let window = component.window().window_handle();
        let handle = window
            .window_handle()
            .map_err(AvFoundationError::WindowHandle)?;
        let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
            return Err(AvFoundationError::NoView);
        };
        let view = unsafe { Retained::retain(handle.ui_view.cast::<UIView>().as_ptr()) }
            .ok_or(AvFoundationError::NoView)?;

        let stage = Stage::behind(&view, main);
        let clip = CALayer::new();
        let layer = unsafe { AVSampleBufferDisplayLayer::new() };

        clip.setMasksToBounds(true);
        clip.addSublayer(&layer);
        stage.layer().addSublayer(&clip);

        let state = Rc::new(State {
            session: Arc::clone(session),
            window: Cell::new(lengths(stage.bounds())),
            frame: Cell::default(),
            film: Cell::default(),
            first: OnceCell::new(),
            wanted: Cell::default(),
            regions: RefCell::default(),
            glasses: RefCell::default(),
            visible: Cell::default(),
            floating: Cell::default(),
            behind: Cell::default(),
            asleep: Cell::default(),
            settling: Timer::default(),
            parting: Timer::default(),
            view,
            stage,
            clip,
            layer,
            main,
        });

        let _set = state.stage.ivars().set(Rc::downgrade(&state));

        state.place();
        drop(session.draw_into_layer(Retained::as_ptr(&state.layer) as i64));

        Ok(Self { state })
    }

    pub fn display_layer(&self) -> Retained<AVSampleBufferDisplayLayer> {
        self.state.layer.clone()
    }

    pub fn set_floating(&self, floating: bool) {
        self.state.float(floating);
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
            drop(self.state.session.send(PlayerCommand::SetVideoFit(fit)));
            self.state.place();
        }
    }

    pub fn follow_film(&self) {
        let snapshot = self.state.session.snapshot();
        let Some(video) = &snapshot.video else {
            return;
        };

        self.state.follow(Film {
            pixels: [video.display_width, video.display_height].map(f64::from),
            rotation: snapshot
                .tracks_of(TrackKind::Video)
                .find(|track| track.is_selected)
                .map_or(0, |track| track.rotation),
            glows: video.dynamic_range.is_hdr(),
        });
    }

    pub fn statistics(&self) -> PresenterStatistics {
        PresenterStatistics::default()
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        self.state.first.get().copied()
    }

    pub fn failure(&self) -> Option<String> {
        self.state
            .session
            .snapshot()
            .output_refused
            .then(|| "the system could not show the video".into())
    }
}
