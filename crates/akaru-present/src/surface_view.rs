use std::{
    cell::{Cell, RefCell},
    io,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_player::{FilmWindow, PlayerError, PlayerSession, WindowOutput};
use jni::{
    EnvUnowned, JValue, JavaVM,
    errors::LogErrorAndDefault,
    jni_mangle, jni_sig, jni_str,
    objects::{JClass, JObject},
    refs::Global,
};
use parking_lot::Mutex;

use crate::{
    PresentationPath, PresenterStatistics, VideoFrame, errands::Errands, lending::Lending,
    presenter::ReadyHook,
};

const WHOLE_WINDOW: [i32; 4] = [0, 0, -1, -1];
const ANY_FRAME_RATE: f64 = 0.0;
const LONGEST_FAREWELL: Duration = Duration::from_secs(3);

type View = Global<JObject<'static>>;

static VIEW: Mutex<Option<Arc<View>>> = Mutex::new(None);
static SURFACE: Mutex<Lending<Canvas>> = Mutex::new(Lending::new());

thread_local! {
    static WAITING: RefCell<Weak<RefCell<Vec<ReadyHook>>>> = const { RefCell::new(Weak::new()) };
}

#[derive(Debug, thiserror::Error)]
pub enum SurfaceViewError {
    #[error("the activity has no view for video")]
    NoView,
    #[error("the view for video did not answer: {0}")]
    Java(#[from] jni::errors::Error),
    #[error("mpv refused the surface of the view: {0}")]
    Refused(PlayerError),
    #[error("nothing can carry the surface to mpv: {0}")]
    NoErrands(#[source] io::Error),
}

#[derive(Default)]
struct Status {
    drawn_on: bool,
    opens_with_the_film: bool,
    failure: Option<SurfaceViewError>,
}

impl Status {
    fn hear(&mut self, window: Result<FilmWindow, PlayerError>) {
        if let Err(error) = &window {
            eprintln!("akaru-present: the view cannot show the video: {error}");
        }

        self.drawn_on = window.is_ok();
        self.opens_with_the_film = matches!(window, Ok(FilmWindow::OpensWithTheFilm));
        self.failure = window.err().map(SurfaceViewError::Refused);
    }

    fn lose_the_window(&mut self) {
        self.drawn_on = false;
        self.opens_with_the_film = false;
    }
}

struct Canvas {
    output: WindowOutput,
    surface: Mutex<Option<View>>,
    status: Mutex<Status>,
    errands: Errands,
    looks: AtomicBool,
}

impl Canvas {
    fn take(self: &Arc<Self>, surface: View) {
        let window = surface.as_raw() as i64;

        *self.surface.lock() = Some(surface);
        self.send(move |canvas| {
            let window = canvas.output.show(window);

            canvas.status.lock().hear(window);

            let _closing = slint::invoke_from_event_loop(tell_waiting);
        });
    }

    fn send(self: &Arc<Self>, errand: impl FnOnce(&Self) + Send + 'static) {
        let canvas = Arc::clone(self);

        self.errands.run(move || errand(&canvas));
    }

    fn look_for_the_window(self: &Arc<Self>) {
        if !self.status.lock().opens_with_the_film || self.looks.swap(true, Ordering::Relaxed) {
            return;
        }

        self.send(|canvas| {
            let window = canvas.output.window();
            let mut status = canvas.status.lock();

            if status.opens_with_the_film {
                status.hear(window);
            }
            canvas.looks.store(false, Ordering::Relaxed);
        });
    }

    fn expect_another(&self) {
        *self.status.lock() = Status::default();
    }

    fn resize(self: &Arc<Self>, width: i32, height: i32) {
        self.send(move |canvas| {
            if let Err(error) = canvas.output.resize(width, height) {
                eprintln!("akaru-present: the video kept its old size: {error}");
            }
        });
    }

    fn draw_again(self: &Arc<Self>) {
        self.send(|canvas| {
            if let Err(error) = canvas.output.draw_again() {
                eprintln!("akaru-present: the video was not drawn again: {error}");
            }
        });
    }

    fn give_back(self: &Arc<Self>) {
        let canvas = Arc::clone(self);

        let is_done = self.errands.finish_within(LONGEST_FAREWELL, move || {
            if let Err(error) = canvas.output.release() {
                eprintln!("akaru-present: mpv kept the surface: {error}");
            }
        });

        self.status.lock().lose_the_window();

        if is_done {
            self.surface.lock().take();
        } else {
            eprintln!("akaru-present: mpv does not answer and keeps the surface");
        }
    }
}

fn tell_waiting() {
    let Some(waiting) = WAITING.with_borrow(Weak::upgrade) else {
        return;
    };
    let ready = SURFACE
        .lock()
        .holder()
        .is_some_and(|canvas| canvas.status.lock().drawn_on);

    if ready {
        for hook in waiting.take() {
            hook();
        }
    }
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn attached<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    view: JObject<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        *VIEW.lock() = Some(Arc::new(env.new_global_ref(view)?));

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn detached<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) {
    env.with_env(|_| -> jni::errors::Result<()> {
        VIEW.lock().take();

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn created<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    surface: JObject<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let surface = env.new_global_ref(surface)?;
        let lent = SURFACE.lock().lend();

        if let Some(canvas) = lent.back_from {
            canvas.give_back();
        }
        if let Some(canvas) = lent.to {
            canvas.take(surface);
        }

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn changed<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    width: jni::sys::jint,
    height: jni::sys::jint,
) {
    env.with_env(|_| -> jni::errors::Result<()> {
        let holder = SURFACE.lock().holder();

        if let Some(canvas) = holder {
            canvas.resize(width, height);
        }

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn draw_again<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) {
    env.with_env(|_| -> jni::errors::Result<()> {
        let holder = SURFACE.lock().holder();

        if let Some(canvas) = holder {
            canvas.draw_again();
        }

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

#[jni_mangle("app.akaru.mobile.VideoSurface")]
pub fn destroyed<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) {
    env.with_env(|_| -> jni::errors::Result<()> {
        let holder = SURFACE.lock().take_back();

        if let Some(canvas) = holder {
            canvas.give_back();
        }

        Ok(())
    })
    .resolve::<LogErrorAndDefault>();
}

pub struct SurfaceViewPresenter {
    view: Arc<View>,
    canvas: Arc<Canvas>,
    frame: Cell<Option<VideoFrame>>,
    frame_rate: Cell<Option<f64>>,
    waiting: Rc<RefCell<Vec<ReadyHook>>>,
}

impl SurfaceViewPresenter {
    pub fn attach(session: &PlayerSession) -> Result<Self, SurfaceViewError> {
        let view = VIEW.lock().clone().ok_or(SurfaceViewError::NoView)?;
        let canvas = Arc::new(Canvas {
            output: session.window_output(),
            surface: Mutex::default(),
            status: Mutex::default(),
            errands: Errands::begin().map_err(SurfaceViewError::NoErrands)?,
            looks: AtomicBool::new(false),
        });

        Ok(Self {
            view,
            canvas,
            frame: Cell::new(None),
            frame_rate: Cell::new(None),
            waiting: Rc::default(),
        })
    }

    pub fn path(&self) -> PresentationPath {
        PresentationPath::AndroidSurfaceView
    }

    pub fn set_visible(&self, visible: bool) {
        self.canvas.expect_another();

        if visible {
            SURFACE.lock().want(&self.canvas);
            WAITING.set(Rc::downgrade(&self.waiting));
        } else {
            SURFACE.lock().want_no_more(&self.canvas);
        }

        self.ask(|env, view| {
            env.call_method(
                view,
                jni_str!("show"),
                jni_sig!("(Z)V"),
                &[JValue::Bool(visible)],
            )
            .map(drop)
        });
    }

    pub(crate) fn set_video_frame(&self, frame: Option<VideoFrame>) {
        if self.frame.replace(frame) == frame {
            return;
        }

        let place = frame.map_or(WHOLE_WINDOW, pixels);

        self.ask(|env, view| {
            env.call_method(
                view,
                jni_str!("move"),
                jni_sig!("(IIII)V"),
                &place.map(JValue::Int),
            )
            .map(drop)
        });
    }

    pub(crate) fn set_frame_rate(&self, frame_rate: Option<f64>) {
        if self.frame_rate.replace(frame_rate) == frame_rate {
            return;
        }

        self.ask(|env, view| {
            env.call_method(
                view,
                jni_str!("expect"),
                jni_sig!("(F)V"),
                &[JValue::Float(frame_rate.unwrap_or(ANY_FRAME_RATE) as f32)],
            )
            .map(drop)
        });
    }

    pub(crate) fn when_ready(&self, hook: ReadyHook) {
        if self.canvas.status.lock().drawn_on {
            hook();
        } else {
            self.waiting.borrow_mut().push(hook);
        }
    }

    pub fn statistics(&self) -> PresenterStatistics {
        PresenterStatistics::default()
    }

    pub fn failure(&self) -> Option<String> {
        self.canvas.look_for_the_window();
        self.canvas
            .status
            .lock()
            .failure
            .as_ref()
            .map(ToString::to_string)
    }

    fn ask(
        &self,
        request: impl FnOnce(&mut jni::Env<'_>, &JObject<'_>) -> jni::errors::Result<()>,
    ) {
        let outcome = JavaVM::singleton()
            .and_then(|machine| machine.attach_current_thread(|env| request(env, &self.view)));

        if let Err(error) = outcome {
            self.canvas
                .status
                .lock()
                .failure
                .get_or_insert(SurfaceViewError::Java(error));
        }
    }
}

impl Drop for SurfaceViewPresenter {
    fn drop(&mut self) {
        SURFACE.lock().forget(&self.canvas);

        self.canvas.give_back();
        self.set_visible(false);
    }
}

fn pixels(frame: VideoFrame) -> [i32; 4] {
    let left = frame.x.round();
    let top = frame.y.round();

    [
        left,
        top,
        (frame.x + frame.width).round() - left,
        (frame.y + frame.height).round() - top,
    ]
    .map(|edge| edge as i32)
}
