use slint::{ComponentHandle, Weak};

use crate::{AppWindow, Form, Motion, VideoData, keys::MOUSE_BACK};

pub const BUILT_FOR_TOUCH: bool = cfg!(any(target_os = "android", target_os = "ios"));
pub const MACHINE: &str = if BUILT_FOR_TOUCH {
    "device"
} else {
    "computer"
};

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

pub fn is_touched(ui: &Weak<AppWindow>) -> bool {
    ui.upgrade()
        .is_some_and(|ui| ui.global::<Form>().get_touch())
}

pub fn fills_screen(ui: &AppWindow) -> bool {
    if cfg!(target_os = "ios") {
        ui.global::<VideoData>().get_fullscreen()
    } else {
        ui.window().is_fullscreen()
    }
}

pub fn fill_screen(ui: &AppWindow, on: bool) {
    if !cfg!(target_os = "ios") {
        ui.window().set_fullscreen(on);
    }

    ui.global::<VideoData>().set_fullscreen(on);
}

pub fn show_seen(ui: &AppWindow, seen: bool) {
    let motion = ui.global::<Motion>();

    if motion.get_seen() == seen {
        return;
    }

    motion.set_seen(seen);

    if !seen && ui.global::<Form>().get_touch() {
        pause_video(ui);
    }
}

fn pause_video(ui: &AppWindow) {
    let video = ui.global::<VideoData>();

    if !video.get_paused() {
        video.invoke_toggle_pause();
    }
}
