use jni::{Env, errors::Error, objects::JClass};
use slint::{
    ComponentHandle, SharedString,
    platform::{Key, WindowEvent, WindowEventDispatchResult},
};

use super::{WINDOW, java::with_akaru};
use crate::{AppWindow, Form};

pub fn listen(ui: &AppWindow) -> Result<(), Error> {
    let heard = with_akaru(|env, activity| activity.listen_for_back(env))?;

    ui.global::<Form>().set_takes_back(!heard);

    Ok(())
}

pub fn heard_back<'local>(_env: &mut Env<'local>, _class: JClass<'local>) -> Result<(), Error> {
    if let Some(window) = WINDOW.get() {
        let _closed = window.upgrade_in_event_loop(|ui| go_back(&ui));
    }

    Ok(())
}

fn go_back(ui: &AppWindow) {
    let form = ui.global::<Form>();
    let text = SharedString::from(Key::Back);

    form.set_takes_back(true);

    let used = [
        WindowEvent::KeyPressed { text: text.clone() },
        WindowEvent::KeyReleased { text },
    ]
    .map(|event| {
        matches!(
            ui.window().dispatch_event_with_result(event),
            Ok(WindowEventDispatchResult::Accepted)
        )
    });

    form.set_takes_back(false);

    if used.contains(&true) {
        return;
    }
    if let Err(error) = with_akaru(|env, activity| activity.leave(env)) {
        eprintln!("akaru-slint: Akaru could not be left: {error}");
    }
}
