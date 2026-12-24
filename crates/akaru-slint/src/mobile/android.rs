mod back;
mod downloads;
pub mod java;
mod screen_reader;
mod typing;

use std::{ffi::c_int, fs, io, path::PathBuf, sync::OnceLock};

use akaru_player::StartupProfile;
use akaru_ui::LABEL_FONT;
#[cfg(staged)]
use jni::objects::{JObjectArray, JString};
use jni::{Env, JValue, JavaVM, jni_sig, jni_str, objects::JObject, refs::Global};
use slint::{
    ComponentHandle, PlatformError, Weak,
    android::{
        AndroidApp,
        android_activity::{MainEvent, PollEvent},
    },
};

pub use self::downloads::keep_going as keep_downloads_going;
use crate::{AppWindow, LaunchError, Options, form, loader::cache_directory, open_window, report};

const EVERY_WAY: i32 = -1;
const EITHER_SIDE: i32 = 6;
const ANIMATION_LENGTH: &str = "animator_duration_scale";
#[cfg(staged)]
const ARGUMENTS: &str = "arguments";

unsafe extern "C" {
    safe fn _exit(status: c_int) -> !;
}

static APP: OnceLock<AndroidApp> = OnceLock::new();
static WINDOW: OnceLock<Weak<AppWindow>> = OnceLock::new();

pub fn launch(app: AndroidApp) -> ! {
    if let Some(folder) = app.internal_data_path() {
        akaru_app::keep_data_in(folder);
    }

    let started = APP.get_or_init(|| app).clone();
    let outcome = start(started);
    let failed = outcome.is_err();

    let _reported = report(outcome);

    if failed && let Err(error) = java::with_akaru(|env, activity| activity.end(env)) {
        eprintln!("akaru-slint: Android starts Akaru again: {error}");
    }

    _exit(i32::from(failed))
}

fn start(app: AndroidApp) -> Result<(), LaunchError> {
    unsafe { akaru_player::use_java_machine(app.vm_as_ptr())? };
    trust_like_android(&app).map_err(LaunchError::Certificates)?;

    let options = options(&app)?;

    if let Err(error) = java::prepare(&app) {
        eprintln!("akaru-slint: nothing goes on after Akaru is left: {error}");
    }

    slint::android::init_with_event_listener(app, follow)
        .map_err(PlatformError::SetPlatformError)?;

    open_window(&options)
}

fn trust_like_android(app: &AndroidApp) -> Result<(), jni::errors::Error> {
    with_activity(app, |env, activity| {
        let context = env
            .call_method(
                activity,
                jni_str!("getApplicationContext"),
                jni_sig!("()Landroid/content/Context;"),
                &[],
            )?
            .l()?;

        rustls_platform_verifier::android::init_with_env(env, context)
    })
}

#[cfg(not(staged))]
fn options(_app: &AndroidApp) -> Result<Options, LaunchError> {
    Ok(Options::default())
}

#[cfg(staged)]
fn options(app: &AndroidApp) -> Result<Options, LaunchError> {
    Options::parse(arguments(app)?.into_iter())
}

#[cfg(staged)]
fn arguments(app: &AndroidApp) -> Result<Vec<String>, jni::errors::Error> {
    with_activity(app, |env, activity| {
        let intent = env
            .call_method(
                activity,
                jni_str!("getIntent"),
                jni_sig!("()Landroid/content/Intent;"),
                &[],
            )?
            .l()?;
        let name = env.new_string(ARGUMENTS)?;

        let given = env
            .call_method(
                &intent,
                jni_str!("getStringArrayExtra"),
                jni_sig!("(Ljava/lang/String;)[Ljava/lang/String;"),
                &[JValue::Object(&name)],
            )?
            .l()?;

        if given.is_null() {
            return Ok(Vec::new());
        }

        let given = env.cast_local::<JObjectArray<JString>>(given)?;

        (0..given.len(env)?)
            .map(|place| given.get_element(env, place)?.try_to_string(env))
            .collect()
    })
}

