//! Profile-scoped rules, evaluated against the current indexed library.
//! No provider calls, guessed runtimes, or unplayable discovery cards.
use crate::{
    App, Availability, Card, LibraryQuery, ProfileId, ProfilePreferenceError, TitleKey, TitleKind,
    context::ProfilePreference,
};
use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize)]
struct Pins(Vec<SmartShelf>);
impl Record for Pins {}

impl ProfilePreference for Pins {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("home_smart_shelves_v1");
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SmartShelf {
    pub mood: u8,
    pub minutes: u16,
    pub kind: Option<TitleKind>,
    pub unstarted: bool,
    pub offline: bool,
    pub finished: bool,
}

pub struct ShelfPick {
    pub card: Card,
    pub minutes: Option<u64>,
    pub local: bool,
    pub finished: bool,
}

impl SmartShelf {
    pub const MOODS: [&'static str; 7] = [
        "Any mood",
        "Light",
        "Thrilling",
        "Sci-fi",
        "Moving",
        "Adventure",
        "Romantic",
    ];
    pub const TIMES: [u16; 7] = [0, 25, 45, 60, 90, 120, 180];

    pub fn mood_label(&self) -> &'static str {
        Self::MOODS
            .get(self.mood as usize)
            .copied()
            .unwrap_or("Any mood")
    }

    pub fn matches(&self, pick: &ShelfPick) -> bool {
        let card = &pick.card;
        if self.kind.is_some_and(|kind| card.kind != kind)
            || (self.unstarted && (card.watched || card.progress.is_some()))
            || (self.offline && !pick.local)
            || (self.finished && !pick.finished)
            || (self.minutes > 0
                && !pick
                    .minutes
                    .is_some_and(|m| m > 0 && m <= u64::from(self.minutes)))
        {
            return false;
        }
        let genres: &[&str] = match self.mood {
            0 => return true,
            1 => &["Comedy", "Slice of Life", "Family"],
            2 => &["Action", "Mystery", "Thriller", "Suspense", "Horror"],
            3 => &[
                "Science Fiction",
                "Sci-Fi",
                "Sci Fi",
                "Science Fiction & Fantasy",
                "Sci-Fi & Fantasy",
            ],
            4 => &["Drama", "Drama & Romance"],
            5 => &["Adventure", "Fantasy", "Action & Adventure"],
            6 => &["Romance", "Romantic Comedy"],
            _ => return false,
        };
        card.genres.iter().any(|g| {
            genres
                .iter()
                .any(|other| g.trim().eq_ignore_ascii_case(other))
        })
    }
}

impl App {
    pub fn smart_shelves(&self) -> Result<Vec<SmartShelf>, ProfilePreferenceError> {
        Ok(self.preference::<Pins>()?.0)
    }

