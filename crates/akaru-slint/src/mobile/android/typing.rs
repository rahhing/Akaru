use i_slint_core::{
    input::{InternalKeyEvent, KeyEventType},
    items::KeyEvent,
};
use jni::{
    Env, JValue, NativeMethod,
    errors::Error,
    jni_sig, jni_str, native_method,
    objects::{JClass, JString},
    sys::jint,
};
use slint::{ComponentHandle, platform::WindowEvent};

use super::{WINDOW, java::with_akaru};
use crate::AppWindow;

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

pub fn listen() -> Result<(), Error> {
    with_akaru(|env, activity| activity.listen_for_typing(env))
}

pub fn heard_slint<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    slint: JClass<'local>,
) -> Result<(), Error> {
    unsafe { env.register_native_methods(&slint, HEARD) }
}

fn update_text<'local>(
    env: &mut Env<'local>,
    slint: JClass<'local>,
    text: JString<'local>,
    cursor: jint,
    anchor: jint,
    _composed_from: jint,
    _composed_to: jint,
) -> Result<(), Error> {
    let text = text.try_to_string(env)?;

    if let Some(window) = WINDOW.get() {
        let _closed = window.upgrade_in_event_loop(move |ui| write(&ui, &text, cursor, anchor));
    }

    env.call_static_method(
        &slint,
        jni_str!("updateSelection"),
        jni_sig!("(II)V"),
        &[JValue::Int(cursor), JValue::Int(anchor)],
    )?;

    Ok(())
}

fn write(ui: &AppWindow, text: &str, cursor: jint, anchor: jint) {
    let mut key_event = KeyEvent::default();

    key_event.text = text.into();

    let _heard = ui
        .window()
        .dispatch_event_with_result(WindowEvent::internal(InternalKeyEvent {
            event_type: KeyEventType::CommitComposition,
            replacement_range: Some(EVERYTHING),
            cursor_position: Some(place_in(text, cursor)),
            anchor_position: Some(place_in(text, anchor)),
            key_event,
            ..Default::default()
        }));
}

fn place_in(text: &str, units: jint) -> i32 {
    let mut left = units;

    text.chars()
        .take_while(|letter| {
            let fits = left > 0;

            left -= letter.len_utf16() as jint;
            fits
        })
        .map(|letter| letter.len_utf8() as i32)
        .sum()
}
