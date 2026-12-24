use std::time::Duration;

use crate::{
    AppWindow,
    media_controls::{Command, Properties},
};

pub struct Service;

impl Service {
    pub fn start(
        _ui: &slint::Weak<AppWindow>,
        _properties: Properties,
        _position: Duration,
        _apply: impl Fn(Command) + 'static,
    ) -> Self {
        Self
    }

    pub fn update(&self, _properties: Properties, _position: Duration, _seeked: bool) {}
}