fn follow(event: &PollEvent<'_>) {
    let seen = match event {
        PollEvent::Main(MainEvent::Start) => true,
        PollEvent::Main(MainEvent::Stop) => false,
        _ => return,
    };

    downloads::show_seen(seen);

    if let Some(window) = WINDOW.get() {
        let _unseen = window.upgrade_in_event_loop(move |ui| form::show_seen(&ui, seen));
    }
}

pub fn watch(ui: &AppWindow) {
    WINDOW.get_or_init(|| ui.as_weak());

    if let Err(error) = back::listen(ui) {
        eprintln!("akaru-slint: Back is not heard: {error}");
    }

    if let Err(error) = typing::listen() {
        eprintln!("akaru-slint: a word counts only once it is complete: {error}");
    }
    if let Err(error) = screen_reader::connect() {
        eprintln!("akaru-slint: screen readers can't read Akaru: {error}");
    }
}

pub fn shared_folder() -> Option<PathBuf> {
    APP.get()?.external_data_path()
}

pub fn with_subtitle_font(profile: StartupProfile) -> StartupProfile {
    match keep_subtitle_font() {
        Ok(folder) => profile
            .with_option("sub-fonts-dir", folder.to_string_lossy())
            .with_option("sub-font", "Inter SemiBold")
            .with_option("sub-font-provider", "none"),
        Err(error) => {
            eprintln!("akaru-slint: subtitles have no font: {error}");
            profile
        }
    }
}

fn keep_subtitle_font() -> io::Result<PathBuf> {
    let folder = cache_directory().join("subtitles");

    fs::create_dir_all(&folder)?;
    fs::write(folder.join("Inter-SemiBold.ttf"), LABEL_FONT)?;

    Ok(folder)
}

pub fn select_backend() -> Result<(), PlatformError> {
    Ok(())
}

pub fn open_sign_in(address: &str) -> Result<(), PlatformError> {
    open_link(address)
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    webbrowser::open(address).map_err(|error| PlatformError::OtherError(error.into()))
}

pub fn keep_screen_on(on: bool) {
    if let Err(error) = java::with_akaru(|env, activity| activity.keep_screen_on(env, on)) {
        eprintln!("akaru-slint: the screen could not be kept on: {error}");
    }
}

pub fn reduces_motion() -> bool {
    APP.get()
        .and_then(|app| animation_length(app).ok())
        .is_some_and(|length| length <= 0.0)
}

fn animation_length(app: &AndroidApp) -> Result<f32, jni::errors::Error> {
    with_activity(app, |env, activity| {
        let settings = env
            .call_method(
                activity,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let name = env.new_string(ANIMATION_LENGTH)?;

        env.call_static_method(
            jni_str!("android/provider/Settings$Global"),
            jni_str!("getFloat"),
            jni_sig!("(Landroid/content/ContentResolver;Ljava/lang/String;F)F"),
            &[
                JValue::Object(&settings),
                JValue::Object(&name),
                JValue::Float(1.0),
            ],
        )?
        .f()
    })
}

pub fn lie_sideways(_ui: &AppWindow, on: bool) {
    let Some(app) = APP.get() else {
        return;
    };

    if let Err(error) = allow_orientation(app, if on { EITHER_SIDE } else { EVERY_WAY }) {
        eprintln!("akaru-slint: the screen could not be turned: {error}");
    }
}

fn allow_orientation(app: &AndroidApp, orientation: i32) -> Result<(), jni::errors::Error> {
    with_activity(app, |env, activity| {
        env.call_method(
            activity,
            jni_str!("setRequestedOrientation"),
            jni_sig!("(I)V"),
            &[JValue::Int(orientation)],
        )?;

        Ok(())
    })
}

fn with_activity<T>(
    app: &AndroidApp,
    ask: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Result<T, jni::errors::Error>,
) -> Result<T, jni::errors::Error> {
    let machine = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };

    machine.attach_current_thread(|env| {
        let pointer = app.activity_as_ptr().cast();
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&pointer)? };

        ask(env, &activity)
    })
}
