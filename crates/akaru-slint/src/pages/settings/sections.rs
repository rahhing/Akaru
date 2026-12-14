//! Settings route mapping, labels, display order, and search metadata.

use akaru_app::SettingsTab;

use crate::SettingsPanel;

pub fn panel(tab: SettingsTab) -> Option<SettingsPanel> {
    Some(match tab {
        SettingsTab::App | SettingsTab::Interface => SettingsPanel::App,
        SettingsTab::Appearance => SettingsPanel::Appearance,
        SettingsTab::Home => SettingsPanel::Home,
        SettingsTab::ProfilesAndAccounts => SettingsPanel::Accounts,
        SettingsTab::MediaServers => SettingsPanel::Servers,
        SettingsTab::LocalLibrary => SettingsPanel::Library,
        SettingsTab::Playback | SettingsTab::Player => SettingsPanel::Player,
        SettingsTab::DownloadsAndOffline => SettingsPanel::Downloads,
        SettingsTab::Manga => SettingsPanel::Reading,
        SettingsTab::LiveTv => SettingsPanel::LiveTv,
        SettingsTab::OnlineStreaming
        | SettingsTab::TorrentStreaming
        | SettingsTab::TorrentClient
        | SettingsTab::TorrentProvider => SettingsPanel::Streaming,
        SettingsTab::KeyboardShortcuts => SettingsPanel::Shortcuts,
        SettingsTab::ExportAndImport => SettingsPanel::Transfer,
        SettingsTab::About => SettingsPanel::About,
        SettingsTab::Requests => SettingsPanel::Requests,
        SettingsTab::AutoDownloader => SettingsPanel::AutoDownloader,
        SettingsTab::AkaruLink | SettingsTab::RemoteControl => SettingsPanel::Link,
        _ => return None,
    })
}

pub fn tab(panel: SettingsPanel) -> SettingsTab {
    match panel {
        SettingsPanel::App => SettingsTab::App,
        SettingsPanel::Appearance => SettingsTab::Appearance,
        SettingsPanel::Home => SettingsTab::Home,
        SettingsPanel::Accounts => SettingsTab::ProfilesAndAccounts,
        SettingsPanel::Servers => SettingsTab::MediaServers,
        SettingsPanel::Library => SettingsTab::LocalLibrary,
        SettingsPanel::Player => SettingsTab::Player,
        SettingsPanel::Downloads => SettingsTab::DownloadsAndOffline,
        SettingsPanel::Reading => SettingsTab::Manga,
        SettingsPanel::LiveTv => SettingsTab::LiveTv,
        SettingsPanel::Streaming => SettingsTab::OnlineStreaming,
        SettingsPanel::Shortcuts => SettingsTab::KeyboardShortcuts,
        SettingsPanel::Transfer => SettingsTab::ExportAndImport,
        SettingsPanel::About => SettingsTab::About,
        SettingsPanel::Requests => SettingsTab::Requests,
        SettingsPanel::AutoDownloader => SettingsTab::AutoDownloader,
        SettingsPanel::Link => SettingsTab::AkaruLink,
    }
}

pub fn parse_tab(text: &str) -> Option<SettingsTab> {
    Some(match text {
        "app" => SettingsTab::App,
        "appearance" => SettingsTab::Appearance,
        "home" | "home-page" => SettingsTab::Home,
        "accounts" => SettingsTab::ProfilesAndAccounts,
        "servers" => SettingsTab::MediaServers,
        "library" => SettingsTab::LocalLibrary,
        "player" => SettingsTab::Player,
        "downloads" => SettingsTab::DownloadsAndOffline,
        "manga" | "reading" => SettingsTab::Manga,
        "streaming" => SettingsTab::OnlineStreaming,
        "live-tv" => SettingsTab::LiveTv,
        "auto-downloader" => SettingsTab::AutoDownloader,
        "shortcuts" => SettingsTab::KeyboardShortcuts,
        "transfer" => SettingsTab::ExportAndImport,
        "about" => SettingsTab::About,
        "requests" => SettingsTab::Requests,
        "link" => SettingsTab::AkaruLink,
        _ => return None,
    })
}

