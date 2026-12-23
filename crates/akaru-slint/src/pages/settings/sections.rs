use akaru_app::SettingsTab;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{AppWindow, SettingCard, SettingControl, SettingRow, SettingsData, SettingsPanel};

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
        SettingsTab::OnlineStreaming => SettingsPanel::Streaming,
        SettingsTab::TorrentStreaming => SettingsPanel::Torrents,
        SettingsTab::TorrentClient => SettingsPanel::TorrentClient,
        SettingsTab::TorrentProvider => SettingsPanel::TorrentProvider,
        SettingsTab::Discord => SettingsPanel::Sharing,
        SettingsTab::RemoteControl => SettingsPanel::Remote,
        SettingsTab::KeyboardShortcuts => SettingsPanel::Shortcuts,
        SettingsTab::ExportAndImport => SettingsPanel::Transfer,
        SettingsTab::About => SettingsPanel::About,
        SettingsTab::Requests => SettingsPanel::Requests,
        SettingsTab::AutoDownloader => SettingsPanel::AutoDownloader,
        SettingsTab::AkaruLink => SettingsPanel::Link,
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
        SettingsPanel::Sharing => SettingsTab::Discord,
        SettingsPanel::Remote => SettingsTab::RemoteControl,
        SettingsPanel::Torrents => SettingsTab::TorrentStreaming,
        SettingsPanel::TorrentClient => SettingsTab::TorrentClient,
        SettingsPanel::TorrentProvider => SettingsTab::TorrentProvider,
    }
}

pub fn parse_tab(text: &str) -> Option<SettingsTab> {
    Some(match text {
        "app" | "interface" => SettingsTab::App,
        "appearance" | "look-and-feel" => SettingsTab::Appearance,
        "home" | "home-page" => SettingsTab::Home,
        "accounts" => SettingsTab::ProfilesAndAccounts,
        "servers" => SettingsTab::MediaServers,
        "library" | "library-and-servers" => SettingsTab::LocalLibrary,
        "player" | "playback" => SettingsTab::Player,
        "downloads" => SettingsTab::DownloadsAndOffline,
        "manga" | "reading" => SettingsTab::Manga,
        "streaming" | "streaming-and-downloads" => SettingsTab::OnlineStreaming,
        "live-tv" => SettingsTab::LiveTv,
        "auto-downloader" => SettingsTab::AutoDownloader,
        "shortcuts" | "shortcuts-and-backup" => SettingsTab::KeyboardShortcuts,
        "transfer" => SettingsTab::ExportAndImport,
        "about" => SettingsTab::About,
        "requests" => SettingsTab::Requests,
        "sharing" | "accounts-and-sharing" | "discord" => SettingsTab::Discord,
        "torrent-client" => SettingsTab::TorrentClient,
        "torrent-provider" => SettingsTab::TorrentProvider,
        "torrent-streaming" => SettingsTab::TorrentStreaming,
        "remote" => SettingsTab::RemoteControl,
        "link" => SettingsTab::AkaruLink,
        _ => return None,
    })
}

pub(super) const SECTION_ORDER: [SettingsPanel; 9] = [
    SettingsPanel::Appearance,
    SettingsPanel::Home,
    SettingsPanel::Library,
    SettingsPanel::Player,
    SettingsPanel::Reading,
    SettingsPanel::Streaming,
    SettingsPanel::Sharing,
    SettingsPanel::Shortcuts,
    SettingsPanel::About,
];

pub(super) fn section(panel: SettingsPanel) -> SettingsPanel {
    use SettingsPanel::*;
    match panel {
        App => Appearance,
        Servers | Requests | LiveTv => Library,
        Downloads | AutoDownloader | TorrentClient | TorrentProvider | Torrents => Streaming,
        Accounts | Remote | Link => Sharing,
        Transfer => Shortcuts,
        other => other,
    }
}

pub(super) fn anchor(panel: SettingsPanel) -> &'static str {
    match panel {
        SettingsPanel::LiveTv => "live-tv.enabled",
        SettingsPanel::Downloads => "downloads.folder",
        SettingsPanel::AutoDownloader => "autodl.enabled",
        SettingsPanel::TorrentClient => "streaming.client",
        SettingsPanel::TorrentProvider => "streaming.torrent-provider",
        SettingsPanel::Torrents => "streaming.show-torrents",
        SettingsPanel::Remote => "link.remote",
        SettingsPanel::Link => "link.enabled",
        SettingsPanel::Transfer => "transfer.export",
        _ => "",
    }
}

