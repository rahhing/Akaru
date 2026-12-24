use akaru_store::{Record, RecordError};
#[cfg(test)]
use serde::Serialize;
use serde::{Deserialize, Deserializer, de::IntoDeserializer};

use super::{
    AccessibilitySettings, AppearanceSettings, BannerSettings, BingeSettings, CardSize,
    ContentSettings, DEFAULT_NAVIGATION_TRANSPARENCY, HomeLayout, InterfaceSettings,
    InterfaceTweaks, MenuItem, NavigationLabels, NavigationPosition, NavigationSettings,
    NavigationStyle, PlayerSettings, PlayerStyle, Preloading, ProfileSettings, Rgb,
    ShortcutOverride, SortingSettings, StreamingSettings, SubtitleMode, ThemeSettings,
    appearance::default_navigation_transparency, player::language_or_default,
};

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct ProfileSettingsV1 {
    pub(super) interface: InterfaceSettingsV1,
    pub(super) home: HomeLayout,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct ProfileSettingsV2 {
    pub(super) interface: InterfaceSettingsV1,
    pub(super) home: HomeLayout,
    pub(super) appearance: AppearanceSettingsV1,
    pub(super) player: PlayerSettingsV1,
    pub(super) shortcuts: Vec<ShortcutOverride>,
}

pub(super) type ProfileSettingsV3 =
    LegacyProfile<AppearanceSettingsV1, NavigationSettingsV1, PlayerSettingsV1>;
pub(super) type ProfileSettingsV4 = LegacyProfile<AppearanceSettingsV1, NavigationSettingsV1>;
pub(super) type ProfileSettingsV5 = LegacyProfile<AppearanceSettingsV1>;
pub(super) type ProfileSettingsV6 = LegacyProfile<AppearanceSettingsV2>;
pub(super) type ProfileSettingsV7 = LegacyProfile<AppearanceSettingsV3>;
pub(super) type ProfileSettingsV8 = LegacyProfile<AppearanceSettingsV4>;
pub(super) type ProfileSettingsV10 = LegacyProfile<AppearanceSettingsV5>;

pub(super) type ProfileSettingsV11 = RecentProfile<AppearanceSettingsV4, PlayerSettingsV2>;
pub(super) type ProfileSettingsV12 = RecentProfile<AppearanceSettings, PlayerSettingsV3>;

#[derive(Default, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct RecentProfile<A, P> {
    pub(super) interface: InterfaceSettings,
    pub(super) home: HomeLayout,
    pub(super) appearance: A,
    pub(super) player: P,
    pub(super) shortcuts: Vec<ShortcutOverride>,
    pub(super) streaming: StreamingSettings,
}

#[derive(Default, Deserialize)]
pub(super) struct BackupMark {
    #[serde(default)]
    appearance: Option<AppearanceMark>,
    #[serde(default)]
    player: Option<PlayerMark>,
}

#[derive(Deserialize)]
struct AppearanceMark {
    #[serde(default)]
    style: Option<String>,
}

#[derive(Deserialize)]
struct PlayerMark {
    #[serde(default)]
    subtitle_mode: Option<String>,
}

impl BackupMark {
    pub(super) fn precedes_styles(&self) -> bool {
        self.appearance
            .as_ref()
            .is_some_and(|appearance| appearance.style.is_none())
    }

    pub(super) fn precedes_track_defaults(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.subtitle_mode.is_none())
    }
}

fn unless_default(
    chosen: NavigationPosition,
    former_default: NavigationPosition,
) -> NavigationPosition {
    if chosen == former_default {
        NavigationPosition::Style
    } else {
        chosen
    }
}

impl From<ProfileSettingsV11> for ProfileSettings {
    fn from(old: ProfileSettingsV11) -> Self {
        let mut appearance = AppearanceSettings::from(old.appearance);

        appearance.navigation_position =
            unless_default(appearance.navigation_position, NavigationPosition::Top);

        Self {
            interface: old.interface,
            home: old.home,
            appearance,
            player: old.player.into(),
            shortcuts: old.shortcuts,
            streaming: old.streaming,
        }
    }
}

impl From<ProfileSettingsV12> for ProfileSettings {
    fn from(old: ProfileSettingsV12) -> Self {
        Self {
            interface: old.interface,
            home: old.home,
            appearance: old.appearance,
            player: old.player.into(),
            shortcuts: old.shortcuts,
            streaming: old.streaming,
        }
    }
}

