use std::path::PathBuf;

pub use akaru_app::{
    ActionOutcome, AniListId, ArtworkSet, AutoDownloaderTab, Availability, Card, CatalogKind,
    CatalogPlayTarget, CreditlessKind, CustomItemId, DebridItemRef, DebridProvider, DiscoverTab,
    DownloadsTab, EpisodeCard, EpisodeRef, ExtensionId, ExtensionsTab, HubId, ImdbId, LibraryId,
    LibraryTab, LinkDeviceId, LiveLink, LiveStartPosition, LiveTvTab, LocalFileId, MatchInboxTab,
    MediaAction, MediaDuration, MyListsTab, OnlineEpisodeRef, PeerFileRef, PersonKey, PlayLink,
    PlayMode, PlayTarget, PluginId, PluginPageId, Profile, ProfileId, Progress, RailKind, Route,
    SearchFilters, SearchMediaFormat, SearchMediaSeason, SearchMediaStatus, SearchOrder,
    SeriesEpisode, ServerId, ServerItemId, SettingsTab, SpecialCode, Timestamp, TitleKey,
    TitleKind, TitleTab, TmdbKey, TmdbKind, TorrentCandidateId, VersionId,
    link::InviteText,
    settings::{
        AccessibilitySettings, AppearanceSettings, BannerPosition, BannerSettings, BingeSettings,
        CardSize, ContentSettings, ContinueWatchingSort, HomeBanner, HomeItem, HomeLayout,
        HomeLibrarySource, HomeRailFilter, InterfaceSettings, InterfaceTweaks, KeyBinding,
        LibraryPresentation, LibrarySort, ListStatus, MenuItem, MotionPreference, NavigationLabels,
        NavigationPosition, NavigationSettings, NavigationStyle, Palette, PlayerSettings,
        PlayerStyle, Preloading, ProfileSettings, Rgb, ShortcutOverride, SortingSettings,
        SubtitleMode, TextSize, ThemePreset, ThemeScheme, ThemeSettings, TitleBanner,
        TitleBannerSize,
    },
    streaming::{
        StreamingEpisodeMapping, StreamingSettings, StreamingSource, TitleStreamingMap,
        TitleStreamingSettings, TorrentClient, TorrentClientEndpoint,
    },
};

macro_rules! string_ids {
    ($($type:ident),+ $(,)?) => {
        $(
            uniffi::custom_type!($type, String, {
                remote,
                lower: |id| id.into_inner(),
                try_lift: |value| Ok($type::new(value)),
            });
        )+
    };
}

string_ids!(
    CustomItemId,
    DebridItemRef,
    ExtensionId,
    HubId,
    ImdbId,
    LibraryId,
    LinkDeviceId,
    LocalFileId,
    OnlineEpisodeRef,
    PeerFileRef,
    PersonKey,
    PluginId,
    PluginPageId,
    ProfileId,
    ServerId,
    ServerItemId,
    SpecialCode,
    TorrentCandidateId,
    VersionId,
);

uniffi::custom_type!(AniListId, u32, { remote, lower: |id| id.get(), try_lift: |value| Ok(AniListId::new(value)) });
uniffi::custom_type!(InviteText, String, {
    remote,
    lower: |invite| invite.as_str().to_owned(),
    try_lift: |value| Ok(InviteText::parse(&value)?),
});
uniffi::custom_type!(MediaDuration, u64, {
    remote,
    lower: |value| value.as_millis(),
    try_lift: |value| Ok(MediaDuration::from_millis(value)),
});
uniffi::custom_type!(Timestamp, i64, {
    remote,
    lower: |value| value.unix_millis(),
    try_lift: |value| Ok(Timestamp::from_unix_millis(value)),
});
uniffi::custom_type!(PathBuf, String, {
    remote,
    lower: |path| path.to_string_lossy().into_owned(),
    try_lift: |value| Ok(PathBuf::from(value)),
});

