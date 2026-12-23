use std::sync::Arc;

use akaru_app::{
    AniListId, AutoDownloaderTab, BookFormat, BookItem, BookSource, DownloadsTab, ExtensionsTab,
    LibraryId, LiveTvTab, MatchInboxTab, MusicKind, MyListsTab, Route, ServerId, SettingsTab,
    TitleKey,
};

use super::{Opens, Page, Place, PlayRequest};
use crate::{
    PageKind,
    pages::{book_reader::BookRequest, manga_reader::ReaderRequest},
    presence::ReadingContext,
};

const NO_LINK: i32 = -1;

fn every_page() -> Vec<(Page, PageKind, i32, bool)> {
    let key = TitleKey::AniList(AniListId::new(7));
    let book = BookRequest {
        item: BookItem {
            format: BookFormat::Epub,
            key: "book".into(),
            title: "Book".into(),
            detail: String::new(),
            source: BookSource::Saved("book".into()),
            target: None,
        },
        reading: ReadingContext::default(),
    };
    let chapter = ReaderRequest {
        title: "Manga".into(),
        cover: None,
        target: None,
        chapters: Arc::default(),
        index: 0,
        resume: false,
    };

    vec![
        (Page::Home, PageKind::Home, 0, false),
        (Page::Libraries, PageKind::Libraries, 1, false),
        (
            Page::FirstLibrary(LibraryId::new("all")),
            PageKind::Library,
            1,
            true,
        ),
        (
            Page::ServerTitle("item".into()),
            PageKind::Title,
            NO_LINK,
            true,
        ),
        (
            Page::Library {
                server: ServerId::new("server"),
                library: LibraryId::new("shows"),
            },
            PageKind::Library,
            1,
            true,
        ),
        (Page::Discover, PageKind::Discover, 6, false),
        (Page::Title(key.clone()), PageKind::Title, NO_LINK, true),
        (
            Page::MatchInbox(MatchInboxTab::Ignored),
            PageKind::MatchInbox,
            23,
            false,
        ),
        (
            Page::Player(PlayRequest::Local("clip".into())),
            PageKind::Player,
            NO_LINK,
            false,
        ),
        (Page::SignIn, PageKind::SignIn, 22, false),
        (Page::Accounts, PageKind::Accounts, 22, false),
        (
            Page::MyLists(MyListsTab::Manga),
            PageKind::MyLists,
            5,
            false,
        ),
        (Page::Stats, PageKind::Stats, 35, false),
        (
            Page::Downloads(DownloadsTab::Saved),
            PageKind::Downloads,
            21,
            false,
        ),
        (
            Page::AutoDownloader(AutoDownloaderTab::Queue),
            PageKind::AutoDownloader,
            31,
            false,
        ),
        (
            Page::AutoDownloadRule(key.clone(), "Show".into(), None),
            PageKind::AutoDownloader,
            31,
            false,
        ),
        (Page::Profiles, PageKind::Profiles, NO_LINK, false),
        (Page::Onboarding, PageKind::Onboarding, NO_LINK, false),
        (Page::Schedule, PageKind::Schedule, 4, false),
        (
            Page::Extensions(ExtensionsTab::Marketplace),
            PageKind::Extensions,
            20,
            false,
        ),
        (Page::Music, PageKind::Music, 3, false),
        (
            Page::MusicDetail {
                key: key.clone(),
                kind: MusicKind::Album,
            },
            PageKind::Music,
            3,
            true,
        ),
        (
            Page::Settings(SettingsTab::Appearance),
            PageKind::Settings,
            22,
            false,
        ),
        (
            Page::Settings(SettingsTab::MediaServers),
            PageKind::SettingsServerSignIn,
            22,
            false,
        ),
        (
            Page::Search {
                conditions: Default::default(),
                advanced: false,
            },
            PageKind::Search,
            7,
            false,
        ),
        (
            Page::InstalledExtension("extension".into()),
            PageKind::Extensions,
            20,
            false,
        ),
        (Page::LiveTv(LiveTvTab::Guide), PageKind::LiveTv, 2, false),
        (Page::Manga, PageKind::Manga, 9, false),
        (
            Page::MangaTitle(AniListId::new(8)),
            PageKind::MangaTitle,
            9,
            true,
        ),
        (Page::Novels, PageKind::Novels, 10, false),
        (Page::Novel(Box::default()), PageKind::Novels, 10, true),
        (
            Page::MangaReader(chapter),
            PageKind::MangaReader,
            NO_LINK,
            false,
        ),
        (Page::Books, PageKind::Books, 9, false),
        (
            Page::BookReader(Box::new(book)),
            PageKind::BookReader,
            NO_LINK,
            false,
        ),
    ]
}

#[test]
fn every_page_keeps_its_kind_link_and_item_flag() {
    for (page, kind, link, one_item) in every_page() {
        assert_eq!(page.kind(), kind, "{page:?}");
        assert_eq!(page.rail_key(), link, "{page:?}");
        assert_eq!(page.is_one_item(), one_item, "{page:?}");
    }
}

#[test]
fn every_link_opens_its_page_and_other_numbers_are_refused() {
    let opened = [
        (0, Page::Home),
        (1, Page::Libraries),
        (2, Page::LiveTv(Default::default())),
        (3, Page::Music),
        (4, Page::Schedule),
        (5, Page::MyLists(Default::default())),
        (6, Page::Discover),
        (9, Page::Manga),
        (10, Page::Novels),
        (20, Page::Extensions(Default::default())),
        (21, Page::Downloads(Default::default())),
        (22, Page::Settings(SettingsTab::App)),
        (23, Page::MatchInbox(MatchInboxTab::ToReview)),
        (31, Page::AutoDownloader(Default::default())),
        (35, Page::Stats),
    ];

    let actions = [
        (7, Opens::Spotlight),
        (8, Opens::Reload),
        (34, Opens::Link),
        (36, Opens::Notices),
    ];

    for key in -2..64 {
        let expected = opened
            .iter()
            .map(|(link, page)| (*link, Opens::Page(page.clone())))
            .chain(actions.clone())
            .find_map(|(link, opens)| (link == key).then_some(opens));

        assert_eq!(Place::from_key(key).map(Place::opens), expected, "{key}");
    }
}

#[test]
fn links_to_missing_pages_say_so() {
    let person = akaru_app::PersonKey::new("person");
    let refused = [
        (Route::Person { key: person }, "Person"),
        (Route::Torrents, "Torrents"),
        (Route::Debrid, "Debrid"),
        (
            Route::PluginPage {
                plugin: akaru_app::PluginId::new("plugin"),
                page: akaru_app::PluginPageId::new("page"),
            },
            "PluginPage",
        ),
        (
            Route::ExternalPlayerReturn { uri: "uri".into() },
            "ExternalPlayer",
        ),
    ];

    for (route, name) in refused {
        assert_eq!(
            Page::from_route(route).unwrap_err().to_string(),
            format!("{name} is not part of this build yet")
        );
    }
}