pub(crate) fn heading(panel: SettingsPanel) -> (&'static str, &'static str) {
    match panel {
        SettingsPanel::Accounts => (
            "Profiles and accounts",
            "Connect your accounts and choose what to track.",
        ),
        SettingsPanel::Servers => ("Media servers", "Connect a server to browse its libraries."),
        SettingsPanel::Requests => (
            "Requests",
            "Ask your server for films and shows through Overseerr or Jellyseerr.",
        ),
        _ => (
            match section(panel) {
                SettingsPanel::Appearance => "Look and feel",
                SettingsPanel::Home => "Home",
                SettingsPanel::Library => "Library and servers",
                SettingsPanel::Player => "Playback",
                SettingsPanel::Reading => "Reading",
                SettingsPanel::Streaming => "Streaming and downloads",
                SettingsPanel::Sharing => "Accounts and sharing",
                SettingsPanel::Shortcuts => "Shortcuts and backup",
                SettingsPanel::About => "About",
                _ => unreachable!(),
            },
            "",
        ),
    }
}

fn introduction(title: &str) -> &'static str {
    match title {
        "Theme" => "See how each theme looks with your colours.",
        "Navigation" => "Choose where the bar goes and how it looks.",
        "Style" => "Pick the look you like. Your shelves and settings stay the same.",
        "Cards and motion" => "Set card sizes and choose how the app moves.",
        "Layout" => "Choose what appears above your shelves.",
        "Home sections" => "Drag a handle or use the arrows to change the order.",
        "Pin libraries" => "Add a row of posters from a library.",
        "Reset" => "Start again with the original Home layout.",
        "Folders" => "Akaru watches these folders for new files.",
        "Media servers" => "Connect a server or request something to watch.",
        "Live TV" => "Watch channels and record shows with a compatible server.",
        "Episode playback" => "Choose which parts to skip when markers are available.",
        "Video output" => "Change how the player draws video.",
        "Read aloud" => "Choose a voice for books and novels.",
        "Manga" => "Set the default page layout and reading direction.",
        "Books" => "Choose how text and pages look in the reader.",
        "Online streaming" => "Choose a provider and your preferred audio.",
        "Torrent streaming" => "Choose a provider, picture quality and download app.",
        "Debrid" => "Connect a service that can fetch files for you.",
        "Providers" => "Add more sources for online streams and torrents.",
        "Downloads" => "These settings apply to every profile on this device.",
        "Auto Downloader" => "Find new releases that match your rules.",
        "Profiles and trackers" => "Choose where to keep your watch and reading history.",
        "Discord" => "Choose what friends see on your Discord profile.",
        "akaru Link" => "Pair devices to share a library or watch together.",
        "Backup" => "Move this profile’s settings, theme and shortcuts to another device.",
        "Shortcuts" => "Choose a shortcut and press the new keys, or Escape to cancel.",
        "Everywhere" => "Use these shortcuts throughout the app.",
        "Player" => "Use these shortcuts while watching a video.",
        "Akaru" => "Play, read and organise media from your servers and this device.",
        "Third-party licenses" => "Read the licenses for software and artwork used in Akaru.",
        _ => "",
    }
}

pub(super) fn shown(rows: &[SettingRow], row: &SettingRow) -> bool {
    row.disclosure.is_empty()
        || rows
            .iter()
            .any(|parent| parent.id == row.disclosure && parent.checked)
}

pub(crate) fn present(ui: &AppWindow, panel: SettingsPanel, rows: Vec<SettingRow>) {
    let data = ui.global::<SettingsData>();
    let place = |panel| {
        SECTION_ORDER
            .iter()
            .position(|&place| place == section(panel))
            .unwrap() as i32
    };
    let mut cards: Vec<SettingCard> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        if cards.is_empty() || !row.section.is_empty() {
            let title = if row.section.is_empty() {
                heading(panel).0
            } else {
                row.section.as_str()
            };

            cards.push(SettingCard {
                title: title.into(),
                detail: if row.kind == SettingControl::Result {
                    "".into()
                } else {
                    introduction(title).into()
                },
                start: index as i32,
                place: place(if row.kind == SettingControl::Result {
                    row.panel
                } else {
                    panel
                }),
                open: true,
                ..Default::default()
            });
        }

        let card = cards.last_mut().unwrap();

        if row.kind == SettingControl::Result || row.disclosure.is_empty() {
            card.count += 1;
        } else {
            card.extra += 1;
            card.open = shown(&rows, row);
        }
    }

    data.set_section_index(place(panel));
    data.set_rows(ModelRc::new(VecModel::from(rows)));
    data.set_cards(ModelRc::new(VecModel::from(cards)));
}

