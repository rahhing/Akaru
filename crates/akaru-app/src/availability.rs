//! Profile-scoped, one-shot notifications. Only inspect media metadata; never
//! create a playback session or send progress when checking a rule.
use akaru_servers::AvailableEdition;
use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{App, Availability, LibraryId, ServerId, TitleKey, TrackingError, TrackingProfile};

const ALERTS: TableSpec<&str, Rules> = TableSpec::new("title_availability_alerts");

#[derive(Default, Serialize, Deserialize)]
struct Rules(Vec<AvailabilityAlert>);
impl Record for Rules {}

const PENDING: TableSpec<&str, Inbox> = TableSpec::new("title_availability_inbox");
#[derive(Default, Serialize, Deserialize)]
struct Inbox {
    next: u64,
    messages: Vec<(u64, TitleKey, String)>,
}
impl Record for Inbox {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AvailabilityAlert {
    pub key: TitleKey,
    pub library: Option<(ServerId, LibraryId)>,
    pub audio: String,
    pub min_height: u32,
}

fn language(code: &str) -> String {
    let code = code
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match code.as_str() {
        "english" | "eng" => "en".into(),
        "japanese" | "jpn" => "ja".into(),
        "swedish" | "swe" => "sv".into(),
        "spanish" | "spa" => "es".into(),
        "french" | "fre" | "fra" => "fr".into(),
        "german" | "ger" | "deu" => "de".into(),
        _ => code,
    }
}

impl AvailabilityAlert {
    fn matches(&self, server: &ServerId, edition: &AvailableEdition) -> bool {
        self.library
            .as_ref()
            .is_none_or(|(s, l)| s == server && edition.library.as_ref() == Some(l))
            && (self.audio.is_empty() || edition.audio.iter().any(|a| language(a) == self.audio))
            && (self.min_height == 0 || edition.height.is_some_and(|h| h >= self.min_height))
    }
}

impl TrackingProfile {
    pub fn pending_availability(&self) -> Result<Vec<(u64, TitleKey, String)>, TrackingError> {
        self.check_open()?;
        let read = self.store().read()?;
        let Some(table) = read.open_if_exists(&PENDING)? else {
            return Ok(Vec::new());
        };
        Ok(table
            .get(self.profile_id().as_str())?
            .unwrap_or_default()
            .messages)
    }

    pub fn acknowledge_availability(&self, ids: &[u64]) -> Result<(), TrackingError> {
        self.check_open()?;
        let write = self.store().write()?;
        {
            let mut table = write.open(&PENDING)?;
            let id = self.profile_id().as_str();
            let mut inbox = table.get(id)?.unwrap_or_default();
            inbox.messages.retain(|(n, _, _)| !ids.contains(n));
            table.insert(id, &inbox)?;
        }
        write.commit()?;
        Ok(())
    }

    // Consume a rule only in the same commit that makes its notice durable.
    fn matched(&self, rule: &AvailabilityAlert, title: &str) -> Result<Option<u64>, TrackingError> {
        self.check_open()?;
        let write = self.store().write()?;
        let number;
        {
            let id = self.profile_id().as_str();
            let mut table = write.open(&ALERTS)?;
            let mut rules = table.get(id)?.unwrap_or_default();
            let Some(i) = rules.0.iter().position(|r| r == rule) else {
                return Ok(None);
            };
            rules.0.remove(i);
            table.insert(id, &rules)?;
            drop(table);
            let mut table = write.open(&PENDING)?;
            let mut inbox = table.get(id)?.unwrap_or_default();
            if inbox.messages.len() >= 24 {
                return Ok(None);
            }
            inbox.next = inbox.next.wrapping_add(1);
            number = inbox.next;
            inbox
                .messages
                .push((number, rule.key.clone(), title.to_owned()));
            table.insert(id, &inbox)?;
        }
        write.commit()?;
        Ok(Some(number))
    }

    pub fn availability_alerts(&self) -> Result<Vec<AvailabilityAlert>, TrackingError> {
        self.check_open()?;
        let read = self.store().read()?;
        let Some(table) = read.open_if_exists(&ALERTS)? else {
            return Ok(Vec::new());
        };
        Ok(table.get(self.profile_id().as_str())?.unwrap_or_default().0)
    }

