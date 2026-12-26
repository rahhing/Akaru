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

const STOPS_IN_THE_DARK: bool = cfg!(target_os = "ios");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Audio,
    Video,
}

pub struct Power {
    backend: Option<platform::Inhibitor>,
    player: Cell<Option<Mode>>,
    music: Cell<bool>,
    host: Cell<bool>,
    downloads: Cell<bool>,
    carried: Cell<bool>,
    voices: Cell<bool>,
    requested: Cell<Option<Mode>>,
}

impl Power {
    pub fn new(runtime: &Handle, offline: bool) -> Self {
        Self {
            backend: (!offline && !cfg!(test)).then(|| platform::Inhibitor::new(runtime)),
            player: Cell::new(None),
            music: Cell::new(false),
            host: Cell::new(false),
            downloads: Cell::new(false),
            carried: Cell::new(false),
            voices: Cell::new(false),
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

    pub fn host(&self, reads: bool) {
        self.host.set(reads);
        self.sync();
    }

    pub fn downloads(&self, running: bool) {
        self.downloads.set(running && STOPS_IN_THE_DARK);
        self.sync();
    }

    #[cfg(target_os = "ios")]
    pub fn downloads_carried(&self, carried: bool) {
        self.carried.set(carried);
        self.sync();
    }

    pub fn voices(&self, loading: bool) {
        self.voices.set(loading && STOPS_IN_THE_DARK);
        self.sync();
    }

    fn sync(&self) {
        let downloads = self.downloads.get() && !self.carried.get();
        let download = (downloads || self.voices.get()).then_some(Mode::Video);
        let mode = download
            .or(self.player.get())
            .or_else(|| (self.music.get() || self.host.get()).then_some(Mode::Audio));

        if self.requested.replace(mode) != mode
            && let Some(backend) = &self.backend
        {
            backend.set(mode);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, Power};

    #[test]
    fn a_computer_stays_awake_while_it_reads_for_a_device() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let power = Power::new(runtime.handle(), true);

        power.host(true);

        assert!(power.requested.get() == Some(Mode::Audio));

        power.host(false);

        assert!(power.requested.get().is_none());
    }
}
