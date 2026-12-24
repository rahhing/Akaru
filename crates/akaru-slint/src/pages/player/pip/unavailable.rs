use crate::AppWindow;

pub(in crate::pages::player) struct Compact;

impl Compact {
    pub(in crate::pages::player) fn enter(_ui: &AppWindow, _aspect: f64) -> Option<Self> {
        None
    }

    pub(in crate::pages::player) fn exit(self, _ui: &AppWindow) {}
}
