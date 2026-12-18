use std::{path::PathBuf, sync::Arc};

use akaru_app::{
    AniListId, Availability, EpisodeCard, LibraryId, LibraryTab, MatchInboxTab, MusicKind,
    PlayLink, Route, SearchFilters, SearchScope, ServerId, SettingsTab, TitleKey, TitleTab,
    streaming::{StreamSelection, StreamingSource},
};

use crate::{
    PageKind,
    pages::{book_reader::BookRequest, manga_reader::ReaderRequest, novels::NovelRequest},
};

pub const SYNTHETIC_SERVER: &str = "synthetic";

#[derive(Clone)]
pub struct StreamingPlay {
    pub selection: Arc<StreamSelection>,
    pub episodes: Arc<akaru_app::Vector<EpisodeCard>>,
}

impl StreamingPlay {
    pub fn new(selection: StreamSelection, episodes: akaru_app::Vector<EpisodeCard>) -> Self {
        Self {
            selection: Arc::new(selection),
            episodes: Arc::new(episodes),
        }
    }
}

impl std::fmt::Debug for StreamingPlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingPlay")
            .field("selection", &self.selection)
            .field("episode_count", &self.episodes.len())
            .finish()
    }
}

impl PartialEq for StreamingPlay {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.selection, &other.selection)
    }
}

impl Eq for StreamingPlay {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamTarget {
    owner: akaru_app::ProfileId,
    pub title: AniListId,
    pub episode: akaru_app::EpisodeRef,
    pub source: StreamingSource,
}

impl StreamTarget {
    pub fn new(
        app: &akaru_app::App,
        episode: &EpisodeCard,
        source: StreamingSource,
    ) -> Option<Self> {
        let TitleKey::AniList(title) = episode.title_key else {
            return None;
        };

        if !matches!(
            episode.reference,
            akaru_app::EpisodeRef::Main { number: 1.. } | akaru_app::EpisodeRef::Movie
        ) {
            return None;
        }
        Some(Self {
            owner: app.active_profile()?.id,
            title,
            episode: episode.reference.clone(),
            source,
        })
    }

    pub fn forget_online(
        &self,
        app: &akaru_app::App,
        provider: &akaru_app::streaming::StreamingProvider,
        dub: bool,
    ) {
        if self.available(app) && self.source == StreamingSource::Online {
            let number = match self.episode {
                akaru_app::EpisodeRef::Main { number } => number,
                akaru_app::EpisodeRef::Movie => 1,
                _ => return,
            };

            app.forget_online_streams(self.title, number, provider, dub);
        }
    }

