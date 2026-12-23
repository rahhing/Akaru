use akaru_app::{
    AniListId, LibraryId, LibraryTab, MatchInboxTab, MusicKind, Route, SearchConditions, ServerId,
    SettingsTab, TitleKey, TitleTab,
};

use super::{place::*, play::PlayRequest};
use crate::{
    PageKind,
    pages::{book_reader::BookRequest, manga_reader::ReaderRequest, novels::NovelRequest},
};

pub const SYNTHETIC_SERVER: &str = "synthetic";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Libraries,
    FirstLibrary(LibraryId),
    ServerTitle(String),
    Library {
        server: ServerId,
        library: LibraryId,
    },
    Discover,
    Title(TitleKey),
    MatchInbox(MatchInboxTab),
    Player(PlayRequest),
    SignIn,
    Accounts,
    MyLists(akaru_app::MyListsTab),
    Stats,
    Downloads(akaru_app::DownloadsTab),
    AutoDownloader(akaru_app::AutoDownloaderTab),
    AutoDownloadRule(TitleKey, String, Option<String>),
    Profiles,
    Onboarding,
    Schedule,
    Extensions(akaru_app::ExtensionsTab),
    Music,
    MusicDetail {
        key: TitleKey,
        kind: MusicKind,
    },
    Settings(SettingsTab),
    Search {
        conditions: Box<SearchConditions>,
        advanced: bool,
    },
    InstalledExtension(String),
    LiveTv(akaru_app::LiveTvTab),
    Manga,
    MangaTitle(AniListId),
    Novels,
    Novel(Box<NovelRequest>),
    MangaReader(ReaderRequest),
    Books,
    BookReader(Box<BookRequest>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    LiveTv,
    Music,
    Schedule,
    Manga,
    Novels,
    MyLists,
    Search,
    Person,
    Torrents,
    Debrid,
    AutoDownloader,
    Downloads,
    Extensions,
    PluginPage,
    Settings,
    ExternalPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unroutable {
    #[error("{0:?} is not part of this build yet")]
    NotBuilt(Destination),
    #[error("This navigation item is unavailable")]
    InvalidNavigation,
}

impl Page {
    pub fn from_route(route: Route) -> Result<Self, Unroutable> {
        match route {
            Route::Home | Route::Open { .. } => Ok(Self::Home),
            Route::Libraries => Ok(Self::Libraries),
            Route::Library {
                server, library, ..
            } => Ok(Self::Library { server, library }),
            Route::Discover {
                tab: akaru_app::DiscoverTab::Manga,
            } => Ok(Self::Manga),
            Route::Discover { .. } => Ok(Self::Discover),
            Route::Manga => Ok(Self::Manga),
            Route::Novels => Ok(Self::Novels),
            Route::MangaTitle { id } => Ok(Self::MangaTitle(id)),
            Route::Title { key, .. } => Ok(Self::Title(key)),
            Route::MatchInbox { tab } => Ok(Self::MatchInbox(tab)),
            Route::Settings { tab } if crate::pages::settings::panel(tab).is_some() => {
                Ok(Self::Settings(tab))
            }
            Route::MyLists {
                tab: akaru_app::MyListsTab::Stats,
            } => Ok(Self::Stats),
            Route::MyLists { tab } => Ok(Self::MyLists(tab)),
            Route::Schedule => Ok(Self::Schedule),
            Route::Album { server, item } => Ok(Self::MusicDetail {
                key: TitleKey::Server { server, item },
                kind: MusicKind::Album,
            }),
            Route::Artist { server, item } => Ok(Self::MusicDetail {
                key: TitleKey::Server { server, item },
                kind: MusicKind::Artist,
            }),
            Route::Downloads { tab } => Ok(Self::Downloads(tab)),
            Route::AutoDownloader { tab } => Ok(Self::AutoDownloader(tab)),
            Route::Extensions { tab } => Ok(Self::Extensions(tab)),
            Route::Play { link } => Ok(Self::Player(PlayRequest::Link(link))),
            Route::Tune { link } => Ok(Self::Player(PlayRequest::Live(link))),
            Route::LiveTv { tab } => Ok(Self::LiveTv(tab)),
            Route::Search { filters } => Ok(Self::Search {
                conditions: Box::new(filters.into()),
                advanced: false,
            }),
            other => Err(Unroutable::NotBuilt(Destination::of(&other))),
        }
    }

    pub fn from_rail(key: i32) -> Result<Self, Unroutable> {
        if key == RAIL_STATS {
            return Ok(Self::Stats);
        }
        if key == RAIL_MUSIC {
            return Ok(Self::Music);
        }

        let route = match key {
            RAIL_HOME => Route::Home,
            RAIL_LIBRARIES => Route::Libraries,
            RAIL_DISCOVER => Route::Discover {
                tab: Default::default(),
            },
            RAIL_SETTINGS => Route::Settings {
                tab: SettingsTab::App,
            },
            RAIL_LIVE_TV => Route::LiveTv {
                tab: Default::default(),
            },
            RAIL_SCHEDULE => Route::Schedule,
            RAIL_MANGA => Route::Manga,
            RAIL_NOVELS => Route::Novels,
            RAIL_LISTS => Route::MyLists {
                tab: Default::default(),
            },
            RAIL_MATCH_INBOX => Route::MatchInbox {
                tab: MatchInboxTab::ToReview,
            },
            RAIL_SEARCH => Route::Search {
                filters: Default::default(),
            },
            RAIL_EXTENSIONS => Route::Extensions {
                tab: Default::default(),
            },
            RAIL_DOWNLOADS => Route::Downloads {
                tab: Default::default(),
            },
            RAIL_AUTO_DOWNLOADER => Route::AutoDownloader {
                tab: Default::default(),
            },
            _ => return Err(Unroutable::InvalidNavigation),
        };

        Self::from_route(route)
    }

    pub fn title(key: TitleKey) -> Self {
        Route::Title {
            key,
            tab: TitleTab::Library,
        }
        .try_into()
        .unwrap_or(Self::Home)
    }

    pub fn resume(key: TitleKey, series: Option<String>) -> Self {
        Self::Player(PlayRequest::Title {
            key,
            series,
            episode: None,
        })
    }

    pub fn library(library: &str) -> Self {
        Route::Library {
            server: ServerId::new(SYNTHETIC_SERVER),
            library: LibraryId::new(library),
            tab: LibraryTab::Library,
        }
        .try_into()
        .unwrap_or(Self::Libraries)
    }

    pub fn kind(&self) -> PageKind {
        match self {
            Self::Home => PageKind::Home,
            Self::Libraries => PageKind::Libraries,
            Self::Library { .. } | Self::FirstLibrary(_) => PageKind::Library,
            Self::Discover => PageKind::Discover,
            Self::Title(_) | Self::ServerTitle(_) => PageKind::Title,
            Self::MatchInbox(_) => PageKind::MatchInbox,
            Self::Player(_) => PageKind::Player,
            Self::SignIn => PageKind::SignIn,
            Self::Accounts => PageKind::Accounts,
            Self::MyLists(_) => PageKind::MyLists,
            Self::Stats => PageKind::Stats,
            Self::Downloads(_) => PageKind::Downloads,
            Self::AutoDownloader(_) | Self::AutoDownloadRule(..) => PageKind::AutoDownloader,
            Self::Profiles => PageKind::Profiles,
            Self::Onboarding => PageKind::Onboarding,
            Self::Schedule => PageKind::Schedule,
            Self::Extensions(_) => PageKind::Extensions,
            Self::LiveTv(_) => PageKind::LiveTv,
            Self::Music | Self::MusicDetail { .. } => PageKind::Music,
            Self::Settings(SettingsTab::MediaServers) => PageKind::SettingsServerSignIn,
            Self::Settings(_) => PageKind::Settings,
            Self::Search { .. } => PageKind::Search,
            Self::InstalledExtension(_) => PageKind::Extensions,
            Self::Manga => PageKind::Manga,
            Self::Novels | Self::Novel(_) => PageKind::Novels,
            Self::MangaTitle(_) => PageKind::MangaTitle,
            Self::MangaReader(_) => PageKind::MangaReader,
            Self::Books => PageKind::Books,
            Self::BookReader(_) => PageKind::BookReader,
        }
    }

    pub fn is_another_item_like(&self, left: &Self) -> bool {
        self.kind() == left.kind() && self.is_one_item() && self != left
    }

    fn is_one_item(&self) -> bool {
        matches!(
            self,
            Self::Title(_)
                | Self::ServerTitle(_)
                | Self::Library { .. }
                | Self::FirstLibrary(_)
                | Self::MusicDetail { .. }
                | Self::MangaTitle(_)
                | Self::Novel(_)
        )
    }

    pub fn rail_key(&self) -> i32 {
        match self {
            Self::Home => RAIL_HOME,
            Self::Libraries | Self::Library { .. } | Self::FirstLibrary(_) => RAIL_LIBRARIES,
            Self::Discover => RAIL_DISCOVER,
            Self::SignIn | Self::Accounts | Self::Settings(_) => RAIL_SETTINGS,
            Self::MyLists(_) => RAIL_LISTS,
            Self::Stats => RAIL_STATS,
            Self::Downloads(_) => RAIL_DOWNLOADS,
            Self::AutoDownloader(_) | Self::AutoDownloadRule(..) => RAIL_AUTO_DOWNLOADER,
            Self::MatchInbox(_) => RAIL_MATCH_INBOX,
            Self::Schedule => RAIL_SCHEDULE,
            Self::Extensions(_) => RAIL_EXTENSIONS,
            Self::LiveTv(_) => RAIL_LIVE_TV,
            Self::Music | Self::MusicDetail { .. } => RAIL_MUSIC,
            Self::Search { .. } => RAIL_SEARCH,
            Self::InstalledExtension(_) => RAIL_EXTENSIONS,
            Self::Manga | Self::MangaTitle(_) | Self::Books => RAIL_MANGA,
            Self::Novels | Self::Novel(_) => RAIL_NOVELS,
            Self::MangaReader(_) | Self::BookReader(_) => -1,
            Self::Title(_)
            | Self::ServerTitle(_)
            | Self::Player(_)
            | Self::Profiles
            | Self::Onboarding => -1,
        }
    }
}

impl TryFrom<Route> for Page {
    type Error = Unroutable;

    fn try_from(route: Route) -> Result<Self, Unroutable> {
        Self::from_route(route)
    }
}

impl Destination {
    fn of(route: &Route) -> Self {
        match route {
            Route::LiveTv { .. } => Self::LiveTv,
            Route::Album { .. } | Route::Artist { .. } => Self::Music,
            Route::Schedule => Self::Schedule,
            Route::Manga | Route::MangaTitle { .. } => Self::Manga,
            Route::Novels => Self::Novels,
            Route::MyLists { .. } => Self::MyLists,
            Route::Search { .. } => Self::Search,
            Route::Person { .. } => Self::Person,
            Route::Torrents => Self::Torrents,
            Route::Debrid => Self::Debrid,
            Route::AutoDownloader { .. } => Self::AutoDownloader,
            Route::Downloads { .. } => Self::Downloads,
            Route::Extensions { .. } => Self::Extensions,
            Route::PluginPage { .. } => Self::PluginPage,
            Route::ExternalPlayerReturn { .. } => Self::ExternalPlayer,
            _ => Self::Settings,
        }
    }
}
