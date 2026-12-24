use std::{cell::RefCell, sync::OnceLock};

use akaru_app::Reminder;
use jni::{Env, errors::Error, objects::JString};
use parking_lot::Mutex;
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    oneshot,
};

use super::{
    APP,
    java::{self, AndroidActivity, EpisodeReminders},
    with_activity,
};
use crate::reminders::{Permission, System};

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
    if let Some(taps) = TAPS.get()
        && let Some(link) = on_the_activity(opened_link).flatten()
    {
        let _heard = taps.send(link);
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
        let is_asked = on_the_activity(|env, activity| EpisodeReminders::ask(env, activity));

        if is_asked == Some(true) {
            ASKED.lock().replace(answer);
        } else {
            let _heard = answer.send(permission());
        }

        answered
    }

    fn replace_all(&self, reminders: &[Reminder]) {
        let Ok(reminders) = serde_json::to_string(reminders) else {
            return;
        };

        java::tell(|env, context| {
            let reminders = JString::new(env, &reminders)?;

            EpisodeReminders::replace_all(env, context, &reminders)
        });
    }

    fn opened(&self) -> Option<UnboundedReceiver<String>> {
        self.taps.borrow_mut().take()
    }

    fn open_settings(&self) {
        java::tell(|env, context| EpisodeReminders::open_settings(env, context));
    }
}

fn permission() -> Permission {
    match java::call(|env, context| EpisodeReminders::may_notify(env, context)) {
        Ok(true) => Permission::Granted,
        Ok(false) => Permission::Refused,
        Err(error) => {
            eprintln!("akaru-slint: {error}");
            Permission::Refused
        }
    }
}

fn opened_link(env: &mut Env<'_>, activity: &AndroidActivity<'_>) -> Result<Option<String>, Error> {
    let link = EpisodeReminders::take_opened(env, activity)?;

    if link.is_null() {
        return Ok(None);
    }

    Ok(Some(link.try_to_string(env)?))
}

fn on_the_activity<T>(
    ask: impl FnOnce(&mut Env<'_>, &AndroidActivity<'_>) -> Result<T, Error>,
) -> Option<T> {
    let answer = with_activity(APP.get()?, |env, activity| {
        let activity = env.new_local_ref(activity)?;
        let activity = AndroidActivity::cast_local(env, activity)?;

        ask(env, &activity)
    });

    answer
        .inspect_err(|error| eprintln!("akaru-slint: reminders: {error}"))
        .ok()
}
