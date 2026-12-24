use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use slint::ComponentHandle;

use crate::{AppWindow, Form, Motor, MotorTap};

const APART: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Rest {
    last: Cell<Option<Instant>>,
}

impl Rest {
    fn allows(&self, now: Instant) -> bool {
        let is_rested = self
            .last
            .get()
            .is_none_or(|last| now.duration_since(last) >= APART);

        if is_rested {
            self.last.set(Some(now));
        }

        is_rested
    }
}

#[cfg_attr(not(any(mobile, test)), expect(dead_code))]
pub fn bind(ui: &AppWindow, tap: impl Fn(MotorTap) + 'static) {
    let rest = Rest::default();

    ui.global::<Motor>().on_tap(move |strength| {
        if rest.allows(Instant::now()) {
            tap(strength);
        }
    });
}

pub fn menu_opens(ui: &AppWindow) {
    let motor = ui.global::<Motor>();

    if motor.get_holding() {
        motor.invoke_tap(MotorTap::Firm);
    }
}

pub fn chapter_passes(ui: &AppWindow, from: &str, to: &str) {
    if ui.global::<Form>().get_touch() && !from.is_empty() && !to.is_empty() && from != to {
        ui.global::<Motor>().invoke_tap(MotorTap::Step);
    }
}

pub fn fails(ui: &AppWindow) {
    ui.global::<Motor>().invoke_tap(MotorTap::Fail);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_thing_is_felt_once() {
        let rest = Rest::default();
        let start = Instant::now();

        assert!(rest.allows(start));
        assert!(!rest.allows(start));
        assert!(!rest.allows(start + APART / 2));
        assert!(rest.allows(start + APART));
        assert!(!rest.allows(start + APART + APART / 2));
    }
}
