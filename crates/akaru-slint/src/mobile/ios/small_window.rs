use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use akaru_app::Device;
use akaru_present::DesktopPresenter;
use block2::DynBlock;
use objc2::{
    AnyThread, MainThreadMarker, MainThreadOnly, Message, available, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
    sel,
};
use objc2_av_foundation::AVSampleBufferDisplayLayer;
use objc2_av_kit::{
    AVPictureInPictureController, AVPictureInPictureControllerContentSource,
    AVPictureInPictureControllerDelegate, AVPictureInPictureSampleBufferPlaybackDelegate,
};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayback,
    AVAudioSessionModeMoviePlayback,
};
use objc2_core_media::{
    CMTime, CMTimeRange, CMVideoDimensions, kCMTimeNegativeInfinity, kCMTimePositiveInfinity,
};
use objc2_foundation::{NSError, NSNotificationCenter, NSObject, NSObjectProtocol};
use objc2_ui_kit::{
    UIApplication, UIApplicationDidBecomeActiveNotification,
    UIApplicationDidEnterBackgroundNotification, UIApplicationState,
};
use slint::{Timer, TimerMode};

use crate::{
    AppWindow,
    small_window::{
        Audience, Film, Interface, Listener, News, Playback, Press,
        flight::{Flight, Span, Step, Then},
    },
};

pub const OPENS_WITHIN: Duration = Duration::from_millis(700);

const UNTIL_THE_NEXT_TRY: Duration = Duration::from_millis(50);
const TRIES: u32 = 40;
const UNTIL_THE_SYSTEM_ANSWERS: Duration = Duration::from_secs(3);
const UNTIL_A_JUMP_IS_DONE: Duration = Duration::from_millis(100);
const FINEST: i32 = 1_000_000_000;
const MICROS: f64 = 1_000_000.0;

thread_local! {
    static STAGE: Stage = Stage::default();
}

struct Window {
    controller: RefCell<Option<Retained<AVPictureInPictureController>>>,
    layer: Retained<AVSampleBufferDisplayLayer>,
    ear: Retained<Ear>,
}

impl Window {
    fn over(layer: Retained<AVSampleBufferDisplayLayer>) -> Option<Self> {
        let ear = Ear::new(MainThreadMarker::new()?);

        play_like_a_film();

        let controller = ear.watch_over(&layer);

        unsafe {
            for (news, change) in [
                (
                    UIApplicationDidEnterBackgroundNotification,
                    sel!(akaruIsBehind),
                ),
                (
                    UIApplicationDidBecomeActiveNotification,
                    sel!(akaruIsInFront),
                ),
            ] {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &ear,
                    change,
                    Some(news),
                    None,
                );
            }
        }

        Some(Self {
            controller: RefCell::new(Some(controller)),
            layer,
            ear,
        })
    }

    fn ask<T: Default>(&self, about: impl FnOnce(&AVPictureInPictureController) -> T) -> T {
        let controller = self.controller.borrow().clone();

        controller.as_deref().map(about).unwrap_or_default()
    }

    fn clock(&self) -> Option<f64> {
        let timebase = unsafe { self.layer.controlTimebase() }?;

        Some(unsafe { timebase.time().seconds() })
    }

    fn is_possible(&self) -> bool {
        self.ask(|controller| unsafe { controller.isPictureInPicturePossible() })
    }

    fn is_ready(&self) -> bool {
        let has_a_picture = !available!(ios = 17.4) || unsafe { self.layer.isReadyForDisplay() };

        self.is_possible() && has_a_picture && self.clock().is_some()
    }

    fn open_by_itself(&self, on: bool) {
        self.ask(|controller| unsafe {
            controller.setCanStartPictureInPictureAutomaticallyFromInline(on);
        });
    }

    fn start(&self) {
        self.ask(|controller| unsafe { controller.startPictureInPicture() });
    }

    fn stop(&self) {
        self.ask(|controller| unsafe { controller.stopPictureInPicture() });
    }

    fn vanish(&self) {
        if let Some(controller) = self.controller.take() {
            unsafe { controller.setDelegate(None) };
        }

        self.controller
            .replace(Some(self.ear.watch_over(&self.layer)));
    }

    fn ask_again(&self) {
        self.ask(|controller| unsafe { controller.invalidatePlaybackState() });
    }
}

