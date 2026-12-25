use std::rc::{Rc, Weak};

use super::super::{PlayerController, WindowMode};
use crate::AppWindow;

pub(in crate::pages::player) struct Compact;

impl Compact {
    pub(in crate::pages::player) fn enter(
        _ui: &AppWindow,
        _aspect: f64,
        _controller: Weak<PlayerController>,
    ) -> Option<Rc<Self>> {
        None
    }

    pub(in crate::pages::player) fn sync(&self, _ui: &AppWindow, _aspect: f64) {}

    pub(in crate::pages::player) fn exit(&self, _ui: &AppWindow, _mode: Option<WindowMode>) {}
}
