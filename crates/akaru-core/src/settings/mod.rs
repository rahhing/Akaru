mod appearance;
mod home;
mod interface;
mod legacy;
mod player;
mod streaming;
#[cfg(test)]
mod tests;
mod validate;

pub use akaru_export::SettingsTransferError;
pub use appearance::{
    AppearanceSettings, CardSize, DEFAULT_NAVIGATION_TRANSPARENCY, NavigationPosition,
    NavigationStyle, Palette, Rgb, ThemePreset, ThemeScheme, ThemeSettings,
};
pub use home::{
    HomeItem, HomeLayout, HomeLibrarySource, HomeRailFilter, LibraryPresentation, ListStatus,
};
pub use interface::{
    AccessibilitySettings, BannerPosition, BannerSettings, ContentSettings, ContinueWatchingSort,
    HomeBanner, InterfaceSettings, InterfaceTweaks, LibrarySort, MenuItem, MotionPreference,
    NavigationLabels, NavigationSettings, Preloading, SortingSettings, TextSize, TitleBanner,
    TitleBannerSize,
};
pub use player::{
    BingeSettings, DEFAULT_TRACK_LANGUAGE, KeyBinding, LOUDEST_VOLUME, PlayerSettings, PlayerStyle,
    ShortcutOverride, SubtitleMode,
};
use serde::{Deserialize, Serialize};
pub use streaming::{
    StreamingEpisodeMapping, StreamingSettings, StreamingSource, TitleStreamingMap,
    TitleStreamingSettings, TorrentClient, TorrentClientEndpoint,
};
pub use validate::SettingsError;

use self::legacy::{BackupMark, ProfileSettingsV10, ProfileSettingsV11, ProfileSettingsV12};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileSettings {
    pub interface: InterfaceSettings,
    pub home: HomeLayout,
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub player: PlayerSettings,
    #[serde(default)]
    pub shortcuts: Vec<ShortcutOverride>,
    #[serde(default)]
    pub streaming: StreamingSettings,
}

impl ProfileSettings {
    pub fn export(&self) -> Result<Vec<u8>, SettingsTransferError> {
        akaru_export::export_profile_settings(self)
    }

    pub fn import(input: &[u8]) -> Result<Self, SettingsTransferError> {
        let mark = akaru_export::import_profile_settings::<BackupMark>(input).unwrap_or_default();
        let current = if mark.precedes_styles() {
            akaru_export::import_profile_settings::<ProfileSettingsV11>(input).map(Self::from)
        } else if mark.precedes_track_defaults() {
            akaru_export::import_profile_settings::<ProfileSettingsV12>(input).map(Self::from)
        } else {
            akaru_export::import_profile_settings(input)
        };

        match current {
            Err(SettingsTransferError::Decode(error)) => {
                akaru_export::import_profile_settings::<ProfileSettingsV10>(input)
                    .map(|old| old.migrate(10))
                    .map_err(|_| SettingsTransferError::Decode(error))
            }
            result => result,
        }
    }
}
