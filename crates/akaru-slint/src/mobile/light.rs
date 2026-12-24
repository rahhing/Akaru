use std::cell::Cell;

use super::{give_light_back, light_screen, screen_light};
use crate::AppWindow;

#[derive(Clone, Copy)]
struct Chosen {
    usual: f32,
    now: f32,
}

#[derive(Default)]
pub struct ScreenLight(Cell<Option<Chosen>>);

impl ScreenLight {
    pub fn change(&self, ui: &AppWindow, by: f32) -> Option<f32> {
        let before = self
            .0
            .get()
            .or_else(|| screen_light(ui).map(|usual| Chosen { usual, now: usual }))?;
        let now = (before.now + by).clamp(0.0, 1.0);

        light_screen(ui, now);
        self.0.set(Some(Chosen { now, ..before }));

        Some(now)
    }

    pub fn hold(&self, ui: &AppWindow, on: bool) {
        match self.0.get() {
            Some(chosen) if on => light_screen(ui, chosen.now),
            Some(chosen) => give_light_back(ui, chosen.usual),
            None => {}
        }
    }

    pub fn end(&self, ui: &AppWindow) {
        self.hold(ui, false);
        self.0.set(None);
    }
}