    pub fn available(&self, app: &akaru_app::App) -> bool {
        !app.is_offline_mode() && app.active_profile().is_some_and(|p| p.id == self.owner)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayRequest {
    AnotherEdition(akaru_app::CopyRetry),
    Trailer(Box<akaru_app::Trailer>),
    Local(PathBuf),
    Catalog {
        episode: Box<EpisodeCard>,
        chosen: Option<Availability>,
        series: String,
    },
    Title {
        key: TitleKey,
        series: Option<String>,
        episode: Option<String>,
    },
    Link(PlayLink),
    Live(akaru_app::LiveLink),
    Streaming {
        episode: Box<EpisodeCard>,
        series: String,
        selection: StreamingPlay,
    },
    PeerFile {
        peer: akaru_app::link::EndpointId,
        file: akaru_app::link::SharedFile,
        party: Option<[u8; 16]>,
    },
    PartyLocal {
        file: akaru_app::link::SharedFile,
        party: [u8; 16],
    },
}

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
        filters: SearchFilters,
        scope: SearchScope,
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

pub const RAIL_HOME: i32 = 0;
pub const RAIL_LIBRARIES: i32 = 1;
pub const RAIL_LIVE_TV: i32 = 2;
pub const RAIL_MUSIC: i32 = 3;
pub const RAIL_SCHEDULE: i32 = 4;
pub const RAIL_LISTS: i32 = 5;
pub const RAIL_DISCOVER: i32 = 6;
pub const RAIL_SEARCH: i32 = 7;
pub const RAIL_REFRESH: i32 = 8;
pub const RAIL_MANGA: i32 = 9;
pub const RAIL_NOVELS: i32 = 10;
pub const RAIL_EXTENSIONS: i32 = 20;
pub const RAIL_DOWNLOADS: i32 = 21;
pub const RAIL_SETTINGS: i32 = 22;
pub const RAIL_MATCH_INBOX: i32 = 23;
pub const RAIL_AUTO_DOWNLOADER: i32 = 31;
pub const RAIL_LINK: i32 = 34;
pub const RAIL_STATS: i32 = 35;

const MENU_RAIL_KEYS: [i32; 10] = [
    RAIL_HOME,
    RAIL_LIBRARIES,
    RAIL_LIVE_TV,
    RAIL_MUSIC,
    RAIL_SCHEDULE,
    RAIL_MANGA,
    RAIL_NOVELS,
    RAIL_LISTS,
    RAIL_STATS,
    RAIL_DISCOVER,
];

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
                filters,
                scope: SearchScope::All,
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

    pub fn from_menu(index: i32) -> Result<Self, Unroutable> {
        let key = usize::try_from(index)
            .ok()
            .and_then(|index| MENU_RAIL_KEYS.get(index))
            .copied()
            .ok_or(Unroutable::InvalidNavigation)?;

        Self::from_rail(key)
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

    pub fn menu_index(&self) -> i32 {
        let rail = self.rail_key();

        MENU_RAIL_KEYS
            .iter()
            .position(|key| *key == rail)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1)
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

#[derive(Clone, Debug)]
pub struct Entry<S> {
    pub page: Page,
    pub state: S,
}

#[derive(Clone, Debug)]
pub struct History<S> {
    back: Vec<Entry<S>>,
    current: Entry<S>,
    forward: Vec<Entry<S>>,
}

impl<S: Default> History<S> {
    pub fn new(page: Page) -> Self {
        Self {
            back: Vec::new(),
            current: Entry {
                page,
                state: S::default(),
            },
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &Page {
        &self.current.page
    }

    pub fn push(&mut self, page: Page, leaving: S) {
        let previous = std::mem::replace(
            &mut self.current,
            Entry {
                page,
                state: S::default(),
            },
        );

        if !matches!(previous.page, Page::Player(PlayRequest::Streaming { .. })) {
            self.back.push(Entry {
                page: previous.page,
                state: leaving,
            });
        }
        self.forward.clear();
    }

    pub fn replace(&mut self, page: Page) {
        self.current = Entry {
            page,
            state: S::default(),
        };
    }

    pub fn return_to_title(&mut self, page: Page) -> Option<S> {
        self.forward.clear();

        let saved = if self.back.last().is_some_and(|entry| entry.page == page) {
            self.back.pop().map(|entry| entry.state)
        } else {
            None
        };

        self.replace(page);
        saved
    }

    pub fn back(&mut self, leaving: S) -> Option<S> {
        let restored = self.back.pop()?;

        Some(self.swap(restored, leaving, Side::Forward))
    }

    pub fn forward(&mut self, leaving: S) -> Option<S> {
        let restored = self.forward.pop()?;

        Some(self.swap(restored, leaving, Side::Back))
    }

    fn swap(&mut self, restored: Entry<S>, leaving: S, keep_on: Side) -> S {
        let previous = std::mem::replace(
            &mut self.current,
            Entry {
                page: restored.page,
                state: S::default(),
            },
        );

        if matches!(previous.page, Page::Player(PlayRequest::Streaming { .. })) {
            return restored.state;
        }

        let kept = Entry {
            page: previous.page,
            state: leaving,
        };

        match keep_on {
            Side::Back => self.back.push(kept),
            Side::Forward => self.forward.push(kept),
        }

        restored.state
    }
}

enum Side {
    Back,
    Forward,
}

#[cfg(test)]
mod tests {
    use akaru_app::{CustomItemId, ExtensionId};

    use super::*;

    fn title(item: &str) -> Page {
        Page::title(TitleKey::Custom {
            source: ExtensionId::new("akaru-synthetic"),
            item: CustomItemId::new(item),
        })
    }

    #[test]
    fn streaming_requests_are_never_replayed_by_back_or_forward() {
        let key = TitleKey::AniList(AniListId::new(72));
        let episode = EpisodeCard {
            title_key: key.clone(),
            reference: akaru_app::EpisodeRef::Main { number: 2 },
            title: "Fixture".into(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: Vec::new(),
        };
        let request = Page::Player(PlayRequest::Streaming {
            episode: Box::new(episode),
            series: "Series".into(),
            selection: StreamingPlay::new(
                StreamSelection::Automatic(StreamingSource::Torrent),
                Default::default(),
            ),
        });
        let mut history = History::new(Page::Title(key.clone()));

        history.push(request.clone(), 42);

        assert_eq!(history.back(1), Some(42));
        assert_eq!(history.forward(2), None);

        history.push(request, 9);
        history.push(Page::Home, 10);

        assert_eq!(history.back(11), Some(9));
        assert_eq!(history.current(), &Page::Title(key));
        assert_eq!(history.forward(12), Some(11));
    }

    #[test]
    fn stream_picker_restores_the_original_title_only_and_discards_forward() {
        let mut history = History::new(Page::Discover);

        history.push(title("show"), 1);
        history.push(Page::Player(PlayRequest::Local("clip".into())), 42);
        history.push(Page::Home, 3);

        assert_eq!(history.back(4), Some(3));
        assert_eq!(history.return_to_title(title("show")), Some(42));
        assert_eq!(history.forward(5), None);
        assert_eq!(history.back(6), Some(1));
        assert_eq!(history.current(), &Page::Discover);

        history.push(title("other"), 7);
        history.push(Page::Player(PlayRequest::Local("clip".into())), 8);

        assert_eq!(history.return_to_title(title("show")), None);
        assert_eq!(history.back(9), Some(8));
        assert_eq!(history.current(), &title("other"));
    }

    #[test]
    fn rail_items_resolve_through_routes() {
        assert_eq!(Page::from_rail(RAIL_HOME), Ok(Page::Home));
        assert_eq!(Page::from_rail(RAIL_LIBRARIES), Ok(Page::Libraries));
        assert_eq!(Page::from_rail(RAIL_DISCOVER), Ok(Page::Discover));
        assert_eq!(
            Page::from_rail(RAIL_SETTINGS),
            Ok(Page::Settings(SettingsTab::App))
        );
        assert_eq!(
            Page::from_rail(RAIL_LISTS),
            Ok(Page::MyLists(Default::default()))
        );
        assert_eq!(Page::from_rail(RAIL_SCHEDULE), Ok(Page::Schedule));
        assert_eq!(
            Page::from_rail(RAIL_EXTENSIONS),
            Ok(Page::Extensions(Default::default()))
        );
        assert_eq!(Page::from_rail(RAIL_MUSIC), Ok(Page::Music));
    }

    #[test]
    fn the_top_menu_follows_rail_order() {
        assert_eq!(Page::from_menu(0), Ok(Page::Home));
        assert_eq!(Page::from_menu(1), Ok(Page::Libraries));
        assert_eq!(Page::from_menu(5), Ok(Page::Manga));
        assert_eq!(Page::from_menu(6), Ok(Page::Novels));
        assert_eq!(Page::from_rail(RAIL_NOVELS), Ok(Page::Novels));
        assert_eq!(Page::from_route(Route::Novels), Ok(Page::Novels));
        assert_eq!(Page::Novels.kind(), PageKind::Novels);
        assert_eq!(Page::Novels.menu_index(), 6);
        assert_eq!(Page::from_menu(7), Ok(Page::MyLists(Default::default())));
        assert_eq!(Page::from_menu(8), Ok(Page::Stats));
        assert_eq!(Page::from_menu(9), Ok(Page::Discover));
        assert_eq!(Page::from_rail(RAIL_STATS), Ok(Page::Stats));
        assert_eq!(Page::Stats.menu_index(), 8);
        assert_eq!(Page::Discover.menu_index(), 9);
        assert_eq!(title("1").menu_index(), -1);
    }

    #[test]
    fn manga_search_results_open_the_reading_title_page() {
        let id = AniListId::new(71);
        let page = Page::from_route(Route::MangaTitle { id }).unwrap();

        assert_eq!(page, Page::MangaTitle(id));
        assert_eq!(page.kind(), PageKind::MangaTitle);
        assert_eq!(page.rail_key(), RAIL_MANGA);
    }

    #[test]
    fn live_links_are_unavailable() {
        let route = Route::Tune {
            link: akaru_app::LiveLink {
                channel: "1".to_owned(),
                server: None,
                start: akaru_app::LiveStartPosition::Live,
                profile: None,
            },
        };

        assert!(matches!(
            Page::from_route(route),
            Ok(Page::Player(PlayRequest::Live(_)))
        ));
    }

    #[test]
    fn library_routes_keep_their_identity() {
        let page = Page::library("movies");

        assert_eq!(
            page,
            Page::Library {
                server: ServerId::new(SYNTHETIC_SERVER),
                library: LibraryId::new("movies"),
            }
        );
        assert_eq!(page.rail_key(), RAIL_LIBRARIES);
    }

    #[test]
    fn back_restores_the_state_saved_when_leaving() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Libraries, 10);
        history.push(title("4"), 20);

        assert_eq!(history.back(30), Some(20));
        assert_eq!(history.current(), &Page::Libraries);
        assert_eq!(history.back(40), Some(10));
        assert_eq!(history.current(), &Page::Home);
        assert_eq!(history.back(50), None);
        assert_eq!(history.current(), &Page::Home);
    }

    #[test]
    fn forward_returns_to_pages_left_by_back() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Discover, 1);
        history.back(2);

        assert_eq!(history.forward(3), Some(2));
        assert_eq!(history.current(), &Page::Discover);
        assert_eq!(history.back(4), Some(3));
    }

    #[test]
    fn a_new_page_clears_the_forward_stack() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(Page::Discover, 1);
        history.back(2);
        history.push(Page::Libraries, 3);

        assert_eq!(history.forward(4), None);
        assert_eq!(history.current(), &Page::Libraries);
    }

    #[test]
    fn replacing_keeps_the_stack_below() {
        let mut history: History<u32> = History::new(Page::Home);

        history.push(title("1"), 5);
        history.replace(title("2"));

        assert_eq!(history.current(), &title("2"));
        assert_eq!(history.back(0), Some(5));
    }
}