pub(super) fn keywords(id: &str) -> &'static str {
    match id {
        "appearance.theme" | "appearance.themes" => {
            "appearance dark light oled default palette preset midnight ember paper"
        }
        "appearance.accent" => "accent color colour artwork swatch highlight",
        "appearance.background" => "background custom hex color colour",
        "navigation.position" => "position sidebar side rail dock top left right bottom",
        "navigation.labels" => "labels expand keep expanded sidebar names icons on hover room",
        "appearance.navigation-transparency" => "background glass solid transparent opacity blur",
        "appearance.style" => {
            "home navigation look layout design floating poster cinema mosaic stage magazine compact today"
        }
        "appearance.hide-spoilers" => "spoiler protection reveal thumbnail title description",
        "motion.reduce" => "animation accessibility reduce motion transitions fades",
        "home.backdrop" => "banner hero featured background artwork",
        "home.libraries" => "pin library shelf poster",
        "open.accounts" => {
            "anilist myanimelist mal trakt simkl mdblist tracking tracker rewatch sign in log in login token sync"
        }
        "open.servers" => "plex jellyfin emby sign in log in login server",
        "open.requests" => "overseerr jellyseerr seerr requests server sign in",
        "live-tv.enabled" => "tv guide channels tuner dvr recordings",
        "read-aloud" => "tts text to speech narration voices",
        "binge.next" => "autoplay binge",
        "player.style" => "player look layout buttons islands floating big type",
        "player.pause-screen" => "pause story next episode information",
        "player.opengl" => "graphics renderer hardware acceleration",
        "player.details" => "renderer diagnostics advanced output",
        "streaming.dub" => "language dubbing dubbed audio",
        "streaming.client" => "qbittorrent transmission",
        "downloads.free" => "disk reserve storage minimum space",
        "downloads.concurrency" | "downloads.per-server" => "speed concurrent limits",
        "discord" => "rich presence status privacy activity",
        "link.remote" => "companion remote control",
        "transfer.export" | "transfer.import" => "restore backup json",
        id if id.starts_with("home.section:") => {
            "layout order reorder visibility show hide shelves"
        }
        id if id.starts_with("shortcut:") => "keyboard key binding shortcut hotkey",
        _ => "",
    }
}

pub(super) fn results(
    catalog: &[(SettingsPanel, Vec<SettingRow>)],
    query: &str,
) -> Vec<SettingRow> {
    let mut results = Vec::new();

    for (panel, rows) in catalog {
        let name = heading(*panel).0;
        let mut group = "";
        let mut first = true;

        for row in rows {
            if !row.section.is_empty() {
                group = &row.section;
            }

            let mut searchable = format!(
                "{name} {group} {} {} {} {} {} {} {}",
                introduction(group),
                row.label,
                row.detail,
                row.value,
                row.action,
                row.id,
                keywords(&row.id)
            );

            for option in row.options.iter() {
                searchable.push(' ');
                searchable.push_str(&option);
            }

            let searchable = searchable.to_lowercase();

            if !query
                .split_whitespace()
                .all(|word| searchable.contains(word))
            {
                continue;
            }

            let mut result = row.clone();

            result.kind = SettingControl::Result;
            result.panel = *panel;
            result.section = if first { name.into() } else { "".into() };
            result.detail = if group == name || group.is_empty() {
                name.into()
            } else {
                format!("{name}  ·  {group}").into()
            };
            if row.kind == SettingControl::Disclosure {
                result.label = format!("{group} options").into();
            }
            first = false;
            results.push(result);
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn displayed_sections_have_unique_routes_and_labels() {
        let mut routes = HashSet::new();
        let mut headings = HashSet::new();

        assert_eq!(SECTION_ORDER.len(), 9);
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
        for (alias, section_name, target) in [
            ("app", "Look and feel", ""),
            ("appearance", "Look and feel", ""),
            ("home", "Home", ""),
            ("accounts", "Accounts and sharing", ""),
            ("servers", "Library and servers", ""),
            ("library", "Library and servers", ""),
            ("player", "Playback", ""),
            ("downloads", "Streaming and downloads", "downloads.folder"),
            ("reading", "Reading", ""),
            ("streaming", "Streaming and downloads", ""),
            ("live-tv", "Library and servers", "live-tv.enabled"),
            (
                "auto-downloader",
                "Streaming and downloads",
                "autodl.enabled",
            ),
            ("shortcuts", "Shortcuts and backup", ""),
            ("transfer", "Shortcuts and backup", "transfer.export"),
            ("about", "About", ""),
            ("requests", "Library and servers", ""),
            ("link", "Accounts and sharing", "link.enabled"),
            (
                "torrent-client",
                "Streaming and downloads",
                "streaming.client",
            ),
            ("remote", "Accounts and sharing", "link.remote"),
        ] {
            let panel = panel(parse_tab(alias).unwrap()).unwrap();

            assert_eq!(heading(section(panel)).0, section_name);
            assert_eq!(anchor(panel), target);
        }
    }
}
