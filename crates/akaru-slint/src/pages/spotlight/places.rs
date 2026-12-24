use akaru_app::{DownloadsTab, ExtensionsTab, LiveTvTab, MyListsTab, SearchScope, SettingsTab};

use super::choice::{Act, Choice};
use crate::{navigation::Page, pages::search::query_page};

pub fn pages(live_tv: bool) -> Vec<Choice> {
    [
        ("Home", "home", Page::Home),
        ("Libraries", "libraries", Page::Libraries),
        ("Discover", "discover", Page::Discover),
        ("Search", "search", query_page("", SearchScope::All)),
        ("Schedule", "schedule", Page::Schedule),
        ("Manga", "manga", Page::Manga),
        ("Novels", "novels", Page::Novels),
        ("Books", "books", Page::Books),
        (
            "Downloads",
            "downloads",
            Page::Downloads(DownloadsTab::Queue),
        ),
        ("My lists", "lists", Page::MyLists(MyListsTab::Anime)),
        ("Live TV", "live-tv", Page::LiveTv(LiveTvTab::Guide)),
        ("Music", "music", Page::Music),
        ("Stats", "stats", Page::Stats),
        (
            "Extensions",
            "extension",
            Page::Extensions(ExtensionsTab::Installed),
        ),
        (
            "Auto downloader",
            "rss",
            Page::AutoDownloader(Default::default()),
        ),
    ]
    .into_iter()
    .filter(|(_, _, page)| live_tv || !matches!(page, Page::LiveTv(_)))
    .map(|(label, kind, page)| Choice::new(label, kind, Act::Open(page)))
    .collect()
}

pub fn settings(with_keys: bool) -> Vec<Choice> {
    [
        ("Settings", SettingsTab::Appearance),
        ("Look and feel", SettingsTab::Appearance),
        ("Home settings", SettingsTab::Home),
        ("Library and servers", SettingsTab::LocalLibrary),
        ("Media sources", SettingsTab::MediaSources),
        ("Playback", SettingsTab::Player),
        ("Reading", SettingsTab::Manga),
        ("Streaming and downloads", SettingsTab::OnlineStreaming),
        ("Accounts and sharing", SettingsTab::Discord),
        ("Shortcuts and backup", SettingsTab::KeyboardShortcuts),
        ("About Akaru", SettingsTab::About),
        ("Profiles and accounts", SettingsTab::ProfilesAndAccounts),
        ("Media servers", SettingsTab::MediaServers),
        ("Live TV settings", SettingsTab::LiveTv),
        ("Requests", SettingsTab::Requests),
        ("Auto downloader settings", SettingsTab::AutoDownloader),
        ("Akaru Link", SettingsTab::AkaruLink),
    ]
    .into_iter()
    .filter(|(_, tab)| with_keys || *tab != SettingsTab::KeyboardShortcuts)
    .map(|(label, tab)| Choice::new(label, "settings", Act::Open(Page::Settings(tab))))
    .collect()
}

pub fn fitting(places: Vec<Choice>, query: &str) -> Vec<Choice> {
    let wanted = query.trim().to_lowercase();

    places
        .into_iter()
        .filter(|place| {
            let title = place.title.to_lowercase();

            title.starts_with(&wanted)
                || title
                    .split_whitespace()
                    .any(|word| word.starts_with(&wanted))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{fitting, pages, settings};

    #[test]
    fn a_place_is_found_by_the_start_of_any_word() {
        let titles = |query: &str| {
            let places = pages(false).into_iter().chain(settings(true)).collect();

            fitting(places, query)
                .into_iter()
                .map(|place| place.title)
                .collect::<Vec<_>>()
        };

        assert_eq!(titles("sche"), ["Schedule"]);
        assert_eq!(titles("My Li"), ["My lists"]);
        assert_eq!(titles("link"), ["Akaru Link"]);
        assert_eq!(titles("settings").first().unwrap(), "Settings");
        assert!(titles("tv").iter().all(|title| title != "Live TV"));
        assert!(titles("hedule").is_empty());
        assert_eq!(titles("").len(), pages(false).len() + settings(true).len());
    }

    #[test]
    fn a_device_without_keys_offers_no_shortcuts() {
        let offered = |with_keys| {
            settings(with_keys)
                .iter()
                .any(|place| place.title == "Shortcuts and backup")
        };

        assert!(offered(true));
        assert!(!offered(false));
    }
}
