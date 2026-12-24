use std::{
    cell::{OnceCell, RefCell},
    time::Instant,
};

use akaru_app::Device;
use akaru_present::{DesktopPresenter, PresentationPath};
use jni::{
    Env, JValue,
    errors::Error,
    jni_sig, jni_str,
    objects::JObject,
    strings::JNIStr,
    sys::{JNIEnv, jclass, jint},
};

use super::{APP, with_activity};
use crate::{
    AppWindow,
    small_window::{Audience, Film, Interface, Listener, News, Playback, Press, Sign, Switch},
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

pub fn connect(ui: &AppWindow, device: &Device) {
    STAGE.with(|stage| stage.audience.seat(ui, device));
}

fn ask<T>(
    request: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Result<T, Error>,
) -> Option<T> {
    with_activity(APP.get()?, request)
        .inspect_err(|error| eprintln!("akaru-slint: the small window did not answer: {error}"))
        .ok()
}

pub fn room() -> usize {
    STAGE.with(|stage| {
        *stage.room.get_or_init(|| {
            ask(|env, activity| {
                env.call_method(
                    activity,
                    jni_str!("smallWindowButtons"),
                    jni_sig!("()I"),
                    &[],
                )?
                .i()
            })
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

pub fn listen(player: Option<Listener>) {
    STAGE.with(|stage| stage.audience.listen(player));
}

pub fn follow(_presenter: &DesktopPresenter, film: Film, _playback: Playback) {
    let is_known = STAGE.with(|stage| stage.told.borrow().as_ref() == Some(&film));

    if is_known {
        return;
    }

    let told = ask(|env, activity| {
        let numbers: Vec<_> = film.presses.iter().map(|press| press.number()).collect();
        let buttons = env.new_int_array(numbers.len())?;

        buttons.set_region(env, 0, &numbers)?;

        let size = |side: u32| JValue::Int(i32::try_from(side).unwrap_or(i32::MAX));

        env.call_method(
            activity,
            jni_str!("followFilm"),
            jni_sig!("(ZIIIIII[I)V"),
            &[
                JValue::Bool(film.opens_by_itself),
                size(film.shape.0),
                size(film.shape.1),
                JValue::Int(film.picture.left),
                JValue::Int(film.picture.top),
                JValue::Int(film.picture.right),
                JValue::Int(film.picture.bottom),
                JValue::Object(&buttons),
            ],
        )?;

        Ok(())
    });

    if told.is_some() {
        STAGE.with(|stage| stage.told.replace(Some(film)));
    }
}

pub fn forget() {
    let was_told = STAGE.with(|stage| stage.told.take().is_some());

    if was_told {
        say(jni_str!("forgetFilm"));
    }
}

pub fn open() {
    say(jni_str!("openSmallWindow"));
}

pub fn close() {
    say(jni_str!("closeSmallWindow"));
}

fn say(word: &JNIStr) {
    ask(|env, activity| {
        env.call_method(activity, word, jni_sig!("()V"), &[])?;

        Ok(())
    });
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
