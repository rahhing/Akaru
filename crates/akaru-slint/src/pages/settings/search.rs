use slint::Model;

use super::sections::{heading, introduction};
use crate::{SettingControl, SettingRow, SettingsPanel};

const SHORTEST_PLURAL: usize = 4;

pub(super) fn keywords(id: &str) -> &'static str {
    match id {
        "home.backdrop" => "banner hero featured background artwork wallpaper",
        "home.libraries" => "pin library shelf poster",
        "home.reset" => "reset default original",
        "open.appearance" => "poster size theme",
        "open.accounts" => {
            "anilist myanimelist mal trakt simkl mdblist tracking tracker rewatch sign in log in login log out password token sync profile account"
        }
        "open.servers" => "plex jellyfin emby sign in log in login password server account",
        "open.requests" => "overseerr jellyseerr seerr requests server sign in",
        "library.add" => "local files media library scan movies",
        "open.inbox" => "match inbox wrong missing unknown",
        "live-tv.enabled" => "tv guide channels tuner dvr recordings iptv",
        "live-tv.guide" => "tv guide epg channels recordings",
        "streaming.online-provider" => "source",
        "streaming.dub" => "language dubbing dub dubbed audio english",
        "streaming.torrent-provider" => "source torrent",
        "streaming.resolution" => "video picture quality resolution 4k uhd hd full hd 720p 1080p",
        "streaming.auto" => "torrent automatic manual pick",
        "streaming.client" => "torrent client qbittorrent transmission",
        "streaming.edit-client" => "torrent client password login",
        "streaming.active-debrid" => "debrid",
        "streaming.extensions" => "plugins addons add-ons marketplace sources",
        id if id.starts_with("streaming.account:") => "debrid api key token login",
        "downloads.folder" => "location path directory save",
        "downloads.free" => "disk disc reserve storage minimum space full",
        "downloads.concurrency" | "downloads.per-server" => "speed concurrent limits parallel",
        "autodl.enabled" => "automatic rss auto download",
        "discord" => "rich presence status privacy activity",
        "discord.cover-art" => "rich presence poster picture",
        "discord.reading" => "rich presence manga book",
        "link.enabled" => "pair phone devices share watch together",
        "link.library" => "share files folder",
        "link.remote" => "companion remote control phone",
        "link.open" => "pair phone devices",
        "shortcuts.reset" => "default keyboard keys key bindings hotkeys",
        "transfer.export" => "backup save move json",
        "transfer.import" => "restore backup load move json",
        id if id.starts_with("home.section:") => {
            "home layout order reorder visibility show hide shelves rows"
        }
        id if id.starts_with("shortcut:") => "keyboard key binding shortcut hotkey",
        _ => "",
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn holds(text: &[String], wanted: &str) -> bool {
    let single = wanted
        .strip_suffix('s')
        .filter(|_| wanted.len() >= SHORTEST_PLURAL);

    text.iter()
        .any(|word| word.starts_with(wanted) || single.is_some_and(|single| word == single))
}

fn holds_all(text: &[String], query: &[String]) -> bool {
    query.iter().all(|word| holds(text, word))
}

struct Candidate<'a> {
    panel: SettingsPanel,
    group: &'a str,
    row: &'a SettingRow,
    named: Vec<String>,
    around: Vec<String>,
}

impl<'a> Candidate<'a> {
    fn new(panel: SettingsPanel, group: &'a str, row: &'a SettingRow) -> Self {
        let mut named: Vec<String> = [
            group,
            &row.label,
            &row.detail,
            &row.value,
            &row.action,
            &row.words,
            keywords(&row.id),
        ]
        .into_iter()
        .flat_map(words)
        .collect();

        named.extend(row.options.iter().flat_map(|option| words(&option)));

        let mut around = named.clone();

        around.extend(words(heading(panel).0));
        around.extend(words(introduction(group)));

        Self {
            panel,
            group,
            row,
            named,
            around,
        }
    }

    fn result(&self, first: bool) -> SettingRow {
        let place = heading(self.panel).0;

        SettingRow {
            kind: SettingControl::Result,
            panel: self.panel,
            section: if first { place.into() } else { "".into() },
            detail: if self.group == place || self.group.is_empty() {
                place.into()
            } else {
                format!("{place}  ·  {}", self.group).into()
            },
            ..self.row.clone()
        }
    }
}

fn candidates(catalog: &[(SettingsPanel, Vec<SettingRow>)]) -> Vec<Candidate<'_>> {
    let mut candidates = Vec::new();

    for (panel, rows) in catalog {
        let mut group = "";

        for row in rows {
            if !row.section.is_empty() {
                group = &row.section;
            }
            if row.kind != SettingControl::Disclosure {
                candidates.push(Candidate::new(*panel, group, row));
            }
        }
    }
    candidates
}

pub(super) fn results(
    catalog: &[(SettingsPanel, Vec<SettingRow>)],
    query: &str,
) -> Vec<SettingRow> {
    let query = words(query);

    if query.is_empty() {
        return Vec::new();
    }

    let candidates = candidates(catalog);
    let names_place = |panel| words(heading(panel).0) == query;

    let mut hits: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| names_place(candidate.panel) || holds_all(&candidate.named, &query))
        .collect();

    if hits.is_empty() {
        hits = candidates
            .iter()
            .filter(|candidate| holds_all(&candidate.around, &query))
            .collect();
    }

    let mut place = None;

    hits.into_iter()
        .map(|hit| hit.result(place.replace(hit.panel) != Some(hit.panel)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(rows: &[(&str, &str, &str)], query: &str) -> Vec<String> {
        let rows = rows
            .iter()
            .map(|(id, section, label)| SettingRow {
                id: (*id).into(),
                section: (*section).into(),
                label: (*label).into(),
                ..Default::default()
            })
            .collect();

        results(&[(SettingsPanel::Shortcuts, rows)], query)
            .into_iter()
            .map(|row| row.id.into())
            .collect()
    }

    #[test]
    fn a_place_name_shows_its_rows_only_when_nothing_is_named_so() {
        let rows = [
            ("shortcut:Back", "Everywhere", "Go back"),
            ("transfer.export", "Backup", "Export settings"),
        ];

        assert_eq!(found(&rows, "backup"), ["transfer.export"]);
        assert_eq!(found(&rows, "shortcuts and backup").len(), rows.len());
        assert_eq!(found(&rows, "shortcuts export"), ["transfer.export"]);
    }

    #[test]
    fn words_match_from_their_start_and_plurals_match_one() {
        let rows = [("one", "Manga", "Show page gaps"), ("two", "", "Language")];

        assert!(found(&rows, "age").is_empty());
        assert_eq!(found(&rows, "lang"), ["two"]);
        assert_eq!(found(&rows, "pages"), ["one"]);
        assert_eq!(found(&rows, "page-gap"), ["one"]);
        assert!(found(&rows, "…").is_empty());
    }
}