#[derive(Default)]
struct Stage {
    audience: Audience,
    window: OnceCell<Window>,
    presenter: RefCell<Weak<DesktopPresenter>>,
    flight: Cell<Flight>,
    opens_by_itself: Cell<bool>,
    behind: Cell<bool>,
    played: Cell<Option<(Playback, Instant)>>,
    sent: Cell<Option<Span>>,
    sent_paused: Cell<bool>,
    waiting: Timer,
}

impl Stage {
    fn window(&self, presenter: &DesktopPresenter) -> Option<&Window> {
        if self.window.get().is_none() {
            let window = Window::over(presenter.floating_layer()?)?;
            let _is_first = self.window.set(window);
        }

        self.window.get()
    }

    fn take(&self, step: Step) {
        let mut flight = self.flight.get();

        let (news, then) = flight.take(step);

        self.flight.set(flight);
        tracing::info!(?step, ?flight, ?news, ?then, "the small window");

        if flight != Flight::Asked {
            self.waiting.stop();
        }
        for news in news {
            self.audience.tell(*news, Interface::StaysBehind);
        }

        self.audience.say_where_the_film_is(matches!(
            flight,
            Flight::Starting { asked: true } | Flight::Floating
        ));
        self.settle_the_video();
        self.keep_told();

        match then {
            Then::Nothing => {}
            Then::Stop => self.stop(),
        }
    }

    fn bring_back(&self) {
        if self.flight.get() == Flight::Floating {
            self.take(Step::WillReturn);
            self.stop();
        }
    }

    fn stop(&self) {
        let Some(window) = self.window.get() else {
            return;
        };

        if is_out_of_sight() {
            window.vanish();
            window.open_by_itself(self.opens_by_itself.get());
            self.sent.set(None);
            self.take(Step::DidStop);
        } else {
            window.stop();
        }
    }

    fn start(&self, tries: u32) {
        let Some(window) = self
            .window
            .get()
            .filter(|_| self.flight.get() == Flight::Asked)
        else {
            return;
        };

        if window.is_ready() {
            self.wait(UNTIL_THE_SYSTEM_ANSWERS, |stage| {
                stage.take(Step::GaveNoAnswer);
            });
            window.start();
        } else if tries < TRIES {
            self.wait(UNTIL_THE_NEXT_TRY, move |stage| stage.start(tries + 1));
        } else {
            self.take(Step::Failed);
        }
    }

    fn wait(&self, pause: Duration, then: impl FnOnce(&Self) + 'static) {
        let then = Cell::new(Some(then));

        self.waiting.start(TimerMode::SingleShot, pause, move || {
            if let Some(then) = then.take() {
                STAGE.with(then);
            }
        });
    }

    fn follow(&self, presenter: &Rc<DesktopPresenter>, film: &Film, playback: Playback) {
        let Some(window) = self.window(presenter) else {
            return;
        };

        self.presenter.replace(Rc::downgrade(presenter));
        self.played.set(Some((playback, Instant::now())));

        if self.opens_by_itself.replace(film.opens_by_itself) != film.opens_by_itself {
            window.open_by_itself(film.opens_by_itself);
        }

        self.settle_the_video();
        self.keep_told();
    }

    fn keep_told(&self) {
        if let Some(window) = self.window.get()
            && let Some(playback) = self.playback_now()
            && self.is_outdated(window, playback)
        {
            window.ask_again();
        }
    }

    fn settle_the_video(&self) {
        let is_wanted = self.opens_by_itself.get() || !self.flight.get().is_landed();

        if let Some(presenter) = self.presenter.borrow().upgrade() {
            presenter.stay_on(is_wanted);
        }
    }

    fn stay_closed(&self) {
        if self.opens_by_itself.replace(false)
            && let Some(window) = self.window.get()
        {
            window.open_by_itself(false);
            window.ask_again();
        }

        self.settle_the_video();
    }

    fn may_still_open(&self) -> bool {
        self.opens_by_itself.get()
            && self.flight.get().is_landed()
            && self.window.get().is_some_and(Window::is_possible)
    }

