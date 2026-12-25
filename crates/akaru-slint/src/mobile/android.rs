mod back;
mod device_state;
mod downloads;
mod grip;
pub mod java;
mod links;
mod motor;
mod reminders;
mod screen_reader;
pub mod small_window;
mod typing;
mod voices;

use std::{
    env,
    ffi::c_int,
    fs, io,
    path::PathBuf,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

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

pub use self::{
    device_state::device, downloads::keep_going as keep_downloads_going,
    grip::connect as hold_the_edge, links::links, motor::tap, reminders::reminders,
    voices::offer as offer_voices,
};
use crate::{
    AppWindow, LaunchError, Options, VideoData, form, loader::cache_directory, open_window, report,
};

const EVERY_WAY: i32 = -1;
const EITHER_SIDE: i32 = 6;
const NARROWEST_TABLET: i32 = 600;
const FIRST_TO_SHRINK_INSTEAD_OF_TURNING: i32 = 32;
const ANIMATION_LENGTH: &str = "animator_duration_scale";
const BRIGHTNESS: &str = "screen_brightness";
const BRIGHTEST: i32 = 255;
const LIGHT_OF_ANOTHER_SCALE: f32 = 0.5;
const AS_THE_SYSTEM: f32 = -1.0;
const DRAWN_FOR_NOBODY: &str = "Error swapping buffers";
const DRAWN_FOR_NOBODY_AT_MOST: u32 = 60;
const UNTIL_ANDROID_SAYS_WHY: Duration = Duration::from_millis(16);
const LIST_OF_FONTS: &str = "FONTCONFIG_FILE";
#[cfg(staged)]
const ARGUMENTS: &str = "arguments";

unsafe extern "C" {
    safe fn _exit(status: c_int) -> !;
}

static APP: OnceLock<AndroidApp> = OnceLock::new();
static WINDOW: OnceLock<Weak<AppWindow>> = OnceLock::new();
static LOST_DRAWINGS: AtomicU32 = AtomicU32::new(0);
static SOMEBODY_LOOKS: AtomicBool = AtomicBool::new(true);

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

pub fn run(ui: &AppWindow) -> Result<(), PlatformError> {
    let mut outcome = ui.run();

    while let Err(error) = &outcome
        && window_was_taken(error)
    {
        eprintln!("akaru-slint: Android took the window while it was drawn: {error}");
        thread::sleep(UNTIL_ANDROID_SAYS_WHY);

        outcome = slint::run_event_loop();
    }

    outcome
}

fn window_was_taken(error: &PlatformError) -> bool {
    let nobody_looks = !SOMEBODY_LOOKS.load(Ordering::Relaxed);

    nobody_looks
        || error.to_string().contains(DRAWN_FOR_NOBODY)
            && LOST_DRAWINGS.fetch_add(1, Ordering::Relaxed) < DRAWN_FOR_NOBODY_AT_MOST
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
        PollEvent::Wake => {
            settle_what_changed();
            return;
        }
        PollEvent::Main(MainEvent::Start) => true,
        PollEvent::Main(MainEvent::Stop) => false,
        PollEvent::Main(MainEvent::Resume { .. }) => {
            reminders::came_back();
            links::came_back();
            return;
        }
        PollEvent::Main(MainEvent::InitWindow { .. }) => {
            LOST_DRAWINGS.store(0, Ordering::Relaxed);
            measure_texts_again();
            return;
        }
        PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
            show_what_is_drawn();
            return;
        }
        _ => return,
    };

    SOMEBODY_LOOKS.store(seen, Ordering::Relaxed);
    downloads::show_seen(seen);

    if let Some(window) = WINDOW.get() {
        let _unseen = window.upgrade_in_event_loop(move |ui| {
            if !(seen && ui.global::<VideoData>().get_small_window()) {
                form::show_seen(&ui, seen);
            }
        });
    }
}

fn settle_what_changed() {
    slint::platform::update_timers_and_animations();
}