    /// Compare and remove the exact rule so an in-flight check cannot consume
    /// a replacement preference, even after an account switch.
    pub fn set_availability_alert(
        &self,
        rule: &AvailabilityAlert,
        enabled: bool,
    ) -> Result<bool, TrackingError> {
        self.check_open()?;
        let write = self.store().write()?;
        {
            let mut table = write.open(&ALERTS)?;
            let id = self.profile_id().as_str();
            let mut rules = table.get(id)?.unwrap_or_default();
            if enabled {
                rules.0.retain(|r| r.key != rule.key);
                if rules.0.len() >= 32 {
                    return Ok(false);
                }
                rules.0.push(rule.clone());
            } else {
                let Some(i) = rules.0.iter().position(|r| r == rule) else {
                    return Ok(false);
                };
                rules.0.remove(i);
            }
            table.insert(id, &rules)?;
        }
        write.commit()?;
        Ok(true)
    }
}

impl App {
    pub async fn check_availability_alert(&self, cursor: usize) -> Option<(u64, TitleKey, String)> {
        if self.synthetic_catalog || self.is_offline_mode() {
            return None;
        }
        let profile = self.tracking().ok()?;
        let rules = profile.availability_alerts().ok()?;
        let rule = rules.get(cursor.checked_rem(rules.len())?)?;
        let (_, media) = self.media_profile().ok()?;
        profile.check_open().ok()?;
        // The polling task already budgets 35s for the whole rule. Slow
        // multi-season titles must be allowed to use that shared budget.
        let page =
            crate::media_api::scoped_read(&profile.scope, self.catalog_title(rule.key.clone()))
                .await?
                .ok()?;
        profile.check_open().ok()?;
        if page.title.card.key != rule.key {
            return None;
        }
        let mut sources = BTreeSet::new();
        for entry in &page.title.card.playable_sources {
            if let Availability::ServerItem { server, item, .. } = entry
                && rule.library.as_ref().is_none_or(|(s, _)| s == server)
            {
                sources.insert((server, item));
            }
        }
        // Rotate a bounded batch for long shows. A mismatched or unavailable
        // edition is not evidence that the preferred copy has arrived.
        let skip = (cursor / rules.len())
            .wrapping_mul(4)
            .checked_rem(sources.len())?;
        let take = sources.len().min(4);
        for (server, item) in sources.iter().copied().cycle().skip(skip).take(take) {
            profile.check_open().ok()?;
            if self.is_offline_mode() {
                return None;
            }
            let Ok(session) = media.session(server) else {
                continue;
            };
            let Some(provider) = session.source.playback_init() else {
                continue;
            };
            // Do not let one unresponsive source starve the rest of the batch.
            let Ok(Ok(editions)) = crate::media_api::scoped_read(
                &profile.scope,
                tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    provider.available_editions(item),
                ),
            )
            .await?
            else {
                continue;
            };
            if !self.is_offline_mode()
                && media.ensure_current(&session).is_ok()
                && editions.iter().any(|edition| rule.matches(server, edition))
            {
                profile.check_open().ok()?;
                let n = profile.matched(rule, &page.title.card.title).ok()??;
                return Some((n, rule.key.clone(), page.title.card.title.clone()));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_matches_cannot_consume_replacements_and_matches_survive_until_read() {
        let app = App::synthetic().unwrap();
        let profile = app.tracking().unwrap();
        let mut rule = AvailabilityAlert {
            key: TitleKey::AniList(crate::AniListId::new(42)),
            library: None,
            audio: String::new(),
            min_height: 0,
        };
        assert!(profile.set_availability_alert(&rule, true).unwrap());
        let stale = rule.clone();
        rule.min_height = 1080;
        assert!(profile.set_availability_alert(&rule, true).unwrap());
        assert_eq!(profile.matched(&stale, "Orbit").unwrap(), None);
        assert!(profile.pending_availability().unwrap().is_empty());
        let id = profile.matched(&rule, "Orbit").unwrap().unwrap();
        assert!(profile.availability_alerts().unwrap().is_empty());
        profile.acknowledge_availability(&[id + 1]).unwrap();
        assert_eq!(
            profile.pending_availability().unwrap(),
            vec![(id, rule.key, "Orbit".to_owned())]
        );
        profile.acknowledge_availability(&[id]).unwrap();
        assert!(profile.pending_availability().unwrap().is_empty());
    }
    #[test]
    fn all_preferences_must_match_one_edition_on_the_right_server() {
        let server = ServerId::new("one");
        let library = LibraryId::new("films");
        let rule = AvailabilityAlert {
            key: TitleKey::AniList(crate::AniListId::new(1)),
            library: Some((server.clone(), library.clone())),
            audio: "ja".into(),
            min_height: 1080,
        };
        let mut edition = AvailableEdition {
            movie: None,
            version: None,
            library: Some(library),
            audio: vec!["jpn".into()],
            height: Some(720),
        };
        assert!(!rule.matches(&server, &edition));
        edition.height = Some(1080);
        assert!(rule.matches(&server, &edition));
        assert!(!rule.matches(&ServerId::new("two"), &edition));
        edition.audio = vec!["en-US".into()];
        assert!(!rule.matches(&server, &edition));
        edition.audio = vec!["ja-JP".into()];
        edition.library = None;
        assert!(!rule.matches(&server, &edition));
    }
}
