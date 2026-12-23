use akaru_app::{
    AniListId, AutoDownloaderTab, DownloadsTab, ExtensionsTab, LibraryId, MatchInboxTab,
    MyListsTab, SearchScope, SettingsTab,
};

use super::{page::Page, play::PlayRequest};
use crate::{
    LaunchError, Options,
    pages::{search::query_page, settings::parse_tab},
    synthetic_key,
};

const DEFAULT_TITLE: &str = "1";
const EVERY_LIBRARY: &str = "all";

type ParseRoute = fn(Option<&str>) -> Option<RouteName>;

const ROUTES: &[(&str, ParseRoute)] = &[
    ("home", |argument| plain(argument, Page::Home)),
    ("libraries", |argument| plain(argument, Page::Libraries)),
    ("library", |id| {
        Some(RouteName::Library(id.unwrap_or(EVERY_LIBRARY).to_owned()))
    }),
    ("discover", |argument| plain(argument, Page::Discover)),
    ("search", |query| {
        page(query_page(query.unwrap_or_default(), SearchScope::All))
    }),
    ("title", |item| {
        Some(RouteName::Title(item.unwrap_or(DEFAULT_TITLE).to_owned()))
    }),
    ("match-inbox", |tab| {
        page(Page::MatchInbox(match tab {
            None => MatchInboxTab::ToReview,
            Some("scans") => MatchInboxTab::ScanSummaries,
            Some("ignored") => MatchInboxTab::Ignored,
            Some("hidden") => MatchInboxTab::Hidden,
            Some(_) => return None,
        }))
    }),
    ("player", |argument| {
        argument.is_none().then_some(RouteName::Player)
    }),
    ("sign-in", |argument| plain(argument, Page::SignIn)),
    ("accounts", |argument| plain(argument, Page::Accounts)),
    ("settings", |tab| {
        page(Page::Settings(match tab {
            None => SettingsTab::App,
            Some(tab) => parse_tab(tab)?,
        }))
    }),
    ("schedule", |argument| plain(argument, Page::Schedule)),
    ("manga", |argument| plain(argument, Page::Manga)),
    ("manga-title", |id| {
        let id = id?.parse().ok().filter(|id| *id > 0)?;

        page(Page::MangaTitle(AniListId::new(id)))
    }),
    ("books", |argument| plain(argument, Page::Books)),
    ("stats", |argument| plain(argument, Page::Stats)),
    ("my-lists", |tab| {
        page(match tab {
            None => Page::MyLists(MyListsTab::default()),
            Some("manga") => Page::MyLists(MyListsTab::Manga),
            Some("stats") => Page::Stats,
            Some(_) => return None,
        })
    }),
    ("downloads", |tab| {
        page(Page::Downloads(match tab {
            None => DownloadsTab::default(),
            Some("queue") => DownloadsTab::Queue,
            Some("saved") => DownloadsTab::Saved,
            Some("rules") => DownloadsTab::Rules,
            Some(_) => return None,
        }))
    }),
    ("auto-downloader", |tab| {
        page(Page::AutoDownloader(match tab {
            None => AutoDownloaderTab::default(),
            Some(tab) => AutoDownloaderTab::parse(tab)?,
        }))
    }),
    ("extensions", |tab| {
        page(Page::Extensions(match tab {
            None | Some("installed") => ExtensionsTab::default(),
            Some("marketplace") => ExtensionsTab::Marketplace,
            Some(_) => return None,
        }))
    }),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteName {
    Page(Page),
    Library(String),
    Title(String),
    Player,
}

impl RouteName {
    pub fn parse(text: &str) -> Result<Self, LaunchError> {
        let (name, argument) = match text.split_once(':') {
            Some((name, argument)) => (name, Some(argument)),
            None => (text, None),
        };

        ROUTES
            .iter()
            .find(|(route, _)| *route == name)
            .and_then(|(_, parse)| parse(argument))
            .ok_or_else(|| LaunchError::UnknownRoute(text.to_owned()))
    }

    pub fn page(&self, options: &Options) -> Result<Page, LaunchError> {
        Ok(match self {
            Self::Page(page) => page.clone(),
            Self::Library(id) if options.offline() => Page::library(id),
            Self::Library(id) => Page::FirstLibrary(LibraryId::new(id)),
            Self::Title(item) if options.offline() => Page::title(synthetic_key(item)),
            Self::Title(item) => Page::ServerTitle(item.clone()),
            Self::Player => Page::Player(PlayRequest::Local(
                options.clip.clone().ok_or(LaunchError::MissingClip)?,
            )),
        })
    }
}

fn page(page: Page) -> Option<RouteName> {
    Some(RouteName::Page(page))
}

fn plain(argument: Option<&str>, page: Page) -> Option<RouteName> {
    argument.is_none().then_some(RouteName::Page(page))
}
