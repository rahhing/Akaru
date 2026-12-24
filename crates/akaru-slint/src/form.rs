use slint::ComponentHandle;

use crate::{AppWindow, Form, keys::MOUSE_BACK};

pub const BUILT_FOR_TOUCH: bool = cfg!(any(target_os = "android", target_os = "ios"));

pub fn connect(ui: &AppWindow, touch: bool) {
    let form = ui.global::<Form>();

    form.set_touch(touch);

    if !touch {
        return;
    }

    let weak = ui.as_weak();

    ui.set_window_buttons(false);
    form.on_back(move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_key(MOUSE_BACK.into(), false, false, false, false, false);
        }
    });
}
