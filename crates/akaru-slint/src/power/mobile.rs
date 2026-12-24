use tokio::runtime::Handle;

use super::Mode;
use crate::mobile;

pub struct Inhibitor;

impl Inhibitor {
    pub fn new(_runtime: &Handle) -> Self {
        Self
    }

    pub(super) fn set(&self, mode: Option<Mode>) {
        mobile::keep_screen_on(mode == Some(Mode::Video));
    }
}
