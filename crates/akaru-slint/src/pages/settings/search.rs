use slint::Model;

use super::sections::{heading, introduction};
use crate::{SettingControl, SettingRow, SettingsPanel};

const SHORTEST_PLURAL: usize = 4;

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
