use std::path::PathBuf;

use akaru_types::stable_enum;
use serde::{Deserialize, Serialize};

use super::ThemeSettings;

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
