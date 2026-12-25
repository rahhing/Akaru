use std::sync::OnceLock;

use i_slint_core::{
    input::{InternalKeyEvent, KeyEventType},
    items::KeyEvent,
};
use jni::{
    Env, JValue, NativeMethod,
    errors::Error,
    jni_sig, jni_str, native_method,
    objects::{JClass, JString},
    refs::Global,
    sys::{jboolean, jint},
};
use parking_lot::Mutex;
use slint::{ComponentHandle, platform::WindowEvent};

use super::{WINDOW, java::with_akaru};
use crate::{
    AppWindow,
    mobile::typed::{Typed, Typing},
};

const EVERYTHING: std::ops::Range<i32> = i32::MIN..i32::MAX;

const HEARD: &[NativeMethod] = &[native_method! {
    static fn update_text(
        text: JString,
        cursor: jint,
        anchor: jint,
        composed_from: jint,
        composed_to: jint,
    ),
}];

static TYPING: Mutex<Typing> = Mutex::new(Typing::new());
static SLINT: OnceLock<Global<JClass<'static>>> = OnceLock::new();

pub fn listen() -> Result<(), Error> {
    with_akaru(|env, activity| activity.listen_for_typing(env))
}

pub fn heard_slint<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    slint: JClass<'local>,
) -> Result<(), Error> {
    unsafe { env.register_native_methods(&slint, HEARD) }?;

    let _known = SLINT.set(env.new_global_ref(slint)?);

    Ok(())
}

pub fn is_newest<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    count: jint,
) -> Result<jboolean, Error> {
    Ok(TYPING.lock().is_newest(count))
}

fn update_text<'local>(
    env: &mut Env<'local>,
    _slint: JClass<'local>,
    text: JString<'local>,
    cursor: jint,
    anchor: jint,
    composed_from: jint,
    composed_to: jint,
) -> Result<(), Error> {
    let text = text.try_to_string(env)?;

    TYPING
        .lock()
        .hear(text, cursor, anchor, composed_from..composed_to);

    if let Some(window) = WINDOW.get() {
        let _closed = window.upgrade_in_event_loop(|ui| write_newest(&ui));
    }

    Ok(())
}

fn write_newest(ui: &AppWindow) {
    let newest = TYPING.lock().take_newest();

    let Some(typed) = newest else {
        return;
    };

    write(ui, &typed);

    if let Err(error) = move_cursor(typed.cursor, typed.anchor) {
        tracing::warn!("The cursor stays where it was: {error}");
    }

    if !typed.word.is_empty() {
        let _closed = ui
            .as_weak()
            .upgrade_in_event_loop(move |_| hold_word(&typed));
    }
}

fn move_cursor(cursor: jint, anchor: jint) -> Result<(), Error> {
    let Some(slint) = SLINT.get() else {
        return Ok(());
    };

    with_akaru(|env, _| {
        env.call_static_method(
            slint,
            jni_str!("updateSelection"),
            jni_sig!("(II)V"),
            &[JValue::Int(cursor), JValue::Int(anchor)],
        )?;

        Ok(())
    })
}

fn hold_word(typed: &Typed) {
    let held = with_akaru(|env, activity| {
        let text = env.new_string(&typed.text)?;

        activity.hold_word(env, &text, typed.word.start, typed.word.end, typed.count)
    });

    if let Err(error) = held {
        tracing::warn!("The keyboard lost its word: {error}");
    }
}

fn write(ui: &AppWindow, typed: &Typed) {
    let mut key_event = KeyEvent::default();

    key_event.text = typed.text.as_str().into();

    let _heard = ui
        .window()
        .dispatch_event_with_result(WindowEvent::internal(InternalKeyEvent {
            event_type: KeyEventType::CommitComposition,
            replacement_range: Some(EVERYTHING),
            cursor_position: Some(typed.place(typed.cursor)),
            anchor_position: Some(typed.place(typed.anchor)),
            key_event,
            ..Default::default()
        }));
}
