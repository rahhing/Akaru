use std::sync::Arc;

use crate::{
    error::PlayerError,
    mpv::{MpvHandle, NodeValue},
};

const OUTPUT: &str = "gpu";
const SWITCH_OF_THE_DESKTOP: &str = "taskbar-progress";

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

        if self.has_given_up_on_the_window() {
            return Err(PlayerError::WindowRefused);
        }

        Ok(())
    }

    fn has_given_up_on_the_window(&self) -> bool {
        self.core
            .get_property_node("force-window")
            .is_ok_and(|kept| kept.as_bool() == Some(false))
    }

    pub fn resize(&self, width: i32, height: i32) -> Result<(), PlayerError> {
        self.core
            .set_property("android-surface-size", &format!("{width}x{height}"))
    }

    pub fn draw_again(&self) -> Result<(), PlayerError> {
        let is_on = self
            .core
            .get_property_node(SWITCH_OF_THE_DESKTOP)
            .is_ok_and(|value| value == NodeValue::Flag(true));

        self.core
            .set_property(SWITCH_OF_THE_DESKTOP, if is_on { "no" } else { "yes" })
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

#[cfg(test)]
mod tests {
    use std::{io, sync::mpsc, time::Duration};

    use parking_lot::Mutex;

    use crate::{MediaSource, PlayerSession, SessionConfig, StartupProfile};

    #[test]
    fn a_window_that_comes_while_a_film_loads_is_not_refused() {
        let session = PlayerSession::start(SessionConfig::new(StartupProfile::headless())).unwrap();
        let output = session.window_output();
        let (asked, asking) = mpsc::channel();
        let (answer, answered) = mpsc::channel::<()>();
        let answered = Mutex::new(answered);

        session
            .register_stream_protocol("slow", move |_| {
                let _heard = asked.send(());
                let _over = answered.lock().recv();

                Err(io::ErrorKind::NotFound.into())
            })
            .unwrap();

        let _loading = session.load(MediaSource::new("slow://film"));

        asking.recv_timeout(Duration::from_secs(10)).unwrap();

        let shown = output.show(0);

        output.release().unwrap();
        drop(answer);

        assert!(shown.is_ok(), "{shown:?}");
    }
}
