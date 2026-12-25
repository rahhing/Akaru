use akaru_app::{
    AniListId, LibraryId, LibraryTab, MatchInboxTab, MusicKind, Route, SearchConditions, ServerId,
    SettingsTab, TitleKey, TitleTab,
};

use super::{place::Place, play::PlayRequest, shelf::ExtensionShelf};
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
    Marketplace(ExtensionShelf),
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
    Person,
    Torrents,
    Debrid,
    PluginPage,
    Settings,
    ExternalPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} isn’t part of this build yet")]
pub struct NotBuilt(pub Destination);

struct Facts {
    kind: PageKind,
    place: Option<Place>,
    one_item: bool,
}

impl Page {
    pub fn from_route(route: Route) -> Result<Self, NotBuilt> {
        match route {
            Route::Home | Route::Open { .. } => Ok(Self::Home),
            Route::Libraries => Ok(Self::Libraries),
            Route::Library {
                server, library, ..
            } => Ok(Self::Library { server, library }),
            Route::Discover {
                tab: akaru_app::DiscoverTab::Manga,
            } => Ok(Self::Manga),
            Route::Discover {
                tab: akaru_app::DiscoverTab::Schedule,
            } => Ok(Self::Schedule),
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
            Route::Invite { .. } => Ok(Self::Settings(akaru_app::SettingsTab::AkaruLink)),
            Route::Extensions { tab } => Ok(Self::Extensions(tab)),
            Route::Play { link } => Ok(Self::Player(PlayRequest::Link(link))),
            Route::Tune { link } => Ok(Self::Player(PlayRequest::Live(link))),
            Route::LiveTv { tab } => Ok(Self::LiveTv(tab)),
            Route::Search { filters } => Ok(Self::Search {
                conditions: Box::new(filters.into()),
                advanced: false,
            }),
            Route::Settings { .. } => Err(NotBuilt(Destination::Settings)),
            Route::Person { .. } => Err(NotBuilt(Destination::Person)),
            Route::Torrents => Err(NotBuilt(Destination::Torrents)),
            Route::Debrid => Err(NotBuilt(Destination::Debrid)),
            Route::PluginPage { .. } => Err(NotBuilt(Destination::PluginPage)),
            Route::ExternalPlayerReturn { .. } => Err(NotBuilt(Destination::ExternalPlayer)),
        }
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

    fn facts(&self) -> Facts {
        let (kind, place, one_item) = match self {
            Self::Home => (PageKind::Home, Some(Place::Home), false),
            Self::Libraries => (PageKind::Libraries, Some(Place::Libraries), false),
            Self::Library { .. } | Self::FirstLibrary(_) => {
                (PageKind::Library, Some(Place::Libraries), true)
            }
            Self::Discover => (PageKind::Discover, Some(Place::Discover), false),
            Self::Title(_) | Self::ServerTitle(_) => (PageKind::Title, None, true),
            Self::MatchInbox(_) => (PageKind::MatchInbox, Some(Place::MatchInbox), false),
            Self::Player(_) => (PageKind::Player, None, false),
            Self::SignIn => (PageKind::SignIn, Some(Place::Settings), false),
            Self::Accounts => (PageKind::Accounts, Some(Place::Settings), false),
            Self::MyLists(_) => (PageKind::MyLists, Some(Place::Lists), false),
            Self::Stats => (PageKind::Stats, Some(Place::Stats), false),
            Self::Downloads(_) => (PageKind::Downloads, Some(Place::Downloads), false),
            Self::AutoDownloader(_) | Self::AutoDownloadRule(..) => {
                (PageKind::AutoDownloader, Some(Place::AutoDownloader), false)
            }
            Self::Profiles => (PageKind::Profiles, None, false),
            Self::Onboarding => (PageKind::Onboarding, None, false),
            Self::Schedule => (PageKind::Schedule, Some(Place::Schedule), false),
            Self::Extensions(_) | Self::Marketplace(_) | Self::InstalledExtension(_) => {
                (PageKind::Extensions, Some(Place::Extensions), false)
            }
            Self::Music => (PageKind::Music, Some(Place::Music), false),
            Self::MusicDetail { .. } => (PageKind::Music, Some(Place::Music), true),
            Self::Settings(SettingsTab::MediaServers) => {
                (PageKind::SettingsServerSignIn, Some(Place::Settings), false)
            }
            Self::Settings(_) => (PageKind::Settings, Some(Place::Settings), false),
            Self::Search { .. } => (PageKind::Search, Some(Place::Search), false),
            Self::LiveTv(_) => (PageKind::LiveTv, Some(Place::LiveTv), false),
            Self::Manga => (PageKind::Manga, Some(Place::Manga), false),
            Self::MangaTitle(_) => (PageKind::MangaTitle, Some(Place::Manga), true),
            Self::MangaReader(_) => (PageKind::MangaReader, None, false),
            Self::Novels => (PageKind::Novels, Some(Place::Novels), false),
            Self::Novel(_) => (PageKind::Novels, Some(Place::Novels), true),
            Self::Books => (PageKind::Books, Some(Place::Manga), false),
            Self::BookReader(_) => (PageKind::BookReader, None, false),
        };

        Facts {
            kind,
            place,
            one_item,
        }
    }

    pub fn kind(&self) -> PageKind {
        self.facts().kind
    }

    pub fn place(&self) -> Option<Place> {
        self.facts().place
    }

    pub fn is_another_item_like(&self, left: &Self) -> bool {
        self.kind() == left.kind() && self.is_one_item() && self != left
    }

    pub(super) fn is_one_item(&self) -> bool {
        self.facts().one_item
    }

    #[cfg(test)]
    pub fn rail_key(&self) -> i32 {
        self.place().map_or(-1, Place::key)
    }
}

impl TryFrom<Route> for Page {
    type Error = NotBuilt;

    fn try_from(route: Route) -> Result<Self, NotBuilt> {
        Self::from_route(route)
    }
}
