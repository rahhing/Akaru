use std::path::PathBuf;

use satra_store::Record;
use satra_types::{HubId, LibraryId, ServerId, TitleKey, stable_enum, tagged_serde};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileSettings {
    pub interface: InterfaceSettings,
    pub home: HomeLayout,
}

impl Record for ProfileSettings {}

impl ProfileSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        let banners = &self.interface.banners;
        let zoom = self.interface.accessibility.interface_zoom_percent;

        if banners.background_opacity > 100 {
            return Err(SettingsError::BackgroundOpacity(banners.background_opacity));
        }

        if banners.banner_opacity > 100 {
            return Err(SettingsError::BannerOpacity(banners.banner_opacity));
        }

        if !(80..=150).contains(&zoom) {
            return Err(SettingsError::InterfaceZoom(zoom));
        }

        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("background opacity {0}% is outside 0–100%")]
    BackgroundOpacity(u8),
    #[error("banner opacity {0}% is outside 0–100%")]
    BannerOpacity(u8),
    #[error("interface zoom {0}% is outside 80–150%")]
    InterfaceZoom(u8),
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
        #[default]
        Default = "default",
        Midnight = "midnight",
        DeepPurple = "deep-purple",
        DesertFlower = "desert-flower",
        Pink = "pink",
        Sun = "sun",
        Jjk = "jjk",
        Rainforest = "rainforest",
        Mono = "mono",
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
                background: Rgb(7, 7, 7),
                accent: Rgb(97, 82, 223),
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
        SatraLink = "satra-link",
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
    pub expand_sidebar_on_hover: bool,
    pub disable_sidebar_transparency: bool,
    pub hide_top_navbar: Option<bool>,
    pub unpinned_items: Vec<MenuItem>,
    pub preloading: Preloading,
}

impl NavigationSettings {
    pub fn hides_top_navbar(&self, is_tv: bool) -> bool {
        self.hide_top_navbar.unwrap_or(is_tv)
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
