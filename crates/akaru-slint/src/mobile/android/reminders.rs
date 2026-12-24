use std::{cell::RefCell, sync::OnceLock};

use akaru_app::Reminder;
use jni::{
    Env, JValue, jni_sig, jni_str,
    objects::{JClass, JObject, JString},
    refs::LoaderContext,
};
use parking_lot::Mutex;
use slint::android::AndroidApp;
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    oneshot,
};

use super::{APP, with_activity};
use crate::reminders::{Permission, System};

type Failure = jni::errors::Error;

static ASKED: Mutex<Option<oneshot::Sender<Permission>>> = Mutex::new(None);
static TAPS: OnceLock<UnboundedSender<String>> = OnceLock::new();

pub struct Planner {
    taps: RefCell<Option<UnboundedReceiver<String>>>,
}

pub fn reminders() -> Option<Box<dyn System>> {
    let (tap, taps) = unbounded_channel();

    TAPS.set(tap).ok()?;
    hear_a_tap();

    Some(Box::new(Planner {
        taps: RefCell::new(Some(taps)),
    }))
}

pub fn came_back() {
    if let Some(answer) = ASKED.lock().take() {
        let _heard = answer.send(permission());
    }

    hear_a_tap();
}

fn hear_a_tap() {
    let (Some(app), Some(taps)) = (APP.get(), TAPS.get()) else {
        return;
    };

    match opened_link(app) {
        Ok(Some(link)) => {
            let _heard = taps.send(link);
        }
        Ok(None) => {}
        Err(error) => complain(&error),
    }
}

impl System for Planner {
    fn permission(&self) -> oneshot::Receiver<Permission> {
        let (answer, answered) = oneshot::channel();
        let _heard = answer.send(permission());

        answered
    }

    fn ask(&self) -> oneshot::Receiver<Permission> {
        let (answer, answered) = oneshot::channel();
        let is_asked = APP.get().is_some_and(|app| match asks(app) {
            Ok(asks) => asks,
            Err(error) => {
                complain(&error);
                false
            }
        });

        if is_asked {
            ASKED.lock().replace(answer);
        } else {
            let _heard = answer.send(permission());
        }

        answered
    }

    fn replace_all(&self, reminders: &[Reminder]) {
        let Some(app) = APP.get() else {
            return;
        };
        let Ok(reminders) = serde_json::to_string(reminders) else {
            return;
        };

        if let Err(error) = replace(app, &reminders) {
            complain(&error);
        }
    }

    fn opened(&self) -> Option<UnboundedReceiver<String>> {
        self.taps.borrow_mut().take()
    }

    fn open_settings(&self) {
        if let Some(app) = APP.get()
            && let Err(error) = show_settings(app)
        {
            complain(&error);
        }
    }
}

fn complain(error: &Failure) {
    eprintln!("akaru-slint: reminders: {error}");
}

fn permission() -> Permission {
    let is_granted = APP.get().is_some_and(|app| match may_notify(app) {
        Ok(may) => may,
        Err(error) => {
            complain(&error);
            false
        }
    });

    if is_granted {
        Permission::Granted
    } else {
        Permission::Refused
    }
}

fn may_notify(app: &AndroidApp) -> Result<bool, Failure> {
    with_class(app, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("mayNotify"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()
    })
}

fn asks(app: &AndroidApp) -> Result<bool, Failure> {
    with_class(app, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("ask"),
            jni_sig!("(Landroid/app/Activity;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()
    })
}

fn replace(app: &AndroidApp, reminders: &str) -> Result<(), Failure> {
    with_class(app, |env, class, activity| {
        let reminders = env.new_string(reminders)?;

        env.call_static_method(
            class,
            jni_str!("replaceAll"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(activity), JValue::Object(&reminders)],
        )?
        .v()
    })
}

fn show_settings(app: &AndroidApp) -> Result<(), Failure> {
    with_class(app, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("openSettings"),
            jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(activity)],
        )?
        .v()
    })
}

fn opened_link(app: &AndroidApp) -> Result<Option<String>, Failure> {
    with_class(app, |env, class, activity| {
        let link = env
            .call_static_method(
                class,
                jni_str!("takeOpened"),
                jni_sig!("(Landroid/app/Activity;)Ljava/lang/String;"),
                &[JValue::Object(activity)],
            )?
            .l()?;

        if link.is_null() {
            return Ok(None);
        }

        let link = env.cast_local::<JString>(link)?;

        Ok(Some(link.try_to_string(env)?))
    })
}

fn with_class<T>(
    app: &AndroidApp,
    call: impl FnOnce(&mut Env<'_>, &JClass<'_>, &JObject<'_>) -> Result<T, Failure>,
) -> Result<T, Failure> {
    with_activity(app, |env, activity| {
        let class = LoaderContext::FromObject(activity).load_class(
            env,
            jni_str!("app.akaru.mobile.EpisodeReminders"),
            true,
        )?;

        call(env, &class, activity)
    })
}
