use akaru_types::{HubId, LibraryId, ServerId, TitleKey, stable_enum, tagged_serde};
use serde::{Deserialize, Serialize};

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
