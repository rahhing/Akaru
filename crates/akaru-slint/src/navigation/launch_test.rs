use akaru_app::{
    AniListId, AutoDownloaderTab, DownloadsTab, ExtensionsTab, LibraryId, MatchInboxTab,
    MyListsTab, SearchScope, SettingsTab,
};

use super::Page;
use crate::{LaunchError, Options, pages::search::query_page, synthetic_key};

fn launch(arguments: &[&str]) -> Result<Page, LaunchError> {
    let options = Options::parse(arguments.iter().map(|argument| (*argument).to_owned()))?;

    options.route.page(&options)
}

#[test]
fn every_launch_route_opens_its_page() {
    let accepted = [
        ("home", Page::Home),
        ("libraries", Page::Libraries),
        ("library", Page::FirstLibrary(LibraryId::new("all"))),
        ("library:shows", Page::FirstLibrary(LibraryId::new("shows"))),
        ("discover", Page::Discover),
        ("search", query_page("", SearchScope::All)),
        ("search:Orbit", query_page("Orbit", SearchScope::All)),
        ("search:a:b", query_page("a:b", SearchScope::All)),
        ("title", Page::ServerTitle("1".into())),
        ("title:4", Page::ServerTitle("4".into())),
        ("match-inbox", Page::MatchInbox(MatchInboxTab::ToReview)),
        (
            "match-inbox:scans",
            Page::MatchInbox(MatchInboxTab::ScanSummaries),
        ),
        (
            "match-inbox:ignored",
            Page::MatchInbox(MatchInboxTab::Ignored),
        ),
        (
            "match-inbox:hidden",
            Page::MatchInbox(MatchInboxTab::Hidden),
        ),
        ("sign-in", Page::SignIn),
        ("accounts", Page::Accounts),
        ("settings", Page::Settings(SettingsTab::App)),
        ("settings:player", Page::Settings(SettingsTab::Player)),
        ("settings:link", Page::Settings(SettingsTab::AkaruLink)),
        ("schedule", Page::Schedule),
        ("manga", Page::Manga),
        ("manga-title:9", Page::MangaTitle(AniListId::new(9))),
        ("books", Page::Books),
        ("stats", Page::Stats),
        ("my-lists", Page::MyLists(Default::default())),
        ("my-lists:manga", Page::MyLists(MyListsTab::Manga)),
        ("my-lists:stats", Page::Stats),
        ("downloads", Page::Downloads(DownloadsTab::Queue)),
        ("downloads:queue", Page::Downloads(DownloadsTab::Queue)),
        ("downloads:saved", Page::Downloads(DownloadsTab::Saved)),
        ("downloads:rules", Page::Downloads(DownloadsTab::Rules)),
        (
            "auto-downloader",
            Page::AutoDownloader(AutoDownloaderTab::default()),
        ),
        (
            "auto-downloader:rules",
            Page::AutoDownloader(AutoDownloaderTab::Rules),
        ),
        (
            "auto-downloader:settings",
            Page::AutoDownloader(AutoDownloaderTab::Settings),
        ),
        ("extensions", Page::Extensions(ExtensionsTab::Installed)),
        (
            "extensions:installed",
            Page::Extensions(ExtensionsTab::Installed),
        ),
        (
            "extensions:marketplace",
            Page::Extensions(ExtensionsTab::Marketplace),
        ),
    ];

    for (route, page) in accepted {
        assert_eq!(launch(&["--route", route]).ok(), Some(page), "{route}");
    }
}

#[test]
fn unknown_launch_routes_are_refused_with_their_full_text() {
    let refused = [
        "",
        "Home",
        "novels",
        "music",
        "home:",
        "home:1",
        "libraries:1",
        "discover:manga",
        "match-inbox:other",
        "player:1",
        "sign-in:1",
        "accounts:1",
        "settings:nowhere",
        "settings:",
        "schedule:1",
        "manga:1",
        "manga-title",
        "manga-title:0",
        "manga-title:x",
        "books:1",
        "stats:1",
        "my-lists:anime",
        "downloads:other",
        "auto-downloader:other",
        "extensions:other",
    ];

    for route in refused {
        assert!(
            matches!(
                launch(&["--route", route]),
                Err(LaunchError::UnknownRoute(text)) if text == route
            ),
            "{route}"
        );
    }
}

#[test]
fn an_offline_launch_uses_the_built_in_catalog() {
    let launch = |route| launch(&["--offline", "--route", route]).ok();

    assert_eq!(launch("title"), Some(Page::title(synthetic_key("1"))));
    assert_eq!(launch("title:3"), Some(Page::title(synthetic_key("3"))));
    assert_eq!(launch("library"), Some(Page::library("all")));
    assert_eq!(launch("library:movies"), Some(Page::library("movies")));
}
