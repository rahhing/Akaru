use std::sync::Arc;

use crate::{
    error::PlayerError,
    mpv::{MpvHandle, NodeValue},
};

const OUTPUT: &str = "gpu";
const SWITCH_OF_THE_DESKTOP: &str = "taskbar-progress";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilmWindow {
    Open,
    OpensWithTheFilm,
}

#[derive(Clone)]
pub struct WindowOutput {
    core: Arc<MpvHandle>,
}

impl WindowOutput {
    pub(crate) fn new(core: Arc<MpvHandle>) -> Self {
        Self { core }
    }

    pub fn show(&self, window: i64) -> Result<FilmWindow, PlayerError> {
        self.core.set_property("wid", &window.to_string())?;
        self.core.set_property("force-window", "yes")?;
        self.core.set_property("vo", OUTPUT)?;
        self.core.set_property("vid", "auto")?;

        if self.is_paused() {
            let _picture = self.core.seek_to_the_same_place();
        }

        self.window()
    }

    fn is_paused(&self) -> bool {
        self.core
            .get_property_node("pause")
            .is_ok_and(|paused| paused.as_bool() == Some(true))
    }

    pub fn window(&self) -> Result<FilmWindow, PlayerError> {
        if self.has_given_up_on_the_window() {
            return Err(PlayerError::WindowRefused);
        }

        Ok(if self.draws() {
            FilmWindow::Open
        } else {
            FilmWindow::OpensWithTheFilm
        })
    }

    fn has_given_up_on_the_window(&self) -> bool {
        self.core
            .get_property_node("force-window")
            .is_ok_and(|kept| kept.as_bool() == Some(false))
    }

    fn draws(&self) -> bool {
        self.core
            .get_property_node("current-vo")
            .is_ok_and(|output| output.as_str() == Some(OUTPUT))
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

    use super::FilmWindow;
    use crate::{MediaSource, PlayerSession, SessionConfig, StartupProfile};

    #[test]
    fn a_window_that_comes_while_a_film_loads_opens_with_the_film() {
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

        assert!(
            matches!(shown, Ok(FilmWindow::OpensWithTheFilm)),
            "{shown:?}"
        );
    }
}
