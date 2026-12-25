use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    time::Instant,
};

use akaru_app::Device;
use akaru_present::{DesktopPresenter, PresentationPath};
use jni::{
    Env,
    errors::Error,
    objects::JIntArray,
    sys::{JNIEnv, jclass, jint},
};

use super::java::{AkaruActivity, with_akaru};
use crate::{
    AppWindow,
    small_window::{
        Area, Audience, Film, Interface, Listener, News, Playback, Press,
        signs::{Sign, Switch},
    },
};

thread_local! {
    static STAGE: Stage = Stage::default();
}

#[derive(Default)]
struct Stage {
    room: OnceCell<usize>,
    switch: RefCell<Switch>,
    audience: Audience,
    told: RefCell<Option<Film>>,
}

impl Stage {
    fn tell(&self, news: News) {
        self.audience.tell(news, Interface::GivesWay);
    }

    fn hear(&self, sign: Sign) {
        let news = self.switch.borrow_mut().hear(sign, Instant::now());

        tracing::info!(?sign, ?news, "the small window");

        if let Some(news) = news {
            self.tell(news);
        }
    }
}

fn ask<T>(request: impl FnOnce(&mut Env<'_>, &AkaruActivity<'_>) -> Result<T, Error>) -> Option<T> {
    with_akaru(request)
        .inspect_err(|error| eprintln!("akaru-slint: the small window did not answer: {error}"))
        .ok()
}

fn numbers<'local>(env: &mut Env<'local>, numbers: &[i32]) -> Result<JIntArray<'local>, Error> {
    let array = env.new_int_array(numbers.len())?;

    array.set_region(env, 0, numbers)?;

    Ok(array)
}

pub fn connect(ui: &AppWindow, device: &Device) {
    STAGE.with(|stage| stage.audience.seat(ui, device));
}

pub fn listen(player: Option<Listener>) {
    STAGE.with(|stage| stage.audience.listen(player));
}

pub fn room() -> usize {
    STAGE.with(|stage| {
        *stage.room.get_or_init(|| {
            ask(|env, activity| activity.small_window_buttons(env))
                .and_then(|room| usize::try_from(room).ok())
                .unwrap_or_default()
        })
    })
}

pub fn is_known() -> bool {
    room() > 0
}

pub fn can_show(presenter: &DesktopPresenter) -> bool {
    presenter.path() == PresentationPath::AndroidSurfaceView && is_known()
}

pub fn follow(_presenter: &Rc<DesktopPresenter>, film: Film, _playback: Playback) {
    let is_known = STAGE.with(|stage| stage.told.borrow().as_ref() == Some(&film));

    if is_known {
        return;
    }

    let told = ask(|env, activity| {
        let side = |side: u32| i32::try_from(side).unwrap_or(i32::MAX);
        let Area {
            left,
            top,
            right,
            bottom,
        } = film.picture;
        let buttons: Vec<_> = film.presses.iter().map(|press| press.number()).collect();

        let shape = numbers(env, &[side(film.shape.0), side(film.shape.1)])?;
        let picture = numbers(env, &[left, top, right, bottom])?;
        let buttons = numbers(env, &buttons)?;

        activity.follow_film(env, film.opens_by_itself, &shape, &picture, &buttons)
    });

    if told.is_some() {
        STAGE.with(|stage| stage.told.replace(Some(film)));
    }
}

pub fn forget() {
    let was_told = STAGE.with(|stage| stage.told.take().is_some());

    if was_told {
        ask(|env, activity| activity.forget_film(env));
    }
}

pub fn toggle() {
    ask(|env, activity| activity.open_small_window(env));
}

pub fn close() {
    ask(|env, activity| activity.close_small_window(env));
}

#[unsafe(export_name = "Java_app_akaru_mobile_PictureInPicture_heard")]
extern "system" fn heard(_env: *mut JNIEnv, _class: jclass, sign: jint) {
    if let Some(sign) = Sign::of(sign) {
        let _before_the_window = slint::invoke_from_event_loop(move || {
            STAGE.with(|stage| stage.hear(sign));
        });
    }
}

#[unsafe(export_name = "Java_app_akaru_mobile_PictureButton_pressed")]
extern "system" fn pressed(_env: *mut JNIEnv, _class: jclass, button: jint) {
    if let Some(press) = Press::of(button) {
        let _after_the_window = slint::invoke_from_event_loop(move || {
            STAGE.with(|stage| stage.tell(News::Pressed(press)));
        });
    }
}