    pub async fn save_smart_shelves(
        &self,
        profile: ProfileId,
        rules: Vec<SmartShelf>,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, Pins(rules)).await
    }

    /// Run off the UI thread, not in a render callback. Only known positive
    /// runtimes can satisfy a time limit. For paused media use time remaining.
    pub fn shelf_candidates(&self, offline: bool) -> Vec<ShelfPick> {
        let query = LibraryQuery::default();
        let offline = offline || self.is_offline_mode();
        let mut present = std::collections::HashSet::new();
        let cards = if self.synthetic_catalog {
            self.catalog.query(&query)
        } else {
            // Use the same visible-file snapshot as the catalog. Resolving each ID
            // separately re-read the file and profile record twice per candidate.
            let roots: std::collections::HashMap<_, _> = self
                .library_roots()
                .unwrap_or_default()
                .into_iter()
                .map(|root| (root.id, root.directory))
                .collect();
            self.graph_cards_with_files(&query, |files| {
                for file in files {
                    if let crate::Assignment::Matched { title, .. } = &file.assignment
                        && !present.contains(title)
                        && let Some(root) = roots.get(&file.root)
                        && root.join(file.path.as_path()).is_file()
                    {
                        present.insert(title.clone());
                    }
                }
            })
        };
        let profile = self.scope.current_profile();
        let online: std::collections::BTreeSet<_> = self
            .servers()
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.status == crate::ConnectionStatus::Online)
            .map(|s| s.id)
            .collect();
        let downloaded: std::collections::HashMap<_, _> = self
            .downloads()
            .unwrap_or_default()
            .into_iter()
            .filter(|job| job.state == crate::DownloadState::Completed)
            .filter_map(|job| {
                let key = job.canonical_title.clone().or_else(|| {
                    Some(TitleKey::Server {
                        server: job.metadata.server_id.clone()?,
                        item: job.metadata.server_item_id.clone()?,
                    })
                })?;
                let copy = self.local_copy_by_key(&job.global_key)?;
                if !copy.primary_path.is_file() || !copy.part_paths.iter().all(|p| p.is_file()) {
                    return None;
                }
                Some((self.canonical_title(&key), copy.metadata.duration_ms))
            })
            .collect();
        let mut picks = Vec::new();

        for mut card in cards {
            if card.kind == TitleKind::Manga {
                continue;
            }
            if let Some(profile) = &profile {
                crate::catalog::apply_server_watch(profile, &mut card);
            }
            let local = present.contains(&card.key)
                || downloaded.contains_key(&card.key)
                || (self.synthetic_catalog
                    && card
                        .playable_sources
                        .iter()
                        .any(|source| matches!(source, Availability::LocalFile(_))));

            let remote = card.playable_sources.iter().find_map(|s| match s {
                Availability::ServerItem { server, item, .. }
                    if !offline && online.contains(server) =>
                {
                    Some(TitleKey::Server {
                        server: server.clone(),
                        item: item.clone(),
                    })
                }
                _ => None,
            });
            if !local && (offline || remote.is_none()) {
                continue;
            }
            let mut finished = false;
            let mut runtime = card
                .progress
                .as_ref()
                .map(|p| {
                    p.duration
                        .as_millis()
                        .saturating_sub(p.position.as_millis())
                })
                .filter(|ms| *ms > 0);
            runtime = runtime.or_else(|| downloaded.get(&card.key).copied().flatten());
            if self.synthetic_catalog {
                runtime.get_or_insert_with(|| {
                    crate::catalog::Catalog::duration(card.kind).as_millis()
                });
                finished = card.kind == TitleKind::Anime;
            } else {
                if runtime.is_none()
                    && let Some(key) = &remote
                {
                    runtime = self
                        .known_server_runtime(key)
                        .and_then(|d| u64::try_from(d.as_millis()).ok());
                }
                if let TitleKey::AniList(id) = &card.key
                    && let Ok(Some(row)) = self.local.metadata.latest(*id)
                {
                    let metadata = row.metadata;
                    finished = metadata.episode_count > 0
                        && metadata
                            .aired_episode_count
                            .is_some_and(|n| n >= metadata.episode_count);
                    if runtime.is_none() && card.progress.is_none() {
                        runtime = metadata
                            .episodes
                            .get("1")
                            .and_then(|e| e.duration)
                            .map(|d| d.as_millis());
                    }
                }
            }
            let minutes = runtime.filter(|ms| *ms > 0).map(|ms| ms.div_ceil(60_000));
            picks.push(ShelfPick {
                card,
                minutes,
                local,
                finished,
            });
        }
        picks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shelf_table_keeps_its_stored_name() {
        assert_eq!(Pins::TABLE.name(), "home_smart_shelves_v1");
    }

    #[test]
    fn duration_and_mood_never_admit_unknown_or_unavailable_titles() {
        let app = App::synthetic().unwrap();
        let mut picks = app.shelf_candidates(true);
        assert!(
            picks.len() > 3
                && picks
                    .iter()
                    .all(|p| p.local && !p.card.playable_sources.is_empty())
        );
        let mut pick = picks.pop().unwrap();
        pick.card.genres = vec!["Science Fiction".to_owned()];
        let rule = SmartShelf {
            mood: 3,
            minutes: 120,
            offline: true,
            ..Default::default()
        };
        pick.minutes = Some(120);
        assert!(rule.matches(&pick));
        for time in [None, Some(0), Some(121)] {
            pick.minutes = time;
            assert!(!rule.matches(&pick));
        }
        pick.minutes = Some(100);
        pick.card.genres.clear();
        assert!(!rule.matches(&pick));
    }

    #[tokio::test]
    async fn home_pins_persist_by_profile_and_not_across_switches() {
        use crate::{MemorySecretStore, StartConfig};
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: dir.path().join("pins.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());
        let app = App::start(config.clone(), secrets.clone()).await.unwrap();
        let first = app.active_profile().unwrap().id;
        let guest = app.create_profile("Guest".into(), None).await.unwrap();
        let pins = vec![SmartShelf {
            mood: 3,
            minutes: 120,
            unstarted: true,
            ..Default::default()
        }];
        app.save_smart_shelves(first.clone(), pins.clone())
            .await
            .unwrap();
        app.switch_profile(guest.id, None).await.unwrap();
        assert!(app.smart_shelves().unwrap().is_empty());
        assert!(app.save_smart_shelves(first.clone(), vec![]).await.is_err());
        app.switch_profile(first, None).await.unwrap();
        app.shutdown().await;
        drop(app);
        let reopened = App::start(config, secrets).await.unwrap();
        assert_eq!(reopened.smart_shelves().unwrap(), pins);
        reopened.shutdown().await;
    }
}