    fn is_outdated(&self, window: &Window, playback: Playback) -> bool {
        self.sent_paused.get() != self.seems_paused(Some(playback))
            || Span::is_outdated(
                self.sent.get(),
                playback,
                window.clock().unwrap_or_default(),
            )
    }

    fn playback_now(&self) -> Option<Playback> {
        let (playback, at) = self.played.get()?;

        Some(playback.after(at.elapsed()))
    }

    fn range(&self) -> CMTimeRange {
        let clock = self.window.get().and_then(Window::clock);
        let span = clock
            .zip(self.playback_now())
            .and_then(|(clock, playback)| Span::of(playback, clock));

        self.sent.set(span);

        span.map_or(
            unsafe {
                CMTimeRange {
                    start: kCMTimeNegativeInfinity,
                    duration: kCMTimePositiveInfinity,
                }
            },
            |span| CMTimeRange {
                start: seconds(span.start),
                duration: seconds(span.length),
            },
        )
    }

    fn seems_paused(&self, playback: Option<Playback>) -> bool {
        let stays_large = self.flight.get().is_landed() && !self.opens_by_itself.get();

        stays_large || playback.is_none_or(|playback| playback.paused)
    }

    fn is_paused(&self) -> bool {
        let is_paused = self.seems_paused(self.playback_now());

        self.sent_paused.set(is_paused);

        is_paused
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AkaruSmallWindow"]
    struct Ear;

    unsafe impl NSObjectProtocol for Ear {}

    impl Ear {
        #[unsafe(method(akaruIsBehind))]
        fn akaru_is_behind(&self) {
            STAGE.with(|stage| stage.behind.set(true));
        }

        #[unsafe(method(akaruIsInFront))]
        fn akaru_is_in_front(&self) {
            STAGE.with(|stage| {
                if stage.behind.take() {
                    stage.bring_back();
                }
            });
        }
    }

    unsafe impl AVPictureInPictureControllerDelegate for Ear {
        #[unsafe(method(pictureInPictureControllerWillStartPictureInPicture:))]
        fn will_start(&self, _controller: &AVPictureInPictureController) {
            STAGE.with(|stage| stage.take(Step::WillStart));
        }

        #[unsafe(method(pictureInPictureControllerDidStartPictureInPicture:))]
        fn did_start(&self, _controller: &AVPictureInPictureController) {
            STAGE.with(|stage| stage.take(Step::DidStart));
        }

        #[unsafe(method(pictureInPictureController:failedToStartPictureInPictureWithError:))]
        fn failed(&self, _controller: &AVPictureInPictureController, error: &NSError) {
            eprintln!("akaru-slint: the small window did not open: {error}");
            STAGE.with(|stage| stage.take(Step::Failed));
        }

        #[unsafe(method(pictureInPictureControllerDidStopPictureInPicture:))]
        fn did_stop(&self, _controller: &AVPictureInPictureController) {
            STAGE.with(|stage| stage.take(Step::DidStop));
        }

        #[unsafe(method(pictureInPictureController:restoreUserInterfaceForPictureInPictureStopWithCompletionHandler:))]
        fn will_return(
            &self,
            _controller: &AVPictureInPictureController,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            let returns = STAGE.with(|stage| {
                stage.take(Step::WillReturn);
                stage.flight.get() == Flight::Returning
            });

            done.call((Bool::new(returns),));
        }
    }

    unsafe impl AVPictureInPictureSampleBufferPlaybackDelegate for Ear {
        #[unsafe(method(pictureInPictureController:setPlaying:))]
        fn set_playing(&self, _controller: &AVPictureInPictureController, playing: bool) {
            let press = if playing { Press::Play } else { Press::Pause };

            STAGE.with(|stage| {
                stage
                    .audience
                    .tell(News::Pressed(press), Interface::StaysBehind);
            });
        }

        #[unsafe(method(pictureInPictureControllerTimeRangeForPlayback:))]
        fn range(&self, _controller: &AVPictureInPictureController) -> CMTimeRange {
            STAGE.with(Stage::range)
        }

        #[unsafe(method(pictureInPictureControllerIsPlaybackPaused:))]
        fn is_paused(&self, _controller: &AVPictureInPictureController) -> bool {
            STAGE.with(Stage::is_paused)
        }

        #[unsafe(method(pictureInPictureController:didTransitionToRenderSize:))]
        fn resized(&self, _controller: &AVPictureInPictureController, _size: CMVideoDimensions) {}

        #[unsafe(method(pictureInPictureController:skipByInterval:completionHandler:))]
        fn skip(
            &self,
            controller: &AVPictureInPictureController,
            interval: CMTime,
            done: &DynBlock<dyn Fn()>,
        ) {
            let micros = (unsafe { interval.seconds() } * MICROS) as i64;
            let controller = controller.retain();
            let done = done.copy();

            STAGE.with(|stage| {
                stage
                    .audience
                    .tell(News::Jumped { micros }, Interface::StaysBehind);
            });
            Timer::single_shot(UNTIL_A_JUMP_IS_DONE, move || {
                unsafe { controller.invalidatePlaybackState() };
                done.call(());
            });
        }

        #[unsafe(method(pictureInPictureControllerShouldProhibitBackgroundAudioPlayback:))]
        fn stays_silent_behind_a_lock(&self, _controller: &AVPictureInPictureController) -> bool {
            true
        }
    }
);

impl Ear {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let ear = Self::alloc(main).set_ivars(());