#[derive(Default, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct LegacyProfile<A, N = NavigationSettingsV2, P = PlayerSettingsV2> {
    pub(super) interface: InterfaceSettingsV1<N>,
    pub(super) home: HomeLayout,
    #[serde(default)]
    pub(super) appearance: A,
    #[serde(default)]
    pub(super) player: P,
    #[serde(default)]
    pub(super) shortcuts: Vec<ShortcutOverride>,
    #[serde(default)]
    pub(super) streaming: StreamingSettings,
}

impl<A: Into<AppearanceSettings>, N: Into<NavigationSettingsV2>, P: Into<PlayerSettings>>
    LegacyProfile<A, N, P>
{
    pub(super) fn migrate(self, version: u16) -> ProfileSettings {
        let mut appearance = self.appearance.into();
        let interface = self.interface;
        let old = interface.navigation.into();

        appearance.navigation_position =
            unless_default(appearance.navigation_position, NavigationPosition::Left);
        appearance.navigation_transparency = match appearance.navigation_transparency {
            _ if old.disable_sidebar_transparency => 0,
            0 if version < 10 => DEFAULT_NAVIGATION_TRANSPARENCY,
            100 => DEFAULT_NAVIGATION_TRANSPARENCY,
            value => value,
        };

        ProfileSettings {
            interface: InterfaceSettings {
                theme: interface.theme,
                sorting: interface.sorting,
                banners: interface.banners,
                tweaks: interface.tweaks,
                navigation: old.into(),
                content: interface.content,
                accessibility: interface.accessibility,
            },
            home: self.home,
            appearance,
            player: self.player.into(),
            shortcuts: self.shortcuts,
            streaming: self.streaming,
        }
    }
}

#[derive(Default, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct AppearanceSettingsV5 {
    pub(super) navigation_position: NavigationPosition,
    pub(super) accent: Option<Rgb>,
    pub(super) extension_theme: Option<String>,
    #[serde(default)]
    pub(super) continue_watching_card_size: CardSize,
    #[serde(default)]
    pub(super) media_card_size: CardSize,
    #[serde(default)]
    pub(super) navigation_style: NavigationStyle,
    #[serde(default = "default_navigation_transparency")]
    pub(super) navigation_transparency: u8,
    #[serde(default, rename = "navigation_blur")]
    pub(super) _navigation_blur: bool,
}