pub(super) const SECTION_ORDER: [SettingsPanel; 17] = [
    SettingsPanel::App,
    SettingsPanel::Appearance,
    SettingsPanel::Home,
    SettingsPanel::Accounts,
    SettingsPanel::Servers,
    SettingsPanel::Library,
    SettingsPanel::Reading,
    SettingsPanel::Player,
    SettingsPanel::Downloads,
    SettingsPanel::AutoDownloader,
    SettingsPanel::Streaming,
    SettingsPanel::LiveTv,
    SettingsPanel::Requests,
    SettingsPanel::Shortcuts,
    SettingsPanel::Transfer,
    SettingsPanel::About,
    SettingsPanel::Link,
];

pub(super) fn section_keywords(panel: SettingsPanel) -> &'static [&'static str] {
    match panel {
        SettingsPanel::Appearance => &[
            "theme",
            "oled",
            "dark",
            "light",
            "color",
            "colour",
            "accent",
            "banner",
            "background",
            "navigation",
            "rail",
            "dock",
            "glass",
            "spoiler",
            "cards",
        ],
        SettingsPanel::Home => &["library", "layout", "shelf", "pinned", "home", "backdrop"],
        SettingsPanel::Accounts => &[
            "profile", "account", "anilist", "trakt", "simkl", "mdblist", "tracking", "sign in",
            "log in", "login",
        ],
        SettingsPanel::Servers => &["server", "plex", "jellyfin", "emby", "sign in"],
        SettingsPanel::Requests => &["seerr", "jellyseerr", "overseerr", "request"],
        SettingsPanel::LiveTv => &["tv", "guide", "channels", "tuner", "dvr", "recordings"],
        SettingsPanel::Streaming => &[
            "debrid",
            "torbox",
            "real-debrid",
            "alldebrid",
            "premiumize",
            "torrent",
        ],
        _ => &[],
    }
}

pub(super) fn matches(query: &str, texts: &[&str]) -> bool {
    texts.iter().any(|text| text.to_lowercase().contains(query))
}

pub(crate) fn heading(panel: SettingsPanel) -> (&'static str, &'static str) {
    match panel {
        SettingsPanel::App => ("App", "How Akaru moves, and what it shares with Discord."),
        SettingsPanel::Appearance => (
            "Appearance",
            "Personalize your navigation, colours, and card sizes. Changes apply live and are saved to this profile.",
        ),
        SettingsPanel::Home => (
            "Home page",
            "Choose what appears on Home, change the section order, and pin libraries from this device or your servers.",
        ),
        SettingsPanel::Accounts => ("Profiles & accounts", ""),
        SettingsPanel::Servers => ("Media servers", ""),
        SettingsPanel::Library => ("Library", "Folders Akaru scans for your own media."),
        SettingsPanel::Player => ("Player", "Skipping, autoplay and video output."),
        SettingsPanel::Reading => ("Reading", "Defaults for this profile’s readers."),
        SettingsPanel::Streaming => (
            "Streaming",
            "Show the settings for the streaming methods you use.",
        ),
        SettingsPanel::LiveTv => (
            "Live TV",
            "Watch channels and manage recordings from media servers that have a tuner configured.",
        ),
        SettingsPanel::Downloads => (
            "Downloads",
            "Where downloads are saved and how many run at once. These apply to every profile.",
        ),
        SettingsPanel::Shortcuts => (
            "Keyboard shortcuts",
            "Select a shortcut, then press the new key combination. Escape cancels.",
        ),
        SettingsPanel::Transfer => (
            "Export and import",
            "Move this profile's settings, theme and shortcuts between devices.",
        ),
        SettingsPanel::Link => (
            "Akaru Link",
            "Pair your devices, share a local library, and watch together.",
        ),
        SettingsPanel::Requests => (
            "Requests",
            "Ask your Overseerr or Jellyseerr server for films and shows your media servers do not have yet.",
        ),
        SettingsPanel::AutoDownloader => (
            "Auto Downloader",
            "Find releases for your rules and send matches to your download target.",
        ),
        SettingsPanel::About => (
            "About",
            "A media client for Plex, Jellyfin, Emby and your own files.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displayed_sections_have_unique_routes_and_labels() {
        let mut routes = std::collections::HashSet::new();
        let mut headings = std::collections::HashSet::new();
        for section in SECTION_ORDER {
            let route = tab(section);
            assert!(routes.insert(route));
            assert_eq!(panel(route), Some(section));
            assert!(headings.insert(heading(section).0));
        }
    }

    #[test]
    fn settings_route_aliases_remain_supported() {
        assert_eq!(parse_tab("home"), parse_tab("home-page"));
        assert_eq!(parse_tab("manga"), parse_tab("reading"));
        assert!(parse_tab("unknown").is_none());
    }
}
