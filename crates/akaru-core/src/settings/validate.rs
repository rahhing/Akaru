use super::{LOUDEST_VOLUME, ProfileSettings};

impl ProfileSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        let banners = &self.interface.banners;
        let zoom = self.interface.accessibility.interface_zoom_percent;

        if self.appearance.navigation_transparency > 100 {
            return Err(SettingsError::NavigationTransparency(
                self.appearance.navigation_transparency,
            ));
        }

        if banners.background_opacity > 100 {
            return Err(SettingsError::BackgroundOpacity(banners.background_opacity));
        }

        if banners.banner_opacity > 100 {
            return Err(SettingsError::BannerOpacity(banners.banner_opacity));
        }

        if !(80..=150).contains(&zoom) {
            return Err(SettingsError::InterfaceZoom(zoom));
        }

        let player = &self.player;

        if !(50..=200).contains(&player.subtitle_scale_percent) {
            return Err(SettingsError::SubtitleScale(player.subtitle_scale_percent));
        }

        if player.volume > LOUDEST_VOLUME {
            return Err(SettingsError::Volume(player.volume));
        }

        if !(25..=300).contains(&player.speed_percent) {
            return Err(SettingsError::PlaybackSpeed(player.speed_percent));
        }

        for language in [&player.subtitle_language, &player.audio_language] {
            if language.len() > 80
                || !language
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'-' | b',' | b' '))
            {
                return Err(SettingsError::TrackLanguage(language.clone()));
            }
        }

        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("navigation transparency {0}% is outside 0–100%")]
    NavigationTransparency(u8),
    #[error("background opacity {0}% is outside 0–100%")]
    BackgroundOpacity(u8),
    #[error("banner opacity {0}% is outside 0–100%")]
    BannerOpacity(u8),
    #[error("interface zoom {0}% is outside 80–150%")]
    InterfaceZoom(u8),
    #[error("subtitle scale {0}% is outside 50–200%")]
    SubtitleScale(u8),
    #[error("volume {0}% is outside 0–150%")]
    Volume(u8),
    #[error("playback speed {0}% is outside 25–300%")]
    PlaybackSpeed(u16),
    #[error("invalid preferred track language {0:?}")]
    TrackLanguage(String),
}