impl From<AppearanceSettingsV5> for AppearanceSettings {
    fn from(old: AppearanceSettingsV5) -> Self {
        Self {
            navigation_position: old.navigation_position,
            accent: old.accent,
            extension_theme: old.extension_theme,
            continue_watching_card_size: old.continue_watching_card_size,
            media_card_size: old.media_card_size,
            navigation_style: old.navigation_style,
            navigation_transparency: old.navigation_transparency,
            style: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct AppearanceSettingsV4 {
    pub(super) navigation_position: NavigationPosition,
    pub(super) accent: Option<Rgb>,
    pub(super) extension_theme: Option<String>,
    pub(super) continue_watching_card_size: CardSize,
    pub(super) media_card_size: CardSize,
    pub(super) navigation_style: NavigationStyle,
    pub(super) navigation_transparency: u8,
}

impl From<AppearanceSettingsV4> for AppearanceSettings {
    fn from(old: AppearanceSettingsV4) -> Self {
        Self {
            navigation_position: old.navigation_position,
            accent: old.accent,
            extension_theme: old.extension_theme,
            continue_watching_card_size: old.continue_watching_card_size,
            media_card_size: old.media_card_size,
            navigation_style: old.navigation_style,
            navigation_transparency: old.navigation_transparency,
            style: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct AppearanceSettingsV3 {
    pub(super) navigation_position: NavigationPosition,
    pub(super) accent: Option<Rgb>,
    pub(super) extension_theme: Option<String>,
    pub(super) continue_watching_card_size: CardSize,
    pub(super) media_card_size: CardSize,
    pub(super) navigation_style: NavigationStyle,
}

impl From<AppearanceSettingsV3> for AppearanceSettings {
    fn from(old: AppearanceSettingsV3) -> Self {
        Self {
            navigation_position: old.navigation_position,
            accent: old.accent,
            extension_theme: old.extension_theme,
            continue_watching_card_size: old.continue_watching_card_size,
            media_card_size: old.media_card_size,
            navigation_style: old.navigation_style,
            navigation_transparency: 0,
            style: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct AppearanceSettingsV2 {
    pub(super) navigation_position: NavigationPosition,
    pub(super) accent: Option<Rgb>,
    pub(super) extension_theme: Option<String>,
    pub(super) continue_watching_card_size: CardSize,
    pub(super) media_card_size: CardSize,
}

impl From<AppearanceSettingsV2> for AppearanceSettings {
    fn from(old: AppearanceSettingsV2) -> Self {
        Self {
            navigation_position: old.navigation_position,
            accent: old.accent,
            extension_theme: old.extension_theme,
            continue_watching_card_size: old.continue_watching_card_size,
            media_card_size: old.media_card_size,
            navigation_style: NavigationStyle::default(),
            navigation_transparency: 0,
            style: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct AppearanceSettingsV1 {
    pub(super) navigation_position: NavigationPosition,
    pub(super) accent: Option<Rgb>,
    pub(super) extension_theme: Option<String>,
}

impl From<AppearanceSettingsV1> for AppearanceSettings {
    fn from(old: AppearanceSettingsV1) -> Self {
        Self {
            navigation_position: old.navigation_position,
            accent: old.accent,
            extension_theme: old.extension_theme,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct InterfaceSettingsV1<N = NavigationSettingsV1> {
    pub(super) theme: ThemeSettings,
    pub(super) sorting: SortingSettings,
    pub(super) banners: BannerSettings,
    pub(super) tweaks: InterfaceTweaks,
    pub(super) navigation: N,
    pub(super) content: ContentSettings,
    pub(super) accessibility: AccessibilitySettings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct NavigationSettingsV1 {
    pub(super) expand_sidebar_on_hover: bool,
    pub(super) disable_sidebar_transparency: bool,
    pub(super) hide_top_navbar: Option<bool>,
    #[serde(deserialize_with = "renamed_menu_items")]
    pub(super) unpinned_items: Vec<MenuItem>,
    pub(super) preloading: Preloading,
}

const RENAMED_LINK_ITEM: &str = "satra-link";

struct LegacyMenuItem(MenuItem);

impl<'de> Deserialize<'de> for LegacyMenuItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tag = String::deserialize(deserializer)?;

        if tag == RENAMED_LINK_ITEM {
            return Ok(Self(MenuItem::AkaruLink));
        }

        MenuItem::deserialize(tag.into_deserializer()).map(Self)
    }
}

fn renamed_menu_items<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<MenuItem>, D::Error> {
    let items = Vec::<LegacyMenuItem>::deserialize(deserializer)?;

    Ok(items.into_iter().map(|LegacyMenuItem(item)| item).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct NavigationSettingsV2 {
    pub(super) expand_sidebar_on_hover: bool,
    #[serde(default)]
    pub(super) keep_sidebar_expanded: bool,
    pub(super) disable_sidebar_transparency: bool,
    pub(super) hide_top_navbar: Option<bool>,
    pub(super) unpinned_items: Vec<MenuItem>,
    pub(super) preloading: Preloading,
}

impl From<NavigationSettingsV2> for NavigationSettings {
    fn from(old: NavigationSettingsV2) -> Self {
        Self {
            labels: match (old.expand_sidebar_on_hover, old.keep_sidebar_expanded) {
                (true, true) => NavigationLabels::Always,
                _ => NavigationLabels::OnHover,
            },
            unpinned_items: old.unpinned_items,
            preloading: old.preloading,
        }
    }
}

impl From<NavigationSettingsV1> for NavigationSettingsV2 {
    fn from(old: NavigationSettingsV1) -> Self {
        Self {
            expand_sidebar_on_hover: old.expand_sidebar_on_hover,
            keep_sidebar_expanded: false,
            disable_sidebar_transparency: old.disable_sidebar_transparency,
            hide_top_navbar: old.hide_top_navbar,
            unpinned_items: old.unpinned_items,
            preloading: old.preloading,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct PlayerSettingsV1 {
    pub(super) subtitles_enabled: bool,
    pub(super) subtitle_scale_percent: u8,
    pub(super) subtitle_language: String,
    pub(super) audio_language: String,
    pub(super) volume: u8,
    pub(super) speed_percent: u16,
    pub(super) binge: Option<BingeSettings>,
    pub(super) force_opengl: Option<bool>,
}

impl From<PlayerSettingsV1> for PlayerSettings {
    fn from(old: PlayerSettingsV1) -> Self {
        Self {
            subtitle_mode: SubtitleMode::from_switch(old.subtitles_enabled),
            subtitle_scale_percent: old.subtitle_scale_percent,
            subtitle_language: language_or_default(old.subtitle_language),
            audio_language: language_or_default(old.audio_language),
            volume: old.volume,
            speed_percent: old.speed_percent,
            binge: old.binge,
            force_opengl: old.force_opengl,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct PlayerSettingsV2 {
    pub(super) subtitles_enabled: bool,
    pub(super) subtitle_scale_percent: u8,
    pub(super) subtitle_language: String,
    pub(super) audio_language: String,
    pub(super) volume: u8,
    pub(super) speed_percent: u16,
    pub(super) binge: Option<BingeSettings>,
    pub(super) force_opengl: Option<bool>,
    pub(super) show_video_details: bool,
}

impl Default for PlayerSettingsV2 {
    fn default() -> Self {
        let current = PlayerSettings::default();

        Self {
            subtitles_enabled: true,
            subtitle_scale_percent: current.subtitle_scale_percent,
            subtitle_language: String::new(),
            audio_language: String::new(),
            volume: current.volume,
            speed_percent: current.speed_percent,
            binge: current.binge,
            force_opengl: current.force_opengl,
            show_video_details: current.show_video_details,
        }
    }
}

impl From<PlayerSettingsV2> for PlayerSettings {
    fn from(old: PlayerSettingsV2) -> Self {
        Self {
            subtitle_mode: SubtitleMode::from_switch(old.subtitles_enabled),
            subtitle_scale_percent: old.subtitle_scale_percent,
            subtitle_language: language_or_default(old.subtitle_language),
            audio_language: language_or_default(old.audio_language),
            volume: old.volume,
            speed_percent: old.speed_percent,
            binge: old.binge,
            force_opengl: old.force_opengl,
            show_video_details: old.show_video_details,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub(super) struct PlayerSettingsV3 {
    pub(super) subtitles_enabled: bool,
    pub(super) subtitle_scale_percent: u8,
    pub(super) subtitle_language: String,
    pub(super) audio_language: String,
    pub(super) volume: u8,
    pub(super) speed_percent: u16,
    pub(super) binge: Option<BingeSettings>,
    pub(super) force_opengl: Option<bool>,
    pub(super) show_video_details: bool,
    pub(super) style: PlayerStyle,
    pub(super) pause_screen: bool,
}

impl Default for PlayerSettingsV3 {
    fn default() -> Self {
        let current = PlayerSettings::default();

        Self {
            subtitles_enabled: true,
            subtitle_scale_percent: current.subtitle_scale_percent,
            subtitle_language: String::new(),
            audio_language: String::new(),
            volume: current.volume,
            speed_percent: current.speed_percent,
            binge: current.binge,
            force_opengl: current.force_opengl,
            show_video_details: current.show_video_details,
            style: current.style,
            pause_screen: current.pause_screen,
        }
    }
}

impl From<PlayerSettingsV3> for PlayerSettings {
    fn from(old: PlayerSettingsV3) -> Self {
        Self {
            subtitle_mode: SubtitleMode::from_switch(old.subtitles_enabled),
            subtitle_scale_percent: old.subtitle_scale_percent,
            subtitle_language: language_or_default(old.subtitle_language),
            audio_language: language_or_default(old.audio_language),
            volume: old.volume,
            speed_percent: old.speed_percent,
            binge: old.binge,
            force_opengl: old.force_opengl,
            show_video_details: old.show_video_details,
            style: old.style,
            pause_screen: old.pause_screen,
        }
    }
}

impl Record for ProfileSettings {
    const VERSION: u16 = 13;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        Ok(match version {
            1 => {
                let old = RecordError::decode::<ProfileSettingsV1>(payload)?;
                ProfileSettingsV4 {
                    interface: old.interface,
                    home: old.home,
                    ..Default::default()
                }
                .migrate(version)
            }
            2 => {
                let old = RecordError::decode::<ProfileSettingsV2>(payload)?;
                ProfileSettingsV3 {
                    interface: old.interface,
                    home: old.home,
                    appearance: old.appearance,
                    player: old.player,
                    shortcuts: old.shortcuts,
                    streaming: Default::default(),
                }
                .migrate(version)
            }
            3 => RecordError::decode::<ProfileSettingsV3>(payload)?.migrate(version),
            4 => RecordError::decode::<ProfileSettingsV4>(payload)?.migrate(version),
            5 => RecordError::decode::<ProfileSettingsV5>(payload)?.migrate(version),
            6 => RecordError::decode::<ProfileSettingsV6>(payload)?.migrate(version),
            7 => RecordError::decode::<ProfileSettingsV7>(payload)?.migrate(version),
            8 => RecordError::decode::<ProfileSettingsV8>(payload)?.migrate(version),
            9 | 10 => RecordError::decode::<ProfileSettingsV10>(payload)?.migrate(version),
            11 => RecordError::decode::<ProfileSettingsV11>(payload)?.into(),
            12 => RecordError::decode::<ProfileSettingsV12>(payload)?.into(),
            _ => {
                return Err(RecordError::UnsupportedVersion {
                    found: version,
                    current: Self::VERSION,
                });
            }
        })
    }
}
