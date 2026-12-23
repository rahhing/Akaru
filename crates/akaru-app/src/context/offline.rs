use crate::{App, DownloadError};

impl App {
    pub fn is_offline_mode(&self) -> bool {
        self.downloads.is_offline_mode()
    }

    pub fn set_offline_mode(&self, offline: bool) -> Result<(), DownloadError> {
        self.downloads.set_offline_mode(offline)?;

        if offline {
            self.link.suspend(&self.scope.runtime());
        }

        Ok(())
    }
}
