use tokio::runtime::Handle;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

use super::Mode;

pub struct Inhibitor;

impl Inhibitor {
    pub fn new(_runtime: &Handle) -> Self {
        Self
    }

    pub(super) fn set(&self, mode: Option<Mode>) {
        let flags = match mode {
            None => ES_CONTINUOUS,
            Some(Mode::Audio) => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
            Some(Mode::Video) => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        };

        unsafe { SetThreadExecutionState(flags) };
    }
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        self.set(None);
    }
}
