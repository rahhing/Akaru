use std::{fs, io, path::PathBuf, process, sync::OnceLock};

use akaru_player::StartupProfile;
use akaru_ui::LABEL_FONT;
use jni::{Env, JValue, JavaVM, jni_sig, jni_str, objects::JObject, refs::Global};
use slint::{
    ComponentHandle, PlatformError, Weak,
    android::{
        AndroidApp,
        android_activity::{MainEvent, PollEvent, WindowManagerFlags},
    },
};

use crate::{AppWindow, LaunchError, Options, form, loader::cache_directory, open_window, report};

const EVERY_WAY: i32 = -1;
const EITHER_SIDE: i32 = 6;
const ANIMATION_LENGTH: &str = "animator_duration_scale";
const BRIGHTNESS: &str = "screen_brightness";
const BRIGHTEST: i32 = 255;
const AS_THE_SYSTEM: f32 = -1.0;

static APP: OnceLock<AndroidApp> = OnceLock::new();
static WINDOW: OnceLock<Weak<AppWindow>> = OnceLock::new();

pub fn launch(app: AndroidApp) -> ! {
    if let Some(folder) = app.internal_data_path() {
        akaru_app::keep_data_in(folder);
    }

    let started = APP.get_or_init(|| app).clone();
    let outcome = start(started);
    let status = i32::from(outcome.is_err());

    let _reported = report(outcome);

    process::exit(status)
}

fn start(app: AndroidApp) -> Result<(), LaunchError> {
    slint::android::init_with_event_listener(app, follow)
        .map_err(PlatformError::SetPlatformError)?;

    open_window(&Options::default())
}

fn follow(event: &PollEvent<'_>) {
    let seen = match event {
        PollEvent::Main(MainEvent::Start) => true,
        PollEvent::Main(MainEvent::Stop) => false,
        _ => return,
    };

    if let Some(window) = WINDOW.get() {
        let _unseen = window.upgrade_in_event_loop(move |ui| form::show_seen(&ui, seen));
    }
}

pub fn watch(ui: &AppWindow) {
    WINDOW.get_or_init(|| ui.as_weak());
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
    let Some(app) = APP.get() else {
        return;
    };
    let (added, removed) = if on {
        (
            WindowManagerFlags::KEEP_SCREEN_ON,
            WindowManagerFlags::empty(),
        )
    } else {
        (
            WindowManagerFlags::empty(),
            WindowManagerFlags::KEEP_SCREEN_ON,
        )
    };

    app.set_window_flags(added, removed);
}

pub fn reduces_motion() -> bool {
    APP.get()
        .and_then(|app| animation_length(app).ok())
        .is_some_and(|length| length <= 0.0)
}

fn animation_length(app: &AndroidApp) -> Result<f32, jni::errors::Error> {
    with_activity(app, |env, activity| {
        let settings = system_settings(env, activity)?;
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

pub(super) fn screen_light(_ui: &AppWindow) -> Option<f32> {
    let light = system_light(APP.get()?)
        .inspect_err(|error| {
            eprintln!("akaru-slint: the brightness could not be read: {error}");
        })
        .ok()?;

    Some(light.sqrt())
}

pub(super) fn light_screen(_ui: &AppWindow, light: f32) {
    ask_for_light(light * light);
}

pub(super) fn give_light_back(_ui: &AppWindow, _usual: f32) {
    ask_for_light(AS_THE_SYSTEM);
}

fn system_light(app: &AndroidApp) -> Result<f32, jni::errors::Error> {
    with_activity(app, |env, activity| {
        let settings = system_settings(env, activity)?;
        let name = env.new_string(BRIGHTNESS)?;

        let steps = env
            .call_static_method(
                jni_str!("android/provider/Settings$System"),
                jni_str!("getInt"),
                jni_sig!("(Landroid/content/ContentResolver;Ljava/lang/String;I)I"),
                &[
                    JValue::Object(&settings),
                    JValue::Object(&name),
                    JValue::Int(BRIGHTEST),
                ],
            )?
            .i()?;

        Ok(steps.clamp(0, BRIGHTEST) as f32 / BRIGHTEST as f32)
    })
}

fn ask_for_light(light: f32) {
    let Some(app) = APP.get() else {
        return;
    };
    let window = app.clone();

    app.run_on_java_main_thread(Box::new(move || {
        if let Err(error) = light_window(&window, light) {
            eprintln!("akaru-slint: the brightness could not be changed: {error}");
        }
    }));
}

fn light_window(app: &AndroidApp, light: f32) -> Result<(), jni::errors::Error> {
    with_activity(app, |env, activity| {
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let attributes = env
            .call_method(
                &window,
                jni_str!("getAttributes"),
                jni_sig!("()Landroid/view/WindowManager$LayoutParams;"),
                &[],
            )?
            .l()?;

        env.set_field(
            &attributes,
            jni_str!("screenBrightness"),
            jni_sig!("F"),
            JValue::Float(light),
        )?;
        env.call_method(
            &window,
            jni_str!("setAttributes"),
            jni_sig!("(Landroid/view/WindowManager$LayoutParams;)V"),
            &[JValue::Object(&attributes)],
        )?;

        Ok(())
    })
}

fn system_settings<'local>(
    env: &mut Env<'local>,
    activity: &JObject<'_>,
) -> Result<JObject<'local>, jni::errors::Error> {
    env.call_method(
        activity,
        jni_str!("getContentResolver"),
        jni_sig!("()Landroid/content/ContentResolver;"),
        &[],
    )?
    .l()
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
