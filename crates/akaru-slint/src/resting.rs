use std::{
    mem,
    rc::{Rc, Weak},
};

use akaru_app::Device;
use slint::ComponentHandle;

use crate::{AppWindow, Form, Motion, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stay {
    Left,
    Back,
}

pub(crate) fn follow<T: 'static>(
    device: &Device,
    controller: Weak<T>,
    act: impl Fn(&Rc<T>, Stay) + 'static,
) {
    if !device.is_handheld() {
        return;
    }

    let mut conditions = device.watch();

    let mut last = *conditions.borrow_and_update();

    let _listening = slint::spawn_local(async move {
        while conditions.changed().await.is_ok() {
            let now = *conditions.borrow_and_update();
            let before = mem::replace(&mut last, now);

            let stay = if now.away {
                (!before.away).then_some(Stay::Left)
            } else {
                (now.visit != before.visit).then_some(Stay::Back)
            };

            let Some(controller) = controller.upgrade() else {
                return;
            };

            if let Some(stay) = stay {
                act(&controller, stay);
            }
        }
    });
}

pub fn connect(ui: &AppWindow, session: &Session) {
    let form = ui.global::<Form>();
    let device = session.app.device().clone();

    if !device.is_handheld() {
        return;
    }

    when_memory_is_short(&device, Rc::downgrade(&session.artwork), |artwork| {
        tracing::info!("memory is short");
        artwork.give_back();
    });
    form.on_shown(move |shown| device.show(shown));

    let _ = session.app.spare_the_device();

    stand_still(ui, session);
}

fn stand_still(ui: &AppWindow, session: &Session) {
    let weak = ui.as_weak();
    let mut conditions = session.app.device().watch();

    conditions.mark_changed();

    let _listening = slint::spawn_local(async move {
        while conditions.changed().await.is_ok() {
            let condition = *conditions.borrow_and_update();
            let Some(ui) = weak.upgrade() else {
                return;
            };

            tracing::info!(?condition, "the device changed");
            ui.global::<Motion>().set_calm(condition.spares_power());
        }
    });
}

pub(crate) fn when_memory_is_short<T: 'static>(
    device: &Device,
    holder: Weak<T>,
    give_back: impl Fn(&Rc<T>) + 'static,
) {
    if !device.is_handheld() {
        return;
    }

    let mut warnings = device.watch_memory();

    let _listening = slint::spawn_local(async move {
        while warnings.changed().await.is_ok() {
            let Some(holder) = holder.upgrade() else {
                return;
            };

            give_back(&holder);
        }
    });
}
