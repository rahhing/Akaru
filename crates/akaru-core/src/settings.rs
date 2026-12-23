use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    path::PathBuf,
};

pub use akaru_export::SettingsTransferError;
use akaru_store::{Record, RecordError};
use akaru_types::{HubId, LibraryId, ServerId, TitleKey, stable_enum, tagged_serde};
use serde::{Deserialize, Deserializer, Serialize, de::IntoDeserializer};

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

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct ProfileSettingsV1 {
    interface: InterfaceSettingsV1,
    home: HomeLayout,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct ProfileSettingsV2 {
    interface: InterfaceSettingsV1,
    home: HomeLayout,
    appearance: AppearanceSettingsV1,
    player: PlayerSettingsV1,
    shortcuts: Vec<ShortcutOverride>,
}

type ProfileSettingsV3 =
    LegacyProfile<AppearanceSettingsV1, NavigationSettingsV1, PlayerSettingsV1>;
type ProfileSettingsV4 = LegacyProfile<AppearanceSettingsV1, NavigationSettingsV1>;
type ProfileSettingsV5 = LegacyProfile<AppearanceSettingsV1>;
type ProfileSettingsV6 = LegacyProfile<AppearanceSettingsV2>;
type ProfileSettingsV7 = LegacyProfile<AppearanceSettingsV3>;
type ProfileSettingsV8 = LegacyProfile<AppearanceSettingsV4>;
type ProfileSettingsV10 = LegacyProfile<AppearanceSettingsV5>;

#[derive(Default, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LegacyProfile<A, N = NavigationSettingsV2, P = PlayerSettings> {
    interface: InterfaceSettingsV1<N>,
    home: HomeLayout,
    #[serde(default)]
    appearance: A,
    #[serde(default)]
    player: P,
    #[serde(default)]
    shortcuts: Vec<ShortcutOverride>,
    #[serde(default)]
    streaming: StreamingSettings,
}

