use crate::{
    App, ProfileError, ProfileId, ProfilePreferenceError, ProfileSettings,
    settings,
};

#[derive(Debug, thiserror::Error)]
pub enum SettingsTransferError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    LegacyPlayback(#[from] ProfilePreferenceError),
    #[error(transparent)]
    Document(#[from] settings::SettingsTransferError),
}

impl App {
    pub async fn update_profile_settings(
        &self,
        profile: ProfileId,
        update: impl FnOnce(ProfileSettings) -> ProfileSettings + Send + 'static,
    ) -> Result<ProfileSettings, ProfileError> {
        let _switch = self.profile_switch.lock().await;

        self.scope.update_settings(profile, update).await
    }

    pub async fn export_profile_settings(&self) -> Result<Vec<u8>, SettingsTransferError> {
        let _switch = self.profile_switch.lock().await;
        let mut settings = self.settings()?;

        let playback = self.playback_preferences()?;

        settings.player.binge = Some(playback.binge());
        settings.player.force_opengl = Some(playback.force_opengl);

        Ok(settings.export()?)
    }

    pub async fn import_profile_settings(
        &self,
        profile: ProfileId,
        input: &[u8],
    ) -> Result<ProfileSettings, SettingsTransferError> {
        let settings = ProfileSettings::import(input)?;

        Ok(self.update_profile_settings(profile, |_| settings).await?)
    }
}