#[derive(uniffi::Record)]
pub struct RgbChannels {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

uniffi::custom_type!(Rgb, RgbChannels, {
    remote,
    lower: |value| RgbChannels { red: value.0, green: value.1, blue: value.2 },
    try_lift: |value| Ok(Rgb(value.red, value.green, value.blue)),
});

macro_rules! remote_enums {
    ($($name:ident { $($item:ident),+ $(,)? })+) => {
        $(
            #[uniffi::remote(Enum)]
            pub enum $name { $($item),+ }
        )+
    };
}

remote_enums! {
    TitleKind { Anime, Show, Movie, Manga }
    TmdbKind { Movie, Tv }
    DebridProvider { TorBox, RealDebrid, AllDebrid, Premiumize }
    CreditlessKind { Opening, Ending }
    RailKind { ContinueWatching, Trending, NewThisSeason, Movies, OnDeck, RecentlyAdded }
    PlayMode { Next, Shuffle }
    CatalogKind { Movie, Show }
    LiveStartPosition { Ask, Beginning, Live }
    LibraryTab { Library, Collections, Playlists, Folders }
    LiveTvTab { Guide, Channels, Recordings, Rules }
    MyListsTab { Anime, Manga, Stats, MoviesAndTv }
    DiscoverTab { Anime, Schedule, Manga, MoviesAndTv }
    MatchInboxTab { ToReview, ScanSummaries, Ignored, Hidden }
    AutoDownloaderTab { Rules, Profiles, Queue, Settings }
    DownloadsTab { Queue, Saved, Rules }
    ExtensionsTab { Installed, Marketplace }
    SettingsTab {
        App, Interface, ProfilesAndAccounts, MediaServers, LocalLibrary, Playback, Player,
        ExternalPlayers, TorrentProvider, TorrentClient, TorrentStreaming, OnlineStreaming, Manga,
        DownloadsAndOffline, LiveTv, AkaruLink, RemoteControl, Discord, Requests, LogsAndCache,
        Appearance, KeyboardShortcuts, ExportAndImport, About, AutoDownloader, Home, MediaSources,
    }
    NavigationLabels { IconsOnly, OnHover, Always }
    NavigationPosition { Style, Left, Right, Top, Bottom }
    NavigationStyle { Classic, Floating }
    PlayerStyle { Match, Islands, Floating, BigType }
    SubtitleMode { Always, ForeignAudio, SignsOnly, Off }
    CardSize { Compact, Default, Large }
    SearchOrder { Relevant, Score, Popular, Trending, Newest, Title }
    SearchMediaFormat { Tv, TvShort, Movie, Special, Ova, Ona, Music, Manga, Novel, OneShot }
    SearchMediaSeason { Winter, Spring, Summer, Fall }
    SearchMediaStatus { Finished, Releasing, NotYetReleased, Cancelled, Hiatus }
    ThemeScheme { Dark, Light, System }
    ThemePreset { Default, Midnight, DeepPurple, DesertFlower, Pink, Sun, Jjk, Rainforest, Mono, Oled, Ember, Glacier, Forest, Plum, Paper, Custom }
    ContinueWatchingSort { AirDateNewestFirst, LastWatched }
    LibrarySort { Title, Score, AirDate, LastUpdated }
    HomeBanner { Dynamic, Custom, None }
    BannerPosition { Top, Center, Bottom }
    TitleBanner { Default, BlurWhenUnavailable, DimWhenUnavailable, HideWhenUnavailable, Dim, Blur, Hide }
    TitleBannerSize { Large, Smaller }
    MenuItem { Home, Libraries, LiveTv, Music, Schedule, Manga, MyLists, Discover, Search, Torrents, Debrid, MatchInbox, AutoDownloader, Downloads, AkaruLink, Extensions, Settings }
    Preloading { Disabled, Intent, FasterIntent, Viewport }
    MotionPreference { System, Reduce, Full }
    TextSize { System, Small, Medium, Large, ExtraLarge }
    HomeLibrarySource { Unified, AniList, Local }
    LibraryPresentation { Grid, Rail }
    ListStatus { Watching, Paused, Planning, Completed, Dropped }
}

#[uniffi::remote(Enum)]
pub enum TitleTab {
    Library,
    Torrent,
    Debrid,
    Online,
    Plugin {
        plugin: PluginId,
        page: PluginPageId,
    },
}

#[uniffi::remote(Enum)]
pub enum TitleKey {
    AniList(AniListId),
    Tmdb(TmdbKey),
    Server {
        server: ServerId,
        item: ServerItemId,
    },
    Custom {
        source: ExtensionId,
        item: CustomItemId,
    },
}

#[uniffi::remote(Record)]
pub struct TmdbKey {
    pub kind: TmdbKind,
    pub id: u32,
}

#[uniffi::remote(Record)]
pub struct ArtworkSet {
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum EpisodeRef {
    Main { number: u32 },
    Special { code: SpecialCode },
    Creditless { kind: CreditlessKind, index: u32 },
    Movie,
}

#[uniffi::remote(Enum)]
pub enum Availability {
    LocalFile(LocalFileId),
    ServerItem {
        server: ServerId,
        item: ServerItemId,
        version: Option<VersionId>,
    },
    DebridCached {
        provider: DebridProvider,
        item: DebridItemRef,
    },
    TorrentCandidate(TorrentCandidateId),
    Online {
        provider: ExtensionId,
        episode: OnlineEpisodeRef,
    },
    Peer {
        device: LinkDeviceId,
        file: PeerFileRef,
    },
}

#[uniffi::remote(Record)]
pub struct Card {
    pub key: TitleKey,
    pub title: String,
    pub kind: TitleKind,
    pub year: u16,
    pub score: Option<u8>,
    pub artwork: ArtworkSet,
    pub genres: Vec<String>,
    pub episode_count: u32,
    pub watched: bool,
    pub progress: Option<Progress>,
    pub playable_sources: Vec<Availability>,
    pub server_copy: Option<TitleKey>,
    pub episode: Option<SeriesEpisode>,
}

#[uniffi::remote(Record)]
pub struct SeriesEpisode {
    pub series: Option<String>,
    pub season: Option<u32>,
    pub number: Option<u32>,
}

#[uniffi::remote(Record)]
pub struct Progress {
    pub episode: EpisodeRef,
    pub position: MediaDuration,
    pub duration: MediaDuration,
}

#[uniffi::remote(Record)]
pub struct EpisodeCard {
    pub title_key: TitleKey,
    pub reference: EpisodeRef,
    pub season: Option<u32>,
    pub title: String,
    pub overview: String,
    pub thumbnail: Option<String>,
    pub duration: Option<MediaDuration>,
    pub availability: Vec<Availability>,
}

#[uniffi::remote(Record)]
pub struct Profile {
    pub id: ProfileId,
    pub display_name: String,
    pub plex_home_user_uuid: Option<String>,
    pub created_at: Timestamp,
    pub pin_required: bool,
    pub avatar: Option<Timestamp>,
    pub last_used_at: Option<Timestamp>,
    pub set_up: bool,
}

#[uniffi::remote(Record)]
pub struct PlayLink {
    pub target: PlayTarget,
    pub mode: PlayMode,
    pub profile: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum PlayTarget {
    Item {
        server: ServerId,
        item: ServerItemId,
    },
    Catalog(CatalogPlayTarget),
}

#[uniffi::remote(Record)]
pub struct CatalogPlayTarget {
    pub kind: CatalogKind,
    pub tmdb: Option<i64>,
    pub tvdb: Option<i64>,
    pub imdb: Option<ImdbId>,
    pub plex_hash: Option<String>,
}

#[uniffi::remote(Record)]
pub struct LiveLink {
    pub channel: String,
    pub server: Option<ServerId>,
    pub start: LiveStartPosition,
    pub profile: Option<String>,
}

#[uniffi::remote(Record)]
pub struct SearchFilters {
    pub query: String,
    pub genres: Vec<String>,
    pub kinds: Vec<TitleKind>,
    pub year: Option<u16>,
    pub order: SearchOrder,
    pub format: Option<SearchMediaFormat>,
    pub season: Option<SearchMediaSeason>,
    pub release: Option<SearchMediaStatus>,
    pub tag: Option<String>,
    pub minimum_score: Option<u8>,
    pub include_adult: Option<bool>,
}

#[uniffi::remote(Enum)]
pub enum Route {
    Home,
    Libraries,
    Library {
        server: ServerId,
        library: LibraryId,
        tab: LibraryTab,
    },
    LiveTv {
        tab: LiveTvTab,
    },
    Album {
        server: ServerId,
        item: ServerItemId,
    },
    Artist {
        server: ServerId,
        item: ServerItemId,
    },
    Schedule,
    Manga,
    Novels,
    MyLists {
        tab: MyListsTab,
    },
    Discover {
        tab: DiscoverTab,
    },
    Search {
        filters: SearchFilters,
    },
    Title {
        key: TitleKey,
        tab: TitleTab,
    },
    MangaTitle {
        id: AniListId,
    },
    Person {
        key: PersonKey,
    },
    Torrents,
    Debrid,
    MatchInbox {
        tab: MatchInboxTab,
    },
    AutoDownloader {
        tab: AutoDownloaderTab,
    },
    Downloads {
        tab: DownloadsTab,
    },
    Extensions {
        tab: ExtensionsTab,
    },
    PluginPage {
        plugin: PluginId,
        page: PluginPageId,
    },
    Settings {
        tab: SettingsTab,
    },
    Open {
        profile: Option<String>,
    },
    Play {
        link: PlayLink,
    },
    Tune {
        link: LiveLink,
    },
    Invite {
        invite: InviteText,
    },
    ExternalPlayerReturn {
        uri: String,
    },
}

#[uniffi::remote(Enum)]
pub enum MediaAction {
    OpenTitle {
        key: TitleKey,
    },
    Play {
        key: TitleKey,
        episode: Option<EpisodeRef>,
    },
    MarkWatched {
        key: TitleKey,
    },
    MarkUnwatched {
        key: TitleKey,
    },
    AddToList {
        key: TitleKey,
    },
    Download {
        key: TitleKey,
    },
    Match {
        key: TitleKey,
    },
    Delete {
        key: TitleKey,
    },
    Request {
        key: TitleKey,
    },
    ShareToWatchTogether {
        key: TitleKey,
    },
}

#[uniffi::remote(Enum)]
pub enum ActionOutcome {
    Navigate { route: Route },
    WatchStateChanged { key: TitleKey, watched: bool },
    DownloadQueued { key: TitleKey, added: u32 },
}

#[uniffi::remote(Record)]
pub struct ProfileSettings {
    pub interface: InterfaceSettings,
    pub home: HomeLayout,
    pub appearance: AppearanceSettings,
    pub player: PlayerSettings,
    pub shortcuts: Vec<ShortcutOverride>,
    pub streaming: StreamingSettings,
}

#[uniffi::remote(Record)]
pub struct StreamingSettings {
    pub online_provider: String,
    pub torrent_provider: String,
    pub torrent_resolution: String,
    pub dub: bool,
    pub manual_torrent_selection: bool,
    pub torrent_client: TorrentClient,
    pub qbittorrent: Option<TorrentClientEndpoint>,
    pub transmission: Option<TorrentClientEndpoint>,
    pub debrid: Option<DebridProvider>,
    pub titles: TitleStreamingMap,
}

uniffi::custom_type!(TitleStreamingMap, std::collections::HashMap<u32, TitleStreamingSettings>, {
    remote,
    lower: |map| map.0.into_iter().collect(),
    try_lift: |map| Ok(TitleStreamingMap(map.into_iter().collect())),
});

#[uniffi::remote(Enum)]
pub enum TorrentClient {
    BuiltIn,
    QBittorrent,
    Transmission,
}

#[uniffi::remote(Record)]
pub struct TorrentClientEndpoint {
    pub url: String,
    pub username: String,
}

#[uniffi::remote(Record)]
pub struct TitleStreamingSettings {
    pub online_provider: String,
    pub online_server: String,
    pub online_quality: String,
    pub dub: Option<bool>,
    pub source: Option<StreamingSource>,
    pub mappings: Vec<StreamingEpisodeMapping>,
}

#[uniffi::remote(Enum)]
pub enum StreamingSource {
    Online,
    Torrent,
    Debrid,
}

#[uniffi::remote(Record)]
pub struct StreamingEpisodeMapping {
    pub provider: String,
    pub dub: bool,
    pub series_id: String,
    pub episode_offset: i32,
}

#[uniffi::remote(Record)]
pub struct AppearanceSettings {
    pub navigation_position: NavigationPosition,
    pub accent: Option<Rgb>,
    pub extension_theme: Option<String>,
    pub continue_watching_card_size: CardSize,
    pub media_card_size: CardSize,
    pub navigation_style: NavigationStyle,
    pub navigation_transparency: u8,
    pub style: String,
}

#[uniffi::remote(Record)]
pub struct PlayerSettings {
    pub subtitle_mode: SubtitleMode,
    pub subtitle_scale_percent: u8,
    pub subtitle_language: String,
    pub audio_language: String,
    pub volume: u8,
    pub speed_percent: u16,
    pub binge: Option<BingeSettings>,
    pub force_opengl: Option<bool>,
    pub show_video_details: bool,
    pub style: PlayerStyle,
    pub pause_screen: bool,
}

#[uniffi::remote(Record)]
pub struct BingeSettings {
    pub auto_skip_intro: bool,
    pub auto_skip_recap: bool,
    pub auto_skip_credits: bool,
    pub auto_play_next: bool,
}

#[uniffi::remote(Record)]
pub struct ShortcutOverride {
    pub binding: String,
    pub chord: KeyBinding,
}

#[uniffi::remote(Record)]
pub struct KeyBinding {
    pub key: String,
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

#[uniffi::remote(Record)]
pub struct InterfaceSettings {
    pub theme: ThemeSettings,
    pub sorting: SortingSettings,
    pub banners: BannerSettings,
    pub tweaks: InterfaceTweaks,
    pub navigation: NavigationSettings,
    pub content: ContentSettings,
    pub accessibility: AccessibilitySettings,
}

#[uniffi::remote(Record)]
pub struct Palette {
    pub background: Rgb,
    pub accent: Rgb,
}

#[uniffi::remote(Record)]
pub struct ThemeSettings {
    pub scheme: ThemeScheme,
    pub preset: ThemePreset,
    pub palette: Palette,
    pub legacy_light_palette: Option<Palette>,
}

#[uniffi::remote(Record)]
pub struct SortingSettings {
    pub continue_watching: ContinueWatchingSort,
    pub anime_library: LibrarySort,
    pub manga_library: LibrarySort,
}

#[uniffi::remote(Record)]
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

#[uniffi::remote(Record)]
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

#[uniffi::remote(Record)]
pub struct NavigationSettings {
    pub labels: NavigationLabels,
    pub unpinned_items: Vec<MenuItem>,
    pub preloading: Preloading,
}

#[uniffi::remote(Record)]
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

#[uniffi::remote(Record)]
pub struct AccessibilitySettings {
    pub motion: MotionPreference,
    pub interface_zoom_percent: u8,
    pub text_size: TextSize,
    pub trailers_on_tv: bool,
    pub hero_rotation: bool,
}

#[uniffi::remote(Record)]
pub struct HomeLayout {
    pub library_source: HomeLibrarySource,
    pub items: Vec<HomeItem>,
}

#[uniffi::remote(Enum)]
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

#[uniffi::remote(Record)]
pub struct HomeRailFilter {
    pub genres: Vec<String>,
    pub year: Option<u16>,
}