impl<A: Into<AppearanceSettings>, N: Into<NavigationSettingsV2>, P: Into<PlayerSettings>>
    LegacyProfile<A, N, P>
{
    fn migrate(self, version: u16) -> ProfileSettings {
        let mut appearance = self.appearance.into();
        let interface = self.interface;
        let old = interface.navigation.into();

        appearance.navigation_position = NavigationPosition::Top;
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
struct AppearanceSettingsV5 {
    navigation_position: NavigationPosition,
    accent: Option<Rgb>,
    extension_theme: Option<String>,
    #[serde(default)]
    continue_watching_card_size: CardSize,
    #[serde(default)]
    media_card_size: CardSize,
    #[serde(default)]
    navigation_style: NavigationStyle,
    #[serde(default = "default_navigation_transparency")]
    navigation_transparency: u8,
    #[serde(default, rename = "navigation_blur")]
    _navigation_blur: bool,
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
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct AppearanceSettingsV4 {
    navigation_position: NavigationPosition,
    accent: Option<Rgb>,
    extension_theme: Option<String>,
    continue_watching_card_size: CardSize,
    media_card_size: CardSize,
    navigation_style: NavigationStyle,
    navigation_transparency: u8,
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
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct AppearanceSettingsV3 {
    navigation_position: NavigationPosition,
    accent: Option<Rgb>,
    extension_theme: Option<String>,
    continue_watching_card_size: CardSize,
    media_card_size: CardSize,
    navigation_style: NavigationStyle,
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
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct AppearanceSettingsV2 {
    navigation_position: NavigationPosition,
    accent: Option<Rgb>,
    extension_theme: Option<String>,
    continue_watching_card_size: CardSize,
    media_card_size: CardSize,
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
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct AppearanceSettingsV1 {
    navigation_position: NavigationPosition,
    accent: Option<Rgb>,
    extension_theme: Option<String>,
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
struct InterfaceSettingsV1<N = NavigationSettingsV1> {
    theme: ThemeSettings,
    sorting: SortingSettings,
    banners: BannerSettings,
    tweaks: InterfaceTweaks,
    navigation: N,
    content: ContentSettings,
    accessibility: AccessibilitySettings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct NavigationSettingsV1 {
    expand_sidebar_on_hover: bool,
    disable_sidebar_transparency: bool,
    hide_top_navbar: Option<bool>,
    #[serde(deserialize_with = "renamed_menu_items")]
    unpinned_items: Vec<MenuItem>,
    preloading: Preloading,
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
struct NavigationSettingsV2 {
    expand_sidebar_on_hover: bool,
    #[serde(default)]
    keep_sidebar_expanded: bool,
    disable_sidebar_transparency: bool,
    hide_top_navbar: Option<bool>,
    unpinned_items: Vec<MenuItem>,
    preloading: Preloading,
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
struct PlayerSettingsV1 {
    subtitles_enabled: bool,
    subtitle_scale_percent: u8,
    subtitle_language: String,
    audio_language: String,
    volume: u8,
    speed_percent: u16,
    binge: Option<BingeSettings>,
    force_opengl: Option<bool>,
}

impl From<PlayerSettingsV1> for PlayerSettings {
    fn from(old: PlayerSettingsV1) -> Self {
        Self {
            subtitles_enabled: old.subtitles_enabled,
            subtitle_scale_percent: old.subtitle_scale_percent,
            subtitle_language: old.subtitle_language,
            audio_language: old.audio_language,
            volume: old.volume,
            speed_percent: old.speed_percent,
            binge: old.binge,
            force_opengl: old.force_opengl,
            show_video_details: false,
        }
    }
}

impl Record for ProfileSettings {
    const VERSION: u16 = 11;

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
            _ => {
                return Err(RecordError::UnsupportedVersion {
                    found: version,
                    current: Self::VERSION,
                });
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct StreamingSettings {
    pub online_provider: String,
    pub torrent_provider: String,
    pub torrent_resolution: String,
    pub dub: bool,
    pub manual_torrent_selection: bool,
    pub torrent_client: TorrentClient,
    pub qbittorrent: Option<TorrentClientEndpoint>,
    pub transmission: Option<TorrentClientEndpoint>,
    pub debrid: Option<akaru_types::DebridProvider>,
    pub titles: TitleStreamingMap,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct TitleStreamingMap(pub BTreeMap<u32, TitleStreamingSettings>);

impl Deref for TitleStreamingMap {
    type Target = BTreeMap<u32, TitleStreamingSettings>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for TitleStreamingMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TorrentClient {
    #[default]
    BuiltIn,
    QBittorrent,
    Transmission,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TorrentClientEndpoint {
    pub url: String,
    pub username: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TitleStreamingSettings {
    pub online_provider: String,
    pub online_server: String,
    pub online_quality: String,
    pub dub: Option<bool>,
    pub source: Option<StreamingSource>,
    pub mappings: Vec<StreamingEpisodeMapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum StreamingSource {
    Online,
    Torrent,
    Debrid,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct StreamingEpisodeMapping {
    pub provider: String,
    pub dub: bool,
    pub series_id: String,
    pub episode_offset: i32,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum NavigationPosition {
        Left = "left",
        Right = "right",
        #[default]
        Top = "top",
        Bottom = "bottom",
    }
}

pub const DEFAULT_NAVIGATION_TRANSPARENCY: u8 = 40;

fn default_navigation_transparency() -> u8 {
    DEFAULT_NAVIGATION_TRANSPARENCY
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AppearanceSettings {
    pub navigation_position: NavigationPosition,
    pub accent: Option<Rgb>,
    pub extension_theme: Option<String>,
    #[serde(default)]
    pub continue_watching_card_size: CardSize,
    #[serde(default)]
    pub media_card_size: CardSize,
    #[serde(default)]
    pub navigation_style: NavigationStyle,
    #[serde(default = "default_navigation_transparency")]
    pub navigation_transparency: u8,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            navigation_position: NavigationPosition::default(),
            accent: None,
            extension_theme: None,
            continue_watching_card_size: CardSize::default(),
            media_card_size: CardSize::default(),
            navigation_style: NavigationStyle::default(),
            navigation_transparency: DEFAULT_NAVIGATION_TRANSPARENCY,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavigationStyle {
    #[default]
    Classic,
    Floating,
}

impl Serialize for NavigationStyle {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Classic => "classic",
            Self::Floating => "floating",
        })
    }
}

impl<'de> Deserialize<'de> for NavigationStyle {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tag = String::deserialize(deserializer)?;
        match tag.as_str() {
            // Previous versions wrote exactly these three tags. Preserve the
            // rest of that profile (including position and transparency) on load.
            "classic" | "glass" | "accent" | "grouped" => Ok(Self::Classic),
            "floating" => Ok(Self::Floating),
            _ => Err(serde::de::Error::unknown_variant(
                &tag,
                &["classic", "floating"],
            )),
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum CardSize {
        Compact = "compact",
        #[default]
        Default = "default",
        Large = "large",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayerSettings {
    pub subtitles_enabled: bool,
    pub subtitle_scale_percent: u8,
    pub subtitle_language: String,
    pub audio_language: String,
    pub volume: u8,
    pub speed_percent: u16,
    pub binge: Option<BingeSettings>,
    pub force_opengl: Option<bool>,
    pub show_video_details: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            subtitles_enabled: true,
            subtitle_scale_percent: 100,
            subtitle_language: String::new(),
            audio_language: String::new(),
            volume: 100,
            speed_percent: 100,
            binge: None,
            force_opengl: None,
            show_video_details: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct BingeSettings {
    pub auto_skip_intro: bool,
    pub auto_skip_recap: bool,
    pub auto_skip_credits: bool,
    pub auto_play_next: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ShortcutOverride {
    pub binding: String,
    pub chord: KeyBinding,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct KeyBinding {
    pub key: String,
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl ProfileSettings {
    pub fn export(&self) -> Result<Vec<u8>, SettingsTransferError> {
        akaru_export::export_profile_settings(self)
    }

    pub fn import(input: &[u8]) -> Result<Self, SettingsTransferError> {
        match akaru_export::import_profile_settings(input) {
            Err(SettingsTransferError::Decode(error)) => {
                akaru_export::import_profile_settings::<ProfileSettingsV10>(input)
                    .map(|old| old.migrate(10))
                    .map_err(|_| SettingsTransferError::Decode(error))
            }
            result => result,
        }
    }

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

        if player.volume > 100 {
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
    #[error("volume {0}% is outside 0–100%")]
    Volume(u8),
    #[error("playback speed {0}% is outside 25–300%")]
    PlaybackSpeed(u16),
    #[error("invalid preferred track language {0:?}")]
    TrackLanguage(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct InterfaceSettings {
    pub theme: ThemeSettings,
    pub sorting: SortingSettings,
    pub banners: BannerSettings,
    pub tweaks: InterfaceTweaks,
    pub navigation: NavigationSettings,
    pub content: ContentSettings,
    pub accessibility: AccessibilitySettings,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ThemeScheme {
        #[default]
        Dark = "dark",
        Light = "light",
        System = "system",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ThemePreset {
        Default = "default",
        Midnight = "midnight",
        DeepPurple = "deep-purple",
        DesertFlower = "desert-flower",
        Pink = "pink",
        Sun = "sun",
        Jjk = "jjk",
        Rainforest = "rainforest",
        Mono = "mono",
        #[default]
        Oled = "oled",
        Ember = "ember",
        Glacier = "glacier",
        Forest = "forest",
        Plum = "plum",
        Paper = "paper",
        Custom = "custom",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Palette {
    pub background: Rgb,
    pub accent: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ThemeSettings {
    pub scheme: ThemeScheme,
    pub preset: ThemePreset,
    pub palette: Palette,
    pub legacy_light_palette: Option<Palette>,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            scheme: ThemeScheme::default(),
            preset: ThemePreset::default(),
            palette: Palette {
                background: Rgb(0, 0, 0),
                accent: Rgb(237, 237, 237),
            },
            legacy_light_palette: None,
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ContinueWatchingSort {
        #[default]
        AirDateNewestFirst = "air-date-newest",
        LastWatched = "last-watched",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum LibrarySort {
        #[default]
        Title = "title",
        Score = "score",
        AirDate = "air-date",
        LastUpdated = "last-updated",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SortingSettings {
    pub continue_watching: ContinueWatchingSort,
    pub anime_library: LibrarySort,
    pub manga_library: LibrarySort,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum HomeBanner {
        #[default]
        Dynamic = "dynamic",
        Custom = "custom",
        None = "none",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum BannerPosition {
        Top = "top",
        #[default]
        Center = "center",
        Bottom = "bottom",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TitleBanner {
        #[default]
        Default = "default",
        BlurWhenUnavailable = "blur-when-unavailable",
        DimWhenUnavailable = "dim-when-unavailable",
        HideWhenUnavailable = "hide-when-unavailable",
        Dim = "dim",
        Blur = "blur",
        Hide = "hide",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TitleBannerSize {
        #[default]
        Large = "large",
        Smaller = "smaller",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct BannerSettings {
    pub home: HomeBanner,
    pub background_image: Option<PathBuf>,
    pub background_opacity: u8,
    pub banner_image: Option<PathBuf>,
    pub banner_position: BannerPosition,
    pub banner_opacity: u8,
    pub title: TitleBanner,
    pub title_size: TitleBannerSize,
}

impl Default for BannerSettings {
    fn default() -> Self {
        Self {
            home: HomeBanner::Dynamic,
            background_image: None,
            background_opacity: 10,
            banner_image: None,
            banner_position: BannerPosition::Center,
            banner_opacity: 100,
            title: TitleBanner::Default,
            title_size: TitleBannerSize::Large,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct InterfaceTweaks {
    pub remove_genre_selector: bool,
    pub blurring_effects: bool,
    pub title_blurred_background: bool,
    pub anime_card_unwatched_count: bool,
    pub manga_card_unread_count: bool,
    pub glassy_cards: bool,
    pub legacy_episode_cards: bool,
    pub hide_episode_summary: bool,
    pub hide_episode_file_name: bool,
    pub disable_carousel_auto_scroll: bool,
    pub smaller_carousel_episode_cards: bool,
}

impl Default for InterfaceTweaks {
    fn default() -> Self {
        Self {
            remove_genre_selector: false,
            blurring_effects: false,
            title_blurred_background: false,
            anime_card_unwatched_count: false,
            manga_card_unread_count: true,
            glassy_cards: false,
            legacy_episode_cards: false,
            hide_episode_summary: false,
            hide_episode_file_name: false,
            disable_carousel_auto_scroll: false,
            smaller_carousel_episode_cards: false,
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum MenuItem {
        Home = "home",
        Libraries = "libraries",
        LiveTv = "live-tv",
        Music = "music",
        Schedule = "schedule",
        Manga = "manga",
        MyLists = "my-lists",
        Discover = "discover",
        Search = "search",
        Torrents = "torrents",
        Debrid = "debrid",
        MatchInbox = "match-inbox",
        AutoDownloader = "auto-downloader",
        Downloads = "downloads",
        AkaruLink = "akaru-link",
        Extensions = "extensions",
        Settings = "settings",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Preloading {
        Disabled = "disabled",
        #[default]
        Intent = "intent",
        FasterIntent = "faster-intent",
        Viewport = "viewport",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct NavigationSettings {
    pub labels: NavigationLabels,
    pub unpinned_items: Vec<MenuItem>,
    pub preloading: Preloading,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum NavigationLabels {
        IconsOnly = "icons-only",
        #[default]
        OnHover = "on-hover",
        Always = "always",
    }
}

impl NavigationSettings {
    pub fn label_choice(&self) -> &'static str {
        match self.labels {
            NavigationLabels::IconsOnly => "Icons only",
            NavigationLabels::OnHover => "On hover",
            NavigationLabels::Always => "Always",
        }
    }

    pub fn set_label_choice(&mut self, value: &str) {
        self.labels = match value {
            "Icons only" => NavigationLabels::IconsOnly,
            "On hover" => NavigationLabels::OnHover,
            "Always" => NavigationLabels::Always,
            _ => return,
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ContentSettings {
    pub hide_spoilers: bool,
    pub hide_spoiler_thumbnails: bool,
    pub hide_spoiler_titles: bool,
    pub hide_spoiler_descriptions: bool,
    pub skip_next_episode_spoilers: bool,
    pub hide_audience_score: bool,
    pub adult_content: bool,
    pub blur_adult_content: bool,
    pub disable_card_trailers: bool,
}

impl Default for ContentSettings {
    fn default() -> Self {
        Self {
            hide_spoilers: false,
            hide_spoiler_thumbnails: true,
            hide_spoiler_titles: true,
            hide_spoiler_descriptions: true,
            skip_next_episode_spoilers: false,
            hide_audience_score: false,
            adult_content: false,
            blur_adult_content: false,
            disable_card_trailers: false,
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum MotionPreference {
        #[default]
        System = "system",
        Reduce = "reduce",
        Full = "full",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TextSize {
        #[default]
        System = "system",
        Small = "small",
        Medium = "medium",
        Large = "large",
        ExtraLarge = "extra-large",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AccessibilitySettings {
    pub motion: MotionPreference,
    pub interface_zoom_percent: u8,
    pub text_size: TextSize,
    pub trailers_on_tv: bool,
    pub hero_rotation: bool,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        Self {
            motion: MotionPreference::System,
            interface_zoom_percent: 100,
            text_size: TextSize::System,
            trailers_on_tv: false,
            hero_rotation: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HomeLayout {
    pub library_source: HomeLibrarySource,
    pub items: Vec<HomeItem>,
}

impl Default for HomeLayout {
    fn default() -> Self {
        Self {
            library_source: HomeLibrarySource::Unified,
            items: vec![
                HomeItem::ContinueWatching,
                HomeItem::AnimeLibrary {
                    presentation: LibraryPresentation::Grid,
                    statuses: vec![
                        ListStatus::Watching,
                        ListStatus::Paused,
                        ListStatus::Planning,
                        ListStatus::Completed,
                        ListStatus::Dropped,
                    ],
                },
            ],
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum HomeLibrarySource {
        #[default]
        Unified = "unified",
        AniList = "anilist",
        Local = "local",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum LibraryPresentation {
        Grid = "grid",
        Rail = "rail",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ListStatus {
        Watching = "watching",
        Paused = "paused",
        Planning = "planning",
        Completed = "completed",
        Dropped = "dropped",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct HomeRailFilter {
    pub genres: Vec<String>,
    pub year: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeItem {
    ContinueWatching,
    ContinueWatchingHero,
    AnimeLibrary {
        presentation: LibraryPresentation,
        statuses: Vec<ListStatus>,
    },
    MyLists,
    LocalAnimeLibrary,
    UpcomingLibraryEpisodes,
    AiredRecently,
    MissedSequels,
    ScheduleCalendar,
    LibraryStats,
    DiscoverHero,
    AnimeRail {
        filter: HomeRailFilter,
    },
    MangaRail {
        filter: HomeRailFilter,
    },
    ContinueReading,
    MangaLibrary,
    CenteredTitle {
        title: TitleKey,
    },
    ServerHub {
        server: ServerId,
        library: Option<LibraryId>,
        hub: HubId,
    },
    OnNow,
    RecentlyPlayed,
    Downloaded,
}

tagged_serde! {
    HomeItem,
    "continue-watching" => ContinueWatching,
    "continue-watching-hero" => ContinueWatchingHero,
    "anime-library" => AnimeLibrary { presentation, statuses },
    "my-lists" => MyLists,
    "local-anime-library" => LocalAnimeLibrary,
    "upcoming-library-episodes" => UpcomingLibraryEpisodes,
    "aired-recently" => AiredRecently,
    "missed-sequels" => MissedSequels,
    "schedule-calendar" => ScheduleCalendar,
    "library-stats" => LibraryStats,
    "discover-hero" => DiscoverHero,
    "anime-rail" => AnimeRail { filter },
    "manga-rail" => MangaRail { filter },
    "continue-reading" => ContinueReading,
    "manga-library" => MangaLibrary,
    "centered-title" => CenteredTitle { title },
    "server-hub" => ServerHub { server, library, hub },
    "on-now" => OnNow,
    "recently-played" => RecentlyPlayed,
    "downloaded" => Downloaded,
}

#[cfg(test)]
mod tests {
    use akaru_store::Record;

    use super::{
        InterfaceSettingsV1, NavigationLabels, NavigationPosition, NavigationSettingsV1,
        PlayerSettingsV1, ProfileSettings, ProfileSettingsV1, ProfileSettingsV2, ProfileSettingsV3,
        ProfileSettingsV4, Rgb, SettingsError, SettingsTransferError,
    };

    #[test]
    fn version_one_records_keep_their_interface_and_gain_default_appearance() {
        let old = ProfileSettingsV1 {
            interface: InterfaceSettingsV1 {
                navigation: NavigationSettingsV1 {
                    expand_sidebar_on_hover: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            home: Default::default(),
        };
        let payload = postcard::to_allocvec(&old).unwrap();
        let upgraded = ProfileSettings::upgrade(1, &payload).unwrap();

        assert_eq!(upgraded.interface.theme, old.interface.theme);
        assert_eq!(
            upgraded.interface.accessibility,
            old.interface.accessibility
        );
        assert_eq!(
            upgraded.interface.navigation.labels,
            NavigationLabels::OnHover
        );
        assert_eq!(upgraded.home, old.home);
        assert_eq!(
            upgraded.appearance.navigation_position,
            NavigationPosition::Top
        );
        assert!(upgraded.shortcuts.is_empty());
        assert!(ProfileSettings::upgrade(10, &payload).is_err());
    }

    #[test]
    fn version_two_records_keep_player_and_appearance_settings() {
        let appearance = super::AppearanceSettingsV1 {
            navigation_position: NavigationPosition::Right,
            ..Default::default()
        };
        let old = ProfileSettingsV2 {
            interface: Default::default(),
            home: Default::default(),
            appearance,
            player: PlayerSettingsV1 {
                volume: 39,
                ..Default::default()
            },
            shortcuts: Vec::new(),
        };
        let payload = postcard::to_allocvec(&old).unwrap();
        let upgraded = ProfileSettings::upgrade(2, &payload).unwrap();

        assert_eq!(
            upgraded.appearance,
            super::AppearanceSettings {
                navigation_position: NavigationPosition::Top,
                ..old.appearance.into()
            }
        );
        assert_eq!(upgraded.player, old.player.clone().into());
        assert_eq!(upgraded.player.volume, 39);
        assert_eq!(upgraded.streaming, Default::default());
    }

    #[test]
    fn version_three_records_keep_everything_and_hide_video_details() {
        let old = ProfileSettingsV3 {
            interface: Default::default(),
            home: Default::default(),
            appearance: Default::default(),
            player: PlayerSettingsV1 {
                volume: 42,
                force_opengl: Some(true),
                ..Default::default()
            },
            shortcuts: Vec::new(),
            streaming: super::StreamingSettings {
                dub: true,
                ..Default::default()
            },
        };
        let payload = postcard::to_allocvec(&old).unwrap();
        let upgraded = ProfileSettings::upgrade(3, &payload).unwrap();

        assert_eq!(upgraded.player.volume, 42);
        assert_eq!(upgraded.player.force_opengl, Some(true));
        assert!(!upgraded.player.show_video_details);
        assert!(upgraded.streaming.dub);
    }

    #[test]
    fn version_four_records_keep_everything_and_leave_the_sidebar_unpinned() {
        let old = ProfileSettingsV4 {
            interface: InterfaceSettingsV1 {
                navigation: NavigationSettingsV1 {
                    expand_sidebar_on_hover: true,
                    disable_sidebar_transparency: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            home: Default::default(),
            appearance: Default::default(),
            player: super::PlayerSettings {
                volume: 57,
                show_video_details: true,
                ..Default::default()
            },
            shortcuts: Vec::new(),
            streaming: Default::default(),
        };
        let payload = postcard::to_allocvec(&old).unwrap();
        let upgraded = ProfileSettings::upgrade(4, &payload).unwrap();
        let navigation = &upgraded.interface.navigation;

        assert_eq!(navigation.labels, NavigationLabels::OnHover);
        assert_eq!(upgraded.appearance.navigation_transparency, 0);
        assert_eq!(upgraded.player.volume, 57);
        assert!(upgraded.player.show_video_details);
    }

    #[test]
    fn version_five_card_sizes_default_to_unchanged() {
        let old = super::ProfileSettingsV5 {
            interface: Default::default(),
            home: Default::default(),
            appearance: super::AppearanceSettingsV1 {
                navigation_position: NavigationPosition::Bottom,
                accent: Some(Rgb(1, 2, 3)),
                extension_theme: Some("example".into()),
            },
            player: Default::default(),
            shortcuts: Vec::new(),
            streaming: Default::default(),
        };
        let payload = postcard::to_allocvec(&old).unwrap();
        let upgraded = ProfileSettings::upgrade(5, &payload).unwrap();

        assert_eq!(
            upgraded.appearance,
            super::AppearanceSettings {
                navigation_position: NavigationPosition::Top,
                ..old.appearance.into()
            }
        );
        assert_eq!(
            upgraded.appearance.continue_watching_card_size,
            super::CardSize::Default
        );
        assert_eq!(
            upgraded.appearance.media_card_size,
            super::CardSize::Default
        );
    }

    #[test]
    fn version_six_keeps_card_sizes_and_defaults_to_classic_navigation() {
        let old = super::ProfileSettingsV6 {
            interface: Default::default(),
            home: Default::default(),
            appearance: super::AppearanceSettingsV2 {
                navigation_position: NavigationPosition::Right,
                continue_watching_card_size: super::CardSize::Large,
                media_card_size: super::CardSize::Compact,
                ..Default::default()
            },
            player: Default::default(),
            shortcuts: Vec::new(),
            streaming: Default::default(),
        };
        let upgraded = ProfileSettings::upgrade(6, &postcard::to_allocvec(&old).unwrap()).unwrap();
        let expected: super::AppearanceSettings = old.appearance.into();

        assert_eq!(
            upgraded.appearance,
            super::AppearanceSettings {
                navigation_position: NavigationPosition::Top,
                navigation_transparency: 40,
                ..expected
            }
        );
        assert_eq!(
            upgraded.appearance.navigation_style,
            super::NavigationStyle::Classic
        );
    }

    #[test]
    fn version_seven_preserves_style_and_opens_up_the_navigation() {
        let old = super::ProfileSettingsV7 {
            interface: Default::default(),
            home: Default::default(),
            appearance: super::AppearanceSettingsV3 {
                navigation_style: super::NavigationStyle::Floating,
                navigation_position: NavigationPosition::Right,
                continue_watching_card_size: super::CardSize::Large,
                ..Default::default()
            },
            player: Default::default(),
            shortcuts: Vec::new(),
            streaming: Default::default(),
        };
        let upgraded = ProfileSettings::upgrade(7, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(
            upgraded.appearance.navigation_style,
            super::NavigationStyle::Floating
        );
        assert_eq!(upgraded.appearance.navigation_transparency, 40);
        assert_eq!(
            upgraded.appearance.navigation_position,
            NavigationPosition::Top
        );
    }

    #[test]
    fn old_navigation_migrates_in_stored_profiles_and_backups() {
        for (expand, keep, labels) in [
            (false, false, NavigationLabels::OnHover),
            (false, true, NavigationLabels::OnHover),
            (true, false, NavigationLabels::OnHover),
            (true, true, NavigationLabels::Always),
        ] {
            for (version, solid, percent, expected) in [
                (9, false, 0, 40),
                (10, false, 0, 0),
                (10, true, 65, 0),
                (10, false, 65, 65),
                (10, false, 100, 40),
            ] {
                let mut old = super::ProfileSettingsV10::default();

                let nav = &mut old.interface.navigation;

                nav.expand_sidebar_on_hover = expand;
                nav.keep_sidebar_expanded = keep;
                nav.disable_sidebar_transparency = solid;
                nav.hide_top_navbar = Some(true);
                nav.unpinned_items = vec![super::MenuItem::Music];
                old.appearance.navigation_position = NavigationPosition::Right;
                old.appearance.navigation_transparency = percent;
                old.appearance._navigation_blur = true;
                old.player.volume = 55;

                let upgraded =
                    ProfileSettings::upgrade(version, &postcard::to_allocvec(&old).unwrap())
                        .unwrap();

                assert_eq!(upgraded.interface.navigation.labels, labels);
                assert_eq!(
                    upgraded.interface.navigation.unpinned_items,
                    old.interface.navigation.unpinned_items
                );
                assert_eq!(upgraded.appearance.navigation_transparency, expected);
                assert_eq!(
                    upgraded.appearance.navigation_position,
                    NavigationPosition::Top
                );
                assert_eq!(upgraded.player.volume, 55);

                if version == 10 {
                    let backup = akaru_export::export_profile_settings(&old).unwrap();

                    assert_eq!(ProfileSettings::import(&backup).unwrap(), upgraded);
                }
            }
        }
    }

    #[test]
    fn new_profiles_start_on_top_and_keep_later_navigation_choices() {
        let mut settings = ProfileSettings::default();

        assert_eq!(
            settings.appearance.navigation_position,
            NavigationPosition::Top
        );
        assert_eq!(settings.appearance.navigation_transparency, 40);
        assert_eq!(settings.interface.navigation.label_choice(), "On hover");

        for (position, choice) in [
            (NavigationPosition::Left, "Icons only"),
            (NavigationPosition::Right, "On hover"),
            (NavigationPosition::Bottom, "Always"),
        ] {
            settings.appearance.navigation_position = position;
            settings.interface.navigation.set_label_choice(choice);
            settings.interface.navigation.set_label_choice("invalid");

            let payload = postcard::to_allocvec(&settings).unwrap();
            let stored: ProfileSettings = postcard::from_bytes(&payload).unwrap();

            assert_eq!(stored, settings);
            assert_eq!(stored.interface.navigation.label_choice(), choice);
            assert_eq!(
                ProfileSettings::import(&stored.export().unwrap()).unwrap(),
                settings
            );
        }
    }

    #[test]
    fn removed_navigation_styles_load_as_classic_without_losing_profile_settings() {
        #[derive(serde::Serialize)]
        struct LegacyAppearance<'a> {
            navigation_position: NavigationPosition,
            accent: Option<Rgb>,
            extension_theme: Option<String>,
            continue_watching_card_size: super::CardSize,
            media_card_size: super::CardSize,
            navigation_style: &'a str,
            navigation_transparency: u8,
            navigation_blur: bool,
        }

        #[derive(serde::Serialize)]
        struct LegacyProfile<'a> {
            interface: InterfaceSettingsV1<super::NavigationSettingsV2>,
            home: super::HomeLayout,
            appearance: LegacyAppearance<'a>,
            player: super::PlayerSettings,
            shortcuts: Vec<super::ShortcutOverride>,
            streaming: super::StreamingSettings,
        }

        for style in ["glass", "accent", "grouped"] {
            let legacy = LegacyProfile {
                interface: Default::default(),
                home: Default::default(),
                appearance: LegacyAppearance {
                    navigation_position: NavigationPosition::Bottom,
                    accent: Some(Rgb(31, 83, 177)),
                    extension_theme: None,
                    continue_watching_card_size: super::CardSize::Large,
                    media_card_size: super::CardSize::Compact,
                    navigation_style: style,
                    navigation_transparency: 48,
                    navigation_blur: true,
                },
                player: Default::default(),
                shortcuts: Vec::new(),
                streaming: Default::default(),
            };
            let bytes = postcard::to_allocvec(&legacy).unwrap();
            let stored = ProfileSettings::upgrade(10, &bytes).unwrap();
            let exported = akaru_export::export_profile_settings(&legacy).unwrap();
            let imported = ProfileSettings::import(&exported).unwrap();

            assert_eq!(stored, imported);
            assert_eq!(
                stored.appearance.navigation_style,
                super::NavigationStyle::Classic
            );
            assert_eq!(
                stored.appearance.navigation_position,
                NavigationPosition::Top
            );
            assert_eq!(stored.appearance.navigation_transparency, 48);
            assert_eq!(stored.appearance.accent, Some(Rgb(31, 83, 177)));
            assert_eq!(
                stored.appearance.continue_watching_card_size,
                super::CardSize::Large
            );
            assert_eq!(stored.appearance.media_card_size, super::CardSize::Compact);
        }
    }

    #[test]
    fn version_eight_keeps_navigation_transparency() {
        let old = super::ProfileSettingsV8 {
            interface: Default::default(),
            home: Default::default(),
            appearance: super::AppearanceSettingsV4 {
                navigation_style: super::NavigationStyle::Floating,
                navigation_position: NavigationPosition::Bottom,
                navigation_transparency: 75,
                ..Default::default()
            },
            player: Default::default(),
            shortcuts: vec![],
            streaming: Default::default(),
        };
        let upgraded = ProfileSettings::upgrade(8, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(
            upgraded.appearance,
            super::AppearanceSettings {
                navigation_position: NavigationPosition::Top,
                ..old.appearance.into()
            }
        );
        assert_eq!(upgraded.appearance.navigation_transparency, 75);
    }

    #[test]
    fn out_of_range_navigation_transparency_is_rejected() {
        let mut settings = ProfileSettings::default();

        settings.appearance.navigation_transparency = 101;

        assert_eq!(
            settings.validate(),
            Err(SettingsError::NavigationTransparency(101))
        );
    }

    #[test]
    fn appearance_survives_export_and_import() {
        let mut settings = ProfileSettings::default();

        settings.appearance.navigation_position = NavigationPosition::Bottom;
        settings.appearance.accent = Some(Rgb(0x39, 0xa7, 0x74));
        settings.appearance.extension_theme = Some("community.nord".into());
        settings.appearance.continue_watching_card_size = super::CardSize::Compact;
        settings.appearance.media_card_size = super::CardSize::Large;
        settings.appearance.navigation_style = super::NavigationStyle::Floating;
        settings.appearance.navigation_transparency = 64;
        settings.interface.navigation.labels = NavigationLabels::Always;

        let document = settings.export().unwrap();
        let imported = ProfileSettings::import(&document).unwrap();

        assert_eq!(imported, settings);
    }

    #[test]
    fn imports_reject_foreign_documents() {
        let foreign = br#"{"format":"something-else","formatVersion":1,"settings":{}}"#;
        let future = br#"{"format":"akaru-profile-settings","formatVersion":9,"settings":{}}"#;

        assert!(matches!(
            ProfileSettings::import(foreign),
            Err(SettingsTransferError::Format)
        ));
        assert!(matches!(
            ProfileSettings::import(future),
            Err(SettingsTransferError::Version(9))
        ));
        assert!(ProfileSettings::import(b"not json").is_err());
    }

    #[test]
    fn out_of_range_player_values_are_rejected() {
        let mut settings = ProfileSettings::default();

        settings.player.volume = 140;

        assert!(matches!(
            settings.validate(),
            Err(SettingsError::Volume(140))
        ));

        settings.player.volume = 80;
        settings.player.subtitle_language = "en; rm -rf".into();

        assert!(matches!(
            settings.validate(),
            Err(SettingsError::TrackLanguage(_))
        ));
    }
}
