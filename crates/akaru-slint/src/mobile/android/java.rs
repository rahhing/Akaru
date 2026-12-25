use std::sync::OnceLock;

use jni::{
    Env, JavaVM, bind_java_type,
    errors::Error,
    refs::{Global, LoaderContext},
};
use slint::android::AndroidApp;

use super::{APP, with_activity};
use crate::{
    mobile::android::{
        back::heard_back,
        downloads::heard_wish,
        screen_reader::heard_connection,
        typing::{heard_slint, is_newest},
        voices::{heard_end, heard_format, heard_sound, heard_start, heard_word},
    },
    native_media::{heard_button, heard_focus, heard_place, heard_unplugging},
};

static CONTEXT: OnceLock<Global<AndroidContext<'static>>> = OnceLock::new();

#[derive(Debug, thiserror::Error)]
pub enum JavaError {
    #[error("Akaru has no Android context yet")]
    NoContext,
    #[error("Android did not do what it was asked")]
    Refused(#[from] Error),
}

bind_java_type! {
    pub AndroidContext => android.content.Context,
    methods {
        fn get_application_context() -> AndroidContext,
    },
}

bind_java_type! {
    pub AndroidActivity => android.app.Activity,
    type_map = {
        AndroidContext => android.content.Context,
    },
    is_instance_of = {
        AndroidContext,
    },
}

bind_java_type! {
    pub AkaruActivity => app.akaru.mobile.AkaruActivity,
    methods {
        fn close_sign_in(),
        fn connect_screen_reader(),
        fn end(),
        fn listen_for_back() -> jboolean,
        fn listen_for_typing(),
        fn typed_is_written(count: jint),
        fn keep_screen_on(on: jboolean),
        fn open_sign_in(address: JString) -> jboolean,
        fn picture_is_drawn(),
        fn take_link(longest: jint) -> JString,
        fn show_bars(shown: jboolean),
        fn leave(),
        fn small_window_buttons() -> jint,
        fn follow_film(
            opens_by_itself: jboolean,
            shape: jint[],
            picture: jint[],
            buttons: jint[]
        ),
        fn forget_film(),
        fn hold_the_edge(place: jint[]),
        fn open_small_window(),
        fn close_small_window(),
    },
    native_methods_export = false,
    native_methods {
        static fn went_back {
            sig = (),
            fn = heard_back,
        },
        static fn slint_is_there {
            sig = (slint: JClass),
            fn = heard_slint,
        },
        static fn screen_reader_connects {
            sig = (),
            fn = heard_connection,
        },
        static fn is_newest {
            sig = (count: jint) -> jboolean,
            fn = is_newest,
        },
    },
}

bind_java_type! {
    pub Notices => app.akaru.mobile.Notices,
    type_map = {
        AndroidActivity => android.app.Activity,
    },
    methods {
        static fn ask_once(activity: AndroidActivity),
    },
}

bind_java_type! {
    pub EpisodeReminders => app.akaru.mobile.EpisodeReminders,
    type_map = {
        AndroidActivity => android.app.Activity,
        AndroidContext => android.content.Context,
    },
    methods {
        static fn may_notify(context: AndroidContext) -> jboolean,
        static fn ask(activity: AndroidActivity) -> jboolean,
        static fn replace_all(context: AndroidContext, reminders: JString),
        static fn open_settings(context: AndroidContext),
        static fn take_opened(activity: AndroidActivity) -> JString,
    },
}

bind_java_type! {
    pub MediaControls => app.akaru.mobile.MediaControls,
    type_map = {
        AndroidContext => android.content.Context,
    },
    constructors {
        fn new(context: AndroidContext, owner: jlong),
    },
    methods {
        fn describe(
            title: JString,
            artist: JString,
            album: JString,
            file: JString,
            milliseconds: jlong
        ),
        fn tell(playing: jboolean, actions: jlong, milliseconds: jlong, speed: jfloat),
        fn answer(active: jboolean),
        fn stay(),
        fn close(),
    },
    native_methods_export = false,
    native_methods {
        static fn pressed {
            sig = (owner: jlong, button: jint),
            fn = heard_button,
        },
        static fn sought {
            sig = (owner: jlong, milliseconds: jlong),
            fn = heard_place,
        },
    },
}

bind_java_type! {
    pub PlaybackService => app.akaru.mobile.PlaybackService,
    type_map = {
        AndroidContext => android.content.Context,
    },
    methods {
        static fn wait_for_more(context: AndroidContext, title: JString),
        static fn leave(),
    },
}

bind_java_type! {
    pub SoundWatch => app.akaru.mobile.SoundWatch,
    type_map = {
        AndroidContext => android.content.Context,
    },
    constructors {
        fn new(context: AndroidContext),
    },
    methods {
        fn take(speech: jboolean) -> jint,
        fn leave(),
    },
    native_methods_export = false,
    native_methods {
        static fn focus_changed {
            sig = (change: jint),
            fn = heard_focus,
        },
        static fn unplugged {
            sig = (),
            fn = heard_unplugging,
        },
    },
}

bind_java_type! {
    pub DownloadService => app.akaru.mobile.DownloadService,
    type_map = {
        AndroidContext => android.content.Context,
    },
    methods {
        static fn stay(context: AndroidContext, title: JString, detail: JString, progress: jint),
        static fn leave(),
        static fn rest(
            context: AndroidContext,
            title: JString,
            detail: JString,
            without_akaru: JString
        ),
        static fn tell_without_service(
            context: AndroidContext,
            title: JString,
            detail: JString,
            moves: jboolean,
            progress: jint
        ),
        static fn forget(context: AndroidContext),
        static fn is_screen_on(context: AndroidContext) -> jboolean,
    },
    native_methods_export = false,
    native_methods {
        static fn asked {
            sig = (wish: jint),
            fn = heard_wish,
        },
    },
}

bind_java_type! {
    pub WifiJob => app.akaru.mobile.WifiJob,
    type_map = {
        AndroidContext => android.content.Context,
    },
    methods {
        static fn schedule(
            context: AndroidContext,
            wait: jlong,
            any_network: jboolean,
            without_akaru: JString
        ),
        static fn cancel(context: AndroidContext),
        static fn finish(again: jboolean),
    },
}

bind_java_type! {
    pub SpeechEngine => app.akaru.mobile.SpeechEngine,
    type_map = {
        AndroidContext => android.content.Context,
    },
    constructors {
        fn new(context: AndroidContext, number: jlong),
    },
    methods {
        static fn languages() -> JString[],
        fn exists() -> jboolean,
        fn list() -> JString[],
        fn speak(line: jlong, name: JString, text: JString) -> jboolean,
        fn stop(),
        fn close(),
    },
    native_methods_export = false,
    native_methods {
        static fn ready {
            sig = (engine: jlong, works: jboolean),
            fn = heard_start,
        },
        static fn began {
            sig = (line: jlong, rate: jint, format: jint, channels: jint),
            fn = heard_format,
        },
        static fn heard {
            sig = (line: jlong, sound: jbyte[]),
            fn = heard_sound,
        },
        static fn reached {
            sig = (line: jlong, first: jint, second: jint, third: jint),
            fn = heard_word,
        },
        static fn ended {
            sig = (line: jlong, code: jint),
            fn = heard_end,
        },
    },
}

pub fn prepare(app: &AndroidApp) -> Result<(), Error> {
    with_activity(app, |env, activity| {
        let activity = env.new_local_ref(activity)?;
        let activity = AndroidActivity::cast_local(env, activity)?;
        let context =
            AsRef::<AndroidContext<'_>>::as_ref(&activity).get_application_context(env)?;
        let context = env.new_global_ref(context)?;
        let loader = LoaderContext::None;

        MediaControlsAPI::get(env, &loader)?;
        PlaybackServiceAPI::get(env, &loader)?;
        SoundWatchAPI::get(env, &loader)?;
        DownloadServiceAPI::get(env, &loader)?;
        WifiJobAPI::get(env, &loader)?;
        NoticesAPI::get(env, &loader)?;
        SpeechEngineAPI::get(env, &loader)?;
        EpisodeRemindersAPI::get(env, &loader)?;
        CONTEXT.get_or_init(|| context);

        Ok(())
    })
}

pub fn with_akaru<T>(
    ask: impl FnOnce(&mut Env<'_>, &AkaruActivity<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    let app = APP.get().ok_or(Error::NullPtr("the activity"))?;

    with_activity(app, |env, activity| {
        let activity = env.new_local_ref(activity)?;
        let activity = AkaruActivity::cast_local(env, activity)?;

        ask(env, &activity)
    })
}

pub fn call<T>(
    ask: impl FnOnce(&mut Env<'_>, &AndroidContext<'static>) -> Result<T, Error>,
) -> Result<T, JavaError> {
    let context = CONTEXT.get().ok_or(JavaError::NoContext)?;

    Ok(JavaVM::singleton()?.attach_current_thread(|env| ask(env, context.as_ref()))?)
}

pub fn tell(ask: impl FnOnce(&mut Env<'_>, &AndroidContext<'static>) -> Result<(), Error>) {
    if let Err(error) = call(ask) {
        eprintln!(
            "akaru-slint: {error}: {:?}",
            std::error::Error::source(&error)
        );
    }
}
