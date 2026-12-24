use std::sync::Arc;

use crate::{
    error::PlayerError,
    mpv::{MpvHandle, NodeValue},
};

const OUTPUT: &str = "gpu";

#[derive(Clone)]
pub struct WindowOutput {
    core: Arc<MpvHandle>,
}

impl WindowOutput {
    pub(crate) fn new(core: Arc<MpvHandle>) -> Self {
        Self { core }
    }

    pub fn show(&self, window: i64) -> Result<(), PlayerError> {
        self.core.set_property("wid", &window.to_string())?;
        self.core.set_property("force-window", "yes")?;
        self.core.set_property("vo", OUTPUT)?;
        self.core.set_property("vid", "auto")?;

        match self.core.get_property_node("current-vo") {
            Ok(NodeValue::String(output)) if output == OUTPUT => Ok(()),
            _ => Err(PlayerError::WindowRefused),
        }
    }

    pub fn resize(&self, width: i32, height: i32) -> Result<(), PlayerError> {
        self.core
            .set_property("android-surface-size", &format!("{width}x{height}"))
    }

    pub fn release(&self) -> Result<(), PlayerError> {
        self.core.set_property("vid", "no")?;
        self.core.set_property("force-window", "no")?;
        self.core.set_property("vo", "null")?;
        self.core.set_property("wid", "0")
    }

    pub fn hand_to_render_api(&self) -> Result<(), PlayerError> {
        self.release()?;
        self.core.set_property("hwdec", "auto-safe")?;
        self.core.set_property("vo", "libmpv")?;
        self.core.set_property("vid", "auto")
    }
}