fn show_what_is_drawn() {
    if let Err(error) = java::with_akaru(|env, activity| activity.picture_is_drawn(env)) {
        eprintln!("akaru-slint: Android waits longer for the first picture: {error}");
    }
}

fn measure_texts_again() {
    if let Some(window) = WINDOW.get() {
        let _closed = window.upgrade_in_event_loop(|ui| form::measure_texts_again(&ui));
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
    let fonts_of_the_system = match list_fonts_of_the_system() {
        Ok(()) => "auto",
        Err(error) => {
            eprintln!("akaru-slint: subtitles do without the fonts of Android: {error}");
            "none"
        }
    };
    let profile = profile.with_option("sub-font-provider", fonts_of_the_system);

    match keep_subtitle_font() {
        Ok(folder) => profile
            .with_option("sub-fonts-dir", folder.to_string_lossy())
            .with_option("sub-font", "Inter SemiBold"),
        Err(error) => {
            eprintln!("akaru-slint: subtitles have no font: {error}");
            profile
        }
    }
}

fn list_fonts_of_the_system() -> io::Result<()> {
    let list = env::var_os(LIST_OF_FONTS)
        .map(PathBuf::from)
        .ok_or(io::ErrorKind::NotFound)?;
    let known = list.with_extension("known");

    fs::write(
        &list,
        format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir>/system/fonts</dir>
  <dir>/product/fonts</dir>
  <cachedir>{}</cachedir>
  <selectfont>
    <rejectfont><glob>*/NotoSerif*</glob></rejectfont>
  </selectfont>
</fontconfig>
"#,
            known.display()
        ),
    )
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
    let opened = java::with_akaru(|env, activity| {
        let address = env.new_string(address)?;

        activity.open_sign_in(env, &address)
    });

    match opened {
        Ok(true) => Ok(()),
        _ => open_link(address),
    }
}

pub fn close_sign_in() -> Result<(), PlatformError> {
    java::with_akaru(|env, activity| activity.close_sign_in(env))
        .map_err(|error| PlatformError::OtherError(error.into()))
}

pub fn open_link(address: &str) -> Result<(), PlatformError> {
    webbrowser::open(address).map_err(|error| PlatformError::OtherError(error.into()))
}

pub fn keep_screen_on(on: bool) {
    if let Err(error) = java::with_akaru(|env, activity| activity.keep_screen_on(env, on)) {
        eprintln!("akaru-slint: the screen could not be kept on: {error}");
    }
}

pub fn show_bars(shown: bool) {
    if let Err(error) = java::with_akaru(|env, activity| activity.show_bars(env, shown)) {
        eprintln!("akaru-slint: the bars of the system stayed as they were: {error}");
    }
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

    Some(light.map_or(LIGHT_OF_ANOTHER_SCALE, f32::sqrt))
}

pub(super) fn light_screen(_ui: &AppWindow, light: f32) {
    ask_for_light(light * light);
}

pub(super) fn give_light_back(_ui: &AppWindow, _usual: f32) {
    ask_for_light(AS_THE_SYSTEM);
}

fn system_light(app: &AndroidApp) -> Result<Option<f32>, jni::errors::Error> {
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

        Ok((0..=BRIGHTEST)
            .contains(&steps)
            .then(|| steps as f32 / BRIGHTEST as f32))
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

    let orientation = if on && !stays_as_held(app) {
        EITHER_SIDE
    } else {
        EVERY_WAY
    };

    if let Err(error) = allow_orientation(app, orientation) {
        eprintln!("akaru-slint: the screen could not be turned: {error}");
    }
}

fn stays_as_held(app: &AndroidApp) -> bool {
    let is_tablet = app
        .config()
        .smallest_screen_width_dp()
        .is_some_and(|width| width >= NARROWEST_TABLET);

    is_tablet && AndroidApp::sdk_version() >= FIRST_TO_SHRINK_INSTEAD_OF_TURNING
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
