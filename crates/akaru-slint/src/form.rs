use std::{iter, time::Duration};

use i_slint_core::{
    InternalToken,
    item_tree::{ItemRc, ParentItemTraversalMode},
    items::{Flickable, ScrollBehavior},
    window::WindowInner,
};
#[cfg(any(test, target_os = "android"))]
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Timer, Weak};

use crate::{AppWindow, Form, Motion, ReminderData, ShellLayout, VideoData, keys::MOUSE_BACK};

pub const BUILT_FOR_TOUCH: bool = cfg!(any(target_os = "android", target_os = "ios"));
pub const MACHINE: &str = if BUILT_FOR_TOUCH {
    "device"
} else {
    "computer"
};

const KEYBOARD_REST: Duration = Duration::from_millis(500);
const BELOW_THE_BAR: f32 = 16.0;
#[cfg(any(test, target_os = "android"))]
const HARDLY_LARGER: f32 = 1.001;

pub fn connect(ui: &AppWindow, touch: bool) {
    let form = ui.global::<Form>();

    form.set_touch(touch);

    if !touch {
        return;
    }

    let weak = ui.as_weak();
    let written_in = ui.as_weak();
    let left = ui.as_weak();

    #[cfg(target_os = "android")]
    {
        form.on_bars_changed(crate::mobile::show_bars);
        crate::mobile::hold_the_edge(ui);
    }
    ui.set_window_buttons(false);
    form.on_back(move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_key(MOUSE_BACK.into(), false, false, false, false, false);
        }
    });
    form.on_keyboard_moved(move || {
        let ui = written_in.clone();

        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = ui.upgrade() {
                show_focused_field(&ui);
            }
        });
    });
    form.on_keyboard_left(move || {
        let Some(ui) = left.upgrade() else {
            return;
        };
        let place = ui.window().virtual_keyboard(InternalToken);
        let ui = ui.as_weak();

        Timer::single_shot(KEYBOARD_REST, move || {
            if let Some(ui) = ui.upgrade()
                && stayed_away(&ui, place)
            {
                forget_keyboard(&ui);
            }
        });
    });
}

fn stayed_away(ui: &AppWindow, place: Option<(LogicalPosition, LogicalSize)>) -> bool {
    let is_out_of_sight = ui.global::<Form>().get_keyboard() == 0.0;
    let has_not_moved = ui.window().virtual_keyboard(InternalToken) == place;

    is_out_of_sight || has_not_moved
}

fn forget_keyboard(ui: &AppWindow) {
    ui.window()
        .set_virtual_keyboard(Default::default(), Default::default(), InternalToken);
}

fn show_focused_field(ui: &AppWindow) {
    let focused = WindowInner::from_pub(ui.window())
        .focus_item
        .borrow()
        .upgrade();

    let behavior = if ui.global::<Motion>().get_on() {
        ScrollBehavior::Smooth
    } else {
        ScrollBehavior::Instant
    };

    if let Some(field) = focused {
        field.try_scroll_into_visible(behavior);
        pull_below_the_bar(ui, &field, behavior);
    }
}

fn pull_below_the_bar(ui: &AppWindow, field: &ItemRc, behavior: ScrollBehavior) {
    let bar = ui.global::<ShellLayout>().get_page_top();
    let covered = bar + BELOW_THE_BAR - top_of(field);

    if covered <= 0.0 {
        return;
    }

    let behind_the_bar = iter::successors(parent_of(field), parent_of)
        .filter(|parent| top_of(parent) <= 0.0)
        .find_map(|parent| Some((parent.downcast::<Flickable>()?, parent)));

    if let Some((page, item)) = behind_the_bar {
        let page = page.as_pin_ref();
        let left = -page.content_x().get();
        let top = -page.content_y().get() - covered;

        page.scroll_to(&item, LogicalPosition::new(left, top), behavior);
    }
}

fn parent_of(item: &ItemRc) -> Option<ItemRc> {
    item.parent_item(ParentItemTraversalMode::StopAtPopups)
}

fn top_of(item: &ItemRc) -> f32 {
    item.map_to_window(item.geometry().origin).y
}

#[cfg(any(test, target_os = "android"))]
pub fn measure_texts_again(ui: &AppWindow) {
    let window = ui.window();
    let scale_factor = window.scale_factor();

    for scale_factor in [scale_factor * HARDLY_LARGER, scale_factor] {
        let _heard =
            window.dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor });
    }
}

pub fn is_touched(ui: &Weak<AppWindow>) -> bool {
    ui.upgrade()
        .is_some_and(|ui| ui.global::<Form>().get_touch())
}

pub fn fills_screen(ui: &AppWindow) -> bool {
    if BUILT_FOR_TOUCH {
        ui.global::<VideoData>().get_fullscreen()
    } else {
        ui.window().is_fullscreen()
    }
}

pub fn fill_screen(ui: &AppWindow, on: bool) {
    if !BUILT_FOR_TOUCH {
        ui.window().set_fullscreen(on);
    }

    ui.global::<VideoData>().set_fullscreen(on);
}

pub fn show_seen(ui: &AppWindow, seen: bool) {
    let motion = ui.global::<Motion>();

    if motion.get_seen() == seen {
        return;
    }

    let form = ui.global::<Form>();

    motion.set_seen(seen);
    #[cfg(target_os = "ios")]
    crate::mobile::show_seen(seen);

    if !form.get_touch() {
        return;
    }

    form.invoke_shown(seen);

    if seen {
        ui.global::<ReminderData>().invoke_seen();
    } else if !ui.global::<VideoData>().get_small_window() {
        leave_video(ui);
    }
}

#[cfg(target_os = "ios")]
fn leave_video(ui: &AppWindow) {
    use crate::mobile::small_window;

    if !small_window::may_still_open() {
        pause_video(ui);
        return;
    }

    let weak = ui.as_weak();

    Timer::single_shot(small_window::OPENS_WITHIN, move || {
        if let Some(ui) = weak.upgrade()
            && !ui.global::<Motion>().get_seen()
            && !ui.global::<VideoData>().get_small_window()
        {
            small_window::stay_closed();
            pause_video(&ui);
        }
    });
}

#[cfg(not(target_os = "ios"))]
fn leave_video(ui: &AppWindow) {
    pause_video(ui);
}

fn pause_video(ui: &AppWindow) {
    let video = ui.global::<VideoData>();

    if !video.get_paused() {
        video.invoke_pause();
    }
}
