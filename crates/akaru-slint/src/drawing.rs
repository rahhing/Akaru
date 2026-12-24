use crate::{AppWindow, framing, glow, smart_backdrop};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placing {
    AtOnce,
    Behind,
}

pub fn connect(ui: &AppWindow, placing: Placing) {
    glow::connect(ui);
    smart_backdrop::bind(ui);
    match placing {
        Placing::AtOnce => framing::bind(ui),
        Placing::Behind => framing::bind_behind(ui),
    }
}
