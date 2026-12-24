use akaru_core::DomainEvent;

use crate::{App, DownloadError};

impl App {
    pub fn is_offline_mode(&self) -> bool {
        self.downloads.is_offline_mode()
    }

    pub fn set_offline_mode(&self, offline: bool) -> Result<(), DownloadError> {
        self.downloads.set_offline_mode(offline)?;

        if offline {
            self.link.suspend(&self.scope.runtime());
        } else if let Ok((_, profile)) = self.media_profile() {
            profile.retry_servers.notify_one();
        }
        if let Some(profile) = self.active_profile() {
            self.scope.emit(DomainEvent::SettingsChanged {
                profile: profile.id,
            });
        }

        Ok(())
    }
}
