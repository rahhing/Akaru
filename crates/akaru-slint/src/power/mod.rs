#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(mobile)]
#[path = "mobile.rs"]
mod platform;

use std::cell::Cell;

use tokio::runtime::Handle;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Audio,
    Video,
}

pub struct Power {
    backend: Option<platform::Inhibitor>,
    player: Cell<Option<Mode>>,
    music: Cell<bool>,
    requested: Cell<Option<Mode>>,
}

impl Power {
    pub fn new(runtime: &Handle, offline: bool) -> Self {
        Self {
            backend: (!offline && !cfg!(test)).then(|| platform::Inhibitor::new(runtime)),
            player: Cell::new(None),
            music: Cell::new(false),
            requested: Cell::new(None),
        }
    }

    pub fn player(&self, playing: bool, video: bool) {
        self.player
            .set(playing.then_some(if video { Mode::Video } else { Mode::Audio }));
        self.sync();
    }

    pub fn music(&self, playing: bool) {
        self.music.set(playing);
        self.sync();
    }

    fn sync(&self) {
        let mode = self
            .player
            .get()
            .or_else(|| self.music.get().then_some(Mode::Audio));

        if self.requested.replace(mode) != mode
            && let Some(backend) = &self.backend
        {
            backend.set(mode);
        }
    }
}