        unsafe { msg_send![super(ear), init] }
    }

    fn watch_over(
        &self,
        layer: &AVSampleBufferDisplayLayer,
    ) -> Retained<AVPictureInPictureController> {
        unsafe {
            let source = AVPictureInPictureControllerContentSource::initWithSampleBufferDisplayLayer_playbackDelegate(
                AVPictureInPictureControllerContentSource::alloc(),
                layer,
                ProtocolObject::from_ref(self),
            );
            let controller = AVPictureInPictureController::initWithContentSource(
                AVPictureInPictureController::alloc(),
                &source,
            );

            controller.setDelegate(Some(ProtocolObject::from_ref(self)));

            controller
        }
    }
}

fn is_out_of_sight() -> bool {
    MainThreadMarker::new().is_some_and(|main| {
        UIApplication::sharedApplication(main).applicationState() == UIApplicationState::Background
    })
}

fn seconds(seconds: f64) -> CMTime {
    unsafe { CMTime::with_seconds(seconds, FINEST) }
}

fn play_like_a_film() {
    let session = unsafe { AVAudioSession::sharedInstance() };
    let kind = unsafe { AVAudioSessionCategoryPlayback.zip(AVAudioSessionModeMoviePlayback) };
    let Some((playback, film)) = kind else {
        return;
    };

    let prepared = unsafe {
        session
            .setCategory_mode_options_error(playback, film, AVAudioSessionCategoryOptions::empty())
            .and_then(|()| session.setActive_error(true))
    };

    if let Err(error) = prepared {
        eprintln!("akaru-slint: the small window may stay closed: {error}");
    }
}

pub fn connect(ui: &AppWindow, device: &Device) {
    STAGE.with(|stage| stage.audience.seat(ui, device));
}

pub fn listen(player: Option<Listener>) {
    STAGE.with(|stage| stage.audience.listen(player));
}

pub fn room() -> usize {
    0
}

pub fn is_known() -> bool {
    unsafe { AVPictureInPictureController::isPictureInPictureSupported() }
}

pub fn can_show(presenter: &DesktopPresenter) -> bool {
    is_known() && presenter.floating_layer().is_some()
}

pub fn follow(presenter: &Rc<DesktopPresenter>, film: Film, playback: Playback) {
    STAGE.with(|stage| stage.follow(presenter, &film, playback));
}

pub fn forget() {
    STAGE.with(|stage| {
        stage.played.set(None);
        stage.stay_closed();
    });
}

pub fn toggle() {
    STAGE.with(|stage| {
        if stage.flight.get().is_landed() {
            stage.take(Step::Asked);
            stage.start(0);
        } else {
            stage.bring_back();
        }
    });
}

pub fn close() {
    STAGE.with(|stage| stage.take(Step::Ended));
}

pub fn may_still_open() -> bool {
    STAGE.with(Stage::may_still_open)
}

pub fn stay_closed() {
    STAGE.with(Stage::stay_closed);
}
