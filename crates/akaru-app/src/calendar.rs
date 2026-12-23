use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use akaru_anilist::{AuthState as AniListAuthState, ListScope, ListStatus, MediaKind};
use akaru_calendar::{
    AniListAiringSource, CalendarEntry, CalendarError, CalendarQuery, CalendarSource,
    DEFAULT_FEED_TTL, DubEndpoints, FeedCache, PopularEndpoints, PopularSchedule, PopularSource,
    ReleaseFilter, RockinChaosDubSource, SourceOutcome, TimeRange, TrackedTitle, merge_and_filter,
};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_store::{Record, RecordError, TableSpec};
use akaru_types::{AniListId, ArtworkSet, EpisodeRef, ProfileId, Timestamp, TitleKey, TitleKind};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use crate::{App, LibraryQuery, ProfilePreferenceError, context::ProfilePreference};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum WeekStart {
    #[default]
    Monday,
    Sunday,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SchedulePart {
    #[default]
    AllAnime,
    Following,
    Popular,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CalendarPreferences {
    pub release_filter: ReleaseFilter,
    pub week_start: WeekStart,
    pub show_watched_marks: bool,
    pub show_still_images: bool,
    #[serde(default)]
    pub part: SchedulePart,
}

impl Default for CalendarPreferences {
    fn default() -> Self {
        Self {
            release_filter: ReleaseFilter::Both,
            week_start: WeekStart::Monday,
            show_watched_marks: true,
            show_still_images: true,
            part: SchedulePart::default(),
        }
    }
}

impl Record for CalendarPreferences {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        if version != 1 {
            return Err(RecordError::UnsupportedVersion {
                found: version,
                current: Self::VERSION,
            });
        }

        let (release_filter, week_start, show_watched_marks, show_still_images) =
            RecordError::decode(payload)?;
        Ok(Self {
            release_filter,
            week_start,
            show_watched_marks,
            show_still_images,
            part: SchedulePart::default(),
        })
    }
}

impl ProfilePreference for CalendarPreferences {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("calendar_preferences");
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCalendarEntry {
    pub entry: CalendarEntry,
    pub watched: bool,
    pub resolvable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarSnapshot {
    pub entries: Vec<ResolvedCalendarEntry>,
    pub anilist_signed_in: bool,
    pub tracked_count: usize,
    pub last_updated: Option<Timestamp>,
    pub delayed_indefinitely: usize,
    pub from_cache: bool,
}

#[derive(Clone, Debug)]
struct CalendarSourceConfig {
    dub_endpoints: DubEndpoints,
    ttl: Duration,
    online: bool,
    anilist_online: bool,
    allow_private: bool,
}

impl Default for CalendarSourceConfig {
    fn default() -> Self {
        Self {
            dub_endpoints: DubEndpoints::default(),
            ttl: DEFAULT_FEED_TTL,
            online: true,
            anilist_online: true,
            allow_private: false,
        }
    }
}

struct TrackedContext {
    titles: Vec<TrackedTitle>,
    anilist_signed_in: bool,
    progress_by_id: BTreeMap<u32, u32>,
    watched_keys: BTreeSet<TitleKey>,
    profile: Option<ProfileId>,
    resolvable_keys: BTreeSet<TitleKey>,
}

impl App {
    pub(crate) async fn autodl_airings(
        &self,
        range: TimeRange,
    ) -> Result<Vec<CalendarEntry>, CalendarError> {
        let Ok(tracking) = self.tracking() else {
            return Ok(Vec::new());
        };
        let Ok(anilist) = tracking.anilist() else {
            return Ok(Vec::new());
        };
        let config = CalendarSourceConfig::default();
        let cache = self.calendar_feed_cache(&config)?;
        let key = format!("anilist:{}", tracking.profile_id().as_str());

        let source = AniListAiringSource::new(anilist, cache, key, !self.synthetic_catalog);
        let query = CalendarQuery {
            ranges: vec![range],
            tracked: self.collect_tracked_calendar().titles,
            force_refresh: false,
        };

        match source.fetch(&query).await {
            Ok(outcome) => Ok(outcome.entries),
            Err(error) => source
                .cached(&query)?
                .map(|value| value.entries)
                .ok_or(error),
        }
    }

    pub fn calendar_preferences(&self) -> Result<CalendarPreferences, ProfilePreferenceError> {
        self.preference()
    }

    pub async fn set_calendar_preferences(
        &self,
        profile: ProfileId,
        preferences: CalendarPreferences,
    ) -> Result<(), ProfilePreferenceError> {
        self.set_preference(profile, preferences).await
    }

    pub fn schedule_library(&self) -> BTreeMap<String, (TitleKey, bool)> {
        self.graph_cards(&LibraryQuery::default())
            .into_iter()
            .filter_map(|card| {
                let id = self.catalog_links(&card.key).imdb?;
                Some((id.as_str().to_owned(), (card.key, card.watched)))
            })
            .collect()
    }

    pub async fn public_calendar(
        &self,
        range: TimeRange,
        entries: Vec<CalendarEntry>,
        include_dubs: bool,
        online: bool,
    ) -> Result<(CalendarSnapshot, BTreeSet<AniListId>), CalendarError> {
        let context = self.collect_tracked_calendar();
        let followed = context
            .titles
            .iter()
            .filter_map(|title| title.anilist_id)
            .collect();
        let mut outcomes = Vec::new();

        if include_dubs && !entries.is_empty() {
            let config = CalendarSourceConfig::default();
            let cache = self.calendar_feed_cache(&config)?;

            let source = RockinChaosDubSource::new(
                cache,
                config.dub_endpoints,
                online && !self.synthetic_catalog,
            );
            let mut seen = BTreeSet::new();

            let tracked = entries
                .iter()
                .filter_map(|entry| {
                    let id = entry.anilist_id?;
                    seen.insert(id).then(|| TrackedTitle {
                        title_key: TitleKey::AniList(id),
                        anilist_id: Some(id),
                        mal_id: entry.mal_id,
                        title: Some(entry.title.clone()),
                        artwork: entry.artwork.clone(),
                        episode_count: entry.total_episodes,
                        is_movie: entry.is_movie,
                    })
                })
                .collect();
            let query = CalendarQuery {
                tracked,
                ranges: vec![range],
                force_refresh: false,
            };

            if let Ok(dubs) = source.fetch(&query).await {
                outcomes.push(dubs);
            }
        }

        outcomes.push(SourceOutcome {
            entries,
            ..Default::default()
        });
        Ok((
            self.build_calendar_snapshot(&context, outcomes, ReleaseFilter::Both, !online),
            followed,
        ))
    }

    pub fn popular_schedule_cached(
        &self,
        range: TimeRange,
    ) -> Result<PopularSchedule, CalendarError> {
        self.popular_source()?.cached(range)
    }

    pub async fn popular_schedule(
        &self,
        range: TimeRange,
        force_refresh: bool,
    ) -> Result<PopularSchedule, CalendarError> {
        self.popular_source()?.fetch(range, force_refresh).await
    }

    fn popular_source(&self) -> Result<PopularSource, CalendarError> {
        Ok(PopularSource::new(
            self.calendar_feed_cache(&CalendarSourceConfig::default())?,
            PopularEndpoints::default(),
            !self.synthetic_catalog && !self.is_offline_mode(),
        ))
    }

    pub fn calendar_cached(&self, ranges: &[TimeRange]) -> Result<CalendarSnapshot, CalendarError> {
        let config = CalendarSourceConfig {
            online: false,
            ..CalendarSourceConfig::default()
        };
        let context = self.collect_tracked_calendar();
        let query = CalendarQuery {
            ranges: ranges.to_vec(),
            tracked: context.titles.clone(),
            force_refresh: false,
        };
        let sources = self.calendar_sources(&config)?;

        let outcomes = sources
            .iter()
            .filter_map(|source| source.cached(&query).ok().flatten())
            .collect();

        Ok(self.build_calendar_snapshot(&context, outcomes, ReleaseFilter::Both, true))
    }

    pub async fn calendar(
        &self,
        ranges: &[TimeRange],
        force_refresh: bool,
    ) -> Result<CalendarSnapshot, CalendarError> {
        let config = CalendarSourceConfig {
            online: !self.synthetic_catalog,
            ..CalendarSourceConfig::default()
        };

        self.calendar_with(ranges, ReleaseFilter::Both, force_refresh, &config)
            .await
    }

    async fn calendar_with(
        &self,
        ranges: &[TimeRange],
        filter: ReleaseFilter,
        force_refresh: bool,
        config: &CalendarSourceConfig,
    ) -> Result<CalendarSnapshot, CalendarError> {
        let context = self.collect_tracked_calendar();
        let query = CalendarQuery {
            ranges: ranges.to_vec(),
            tracked: context.titles.clone(),
            force_refresh,
        };
        let sources = self.calendar_sources(config)?;

        let results = join_all(sources.iter().map(|source| async {
            match source.fetch(&query).await {
                Ok(outcome) => Some(outcome),
                Err(_) => source.cached(&query).ok().flatten(),
            }
        }))
        .await;
        let outcomes: Vec<_> = results.into_iter().flatten().collect();
        let from_cache = outcomes.iter().all(|item| item.from_cache);

        Ok(self.build_calendar_snapshot(&context, outcomes, filter, from_cache))
    }

    fn calendar_sources(
        &self,
        config: &CalendarSourceConfig,
    ) -> Result<Vec<Box<dyn CalendarSource>>, CalendarError> {
        let cache = self.calendar_feed_cache(config)?;
        let mut sources: Vec<Box<dyn CalendarSource>> = vec![Box::new(RockinChaosDubSource::new(
            cache.clone(),
            config.dub_endpoints.clone(),
            config.online,
        ))];

        if let Ok(tracking) = self.tracking()
            && let Ok(anilist) = tracking.anilist()
        {
            let cache_key = format!("anilist:{}", tracking.profile_id().as_str());

            sources.push(Box::new(AniListAiringSource::new(
                anilist,
                cache,
                cache_key,
                config.online && config.anilist_online,
            )));
        }

        Ok(sources)
    }

    fn calendar_feed_cache(
        &self,
        config: &CalendarSourceConfig,
    ) -> Result<FeedCache, CalendarError> {
        let address_policy = if config.allow_private {
            AddressPolicy::AllowPrivate
        } else {
            AddressPolicy::PublicOnly
        };
        let client = ScopedClient::new(ClientProfile {
            address_policy,
            request_timeout: Duration::from_secs(12),
            connect_timeout: Duration::from_secs(5),
            max_body_bytes: 4 * 1024 * 1024,
            ..ClientProfile::default()
        })?;

        Ok(FeedCache::new(self.scope.store(), client, config.ttl))
    }

    fn collect_tracked_calendar(&self) -> TrackedContext {
        let profile = self.active_profile().map(|profile| profile.id);
        let mut by_anilist: BTreeMap<u32, TrackedTitle> = BTreeMap::new();
        let mut anilist_signed_in = false;
        let mut progress_by_id = BTreeMap::new();
        let mut watched_keys = BTreeSet::new();
        let mut resolvable_keys = BTreeSet::new();

        if let Ok(tracking) = self.tracking()
            && let Ok(anilist) = tracking.anilist()
        {
            let auth = anilist.auth_state();

            anilist_signed_in = matches!(auth, AniListAuthState::SignedIn { .. });

            if matches!(
                auth,
                AniListAuthState::SignedIn { .. } | AniListAuthState::NeedsSignIn { .. }
            ) && let Ok(snapshot) = anilist.snapshot(ListScope::Account, MediaKind::Anime)
            {
                for entry in snapshot.entries {
                    let id = entry.key.id;

                    progress_by_id.insert(id.get(), entry.progress);

                    if !matches!(entry.status, ListStatus::Current | ListStatus::Planning) {
                        continue;
                    }

                    let key = TitleKey::AniList(id);
                    let media = entry.media.as_ref();

                    by_anilist.insert(
                        id.get(),
                        TrackedTitle {
                            title_key: key,
                            anilist_id: Some(id),
                            mal_id: None,
                            title: media.and_then(|m| m.title.clone()),
                            artwork: ArtworkSet {
                                poster: media.and_then(|m| m.cover_url.clone()),
                                backdrop: None,
                                logo: None,
                            },
                            episode_count: media.and_then(|m| m.episodes),
                            is_movie: false,
                        },
                    );
                }
            }
        }

        for card in self.graph_cards(&LibraryQuery::default()) {
            if card.watched {
                watched_keys.insert(card.key.clone());
            }

            resolvable_keys.insert(card.key.clone());

            let links = self.catalog_links(&card.key);
            let anilist_id = match &card.key {
                TitleKey::AniList(id) => Some(*id),
                _ => links.anilist,
            };
            let Some(id) = anilist_id else {
                continue;
            };

            resolvable_keys.insert(TitleKey::AniList(id));

            let entry = by_anilist.entry(id.get()).or_insert_with(|| TrackedTitle {
                title_key: card.key.clone(),
                anilist_id: Some(id),
                mal_id: links.mal,
                title: Some(card.title.clone()),
                artwork: card.artwork.clone(),
                episode_count: None,
                is_movie: card.kind == TitleKind::Movie,
            });

            entry.title_key = card.key;
            entry.is_movie |= card.kind == TitleKind::Movie;
            if entry.title.is_none() && !card.title.is_empty() {
                entry.title = Some(card.title);
            }
            if entry.artwork.poster.is_none() {
                entry.artwork.poster = card.artwork.poster;
            }
            if entry.artwork.backdrop.is_none() {
                entry.artwork.backdrop = card.artwork.backdrop;
            }
            if entry.mal_id.is_none() {
                entry.mal_id = links.mal;
            }
        }

        TrackedContext {
            profile,
            titles: by_anilist.into_values().collect(),
            anilist_signed_in,
            progress_by_id,
            watched_keys,
            resolvable_keys,
        }
    }

    fn build_calendar_snapshot(
        &self,
        context: &TrackedContext,
        outcomes: Vec<SourceOutcome>,
        filter: ReleaseFilter,
        from_cache: bool,
    ) -> CalendarSnapshot {
        let mut raw_entries = Vec::new();
        let mut last_updated = None;
        let mut delayed_indefinitely = 0usize;

        for outcome in outcomes {
            raw_entries.extend(outcome.entries);
            delayed_indefinitely += outcome.delayed_indefinitely;
            if let Some(updated) = outcome.last_updated {
                last_updated =
                    Some(last_updated.map_or(updated, |prev: Timestamp| prev.max(updated)));
            }
        }

        let merged = merge_and_filter(raw_entries, |entry| entry, None, filter);
        let store = self.scope.store();
        let mut metadata = BTreeMap::new();

        let entries = merged
            .into_iter()
            .map(|mut entry| {
                if let Some(id) = entry.anilist_id
                    && let Some(details) = metadata
                        .entry(id)
                        .or_insert_with(|| self.cached_anime(&TitleKey::AniList(id)))
                    && let Some(image) = details
                        .episodes
                        .get(&entry.episode_number.to_string())
                        .and_then(|episode| episode.image.clone())
                {
                    entry.artwork.backdrop = Some(image);
                }

                let catalog_key = entry.title_key.take().filter(|key| {
                    matches!(key, TitleKey::AniList(id) if id.get() != 0)
                        || context.resolvable_keys.contains(key)
                        || self.title(key).is_some()
                });

                entry.title_key = catalog_key.or_else(|| {
                    entry
                        .anilist_id
                        .filter(|id| id.get() != 0)
                        .map(TitleKey::AniList)
                });

                let watched = entry
                    .anilist_id
                    .and_then(|id| context.progress_by_id.get(&id.get()))
                    .is_some_and(|progress| entry.episode_number <= *progress)
                    || entry.title_key.as_ref().is_some_and(|key| {
                        (entry.is_movie && context.watched_keys.contains(key))
                            || context.profile.as_ref().is_some_and(|profile| {
                                let episode = if entry.is_movie {
                                    EpisodeRef::Movie
                                } else {
                                    EpisodeRef::Main {
                                        number: entry.episode_number,
                                    }
                                };

                                crate::continuity::read(&store, profile, key, &episode)
                                    .is_ok_and(|state| state.watched.is_some())
                            })
                    });
                let resolvable = entry.title_key.is_some();

                ResolvedCalendarEntry {
                    entry,
                    watched,
                    resolvable,
                }
            })
            .collect();

        CalendarSnapshot {
            entries,
            anilist_signed_in: context.anilist_signed_in,
            tracked_count: context.titles.len(),
            last_updated,
            delayed_indefinitely,
            from_cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_calendar::{DubEndpoints, ReleaseFilter};
    use akaru_library::{Assignment, Candidate, CandidateFormat, EpisodeSpan};
    use akaru_types::{AniListId, EpisodeRef, Timestamp, TitleKey};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{CalendarSourceConfig, TimeRange};
    use crate::{
        App, CalendarPreferences, MatchDecision, MemorySecretStore, StartConfig, WeekStart,
    };

    const SCHEDULE_JSON: &str = r#"[{
        "id": 21,
        "idMal": 21,
        "title": { "english": "ONE PIECE", "romaji": "ONE PIECE" },
        "format": "TV",
        "airingSchedule": {
            "nodes": [
                { "episode": 1164, "airingAt": 1797354000, "delayed": false }
            ]
        }
    }]"#;

    async fn spawn_dub_mock() -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };

                tokio::spawn(async move {
                    let mut buffer = [0u8; 1024];

                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]);
                    let body = if request.starts_with("GET /dub-schedule.json") {
                        SCHEDULE_JSON
                    } else {
                        "[]"
                    };
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                });
            }
        });

        addr
    }

    #[tokio::test]
    async fn popular_schedule_uses_the_same_cache_without_an_account_or_connection() {
        let directory = tempfile::tempdir().unwrap();
        let range = TimeRange::new(
            Timestamp::from_unix_millis(1_797_350_000_000),
            Timestamp::from_unix_millis(1_797_450_000_000),
        );

        for synthetic_catalog in [false, true] {
            let app = App::start(
                StartConfig {
                    database_path: directory
                        .path()
                        .join(format!("popular-{synthetic_catalog}.redb")),
                    synthetic_catalog,
                },
                Arc::new(MemorySecretStore::default()),
            )
            .await
            .unwrap();

            if !synthetic_catalog {
                app.set_offline_mode(true).unwrap();
            }

            let cached = app.popular_schedule_cached(range).unwrap();
            let fetched = app.popular_schedule(range, true).await.unwrap();

            assert_eq!(fetched, cached);
            assert!(cached.from_cache);
            assert_eq!(cached.updated, None);
            assert!(cached.releases.is_empty());

            app.shutdown().await;
        }
    }

    #[tokio::test]
    async fn calendar_dubs_open_anilist_titles_without_a_local_library() {
        let directory = tempfile::tempdir().unwrap();
        let app = App::start(
            StartConfig {
                database_path: directory.path().join("calendar-dubs.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let context = app.collect_tracked_calendar();
        let entry = super::CalendarEntry {
            title_key: None,
            anilist_id: Some(AniListId::new(21)),
            mal_id: None,
            title: "ONE PIECE".into(),
            episode_number: 1164,
            total_episodes: None,
            air_time: crate::Timestamp::from_unix_millis(1797354000000),
            release_kind: crate::ReleaseKind::Dub,
            flags: crate::ReleaseFlags::default(),
            delayed: false,
            artwork: crate::ArtworkSet::default(),
            source: crate::CalendarSourceKind::RockinChaosDub,
            is_movie: false,
        };

        let snapshot = app.build_calendar_snapshot(
            &context,
            vec![super::SourceOutcome {
                entries: vec![entry],
                ..Default::default()
            }],
            ReleaseFilter::DubOnly,
            true,
        );

        assert_eq!(snapshot.tracked_count, 0);

        let release = &snapshot.entries[0];

        assert_eq!(
            release.entry.title_key,
            Some(TitleKey::AniList(AniListId::new(21)))
        );
        assert!(
            release.resolvable,
            "public calendar titles must not require a local match"
        );

        app.shutdown().await;
    }

    #[test]
    fn calendar_preferences_upgrade_preserves_choices() {
        use akaru_store::Record;

        let prefs = CalendarPreferences::upgrade(1, &[2, 1, 0, 1]).unwrap();

        assert_eq!(prefs.release_filter, ReleaseFilter::PreferDub);
        assert_eq!(prefs.week_start, WeekStart::Sunday);
        assert!(!prefs.show_watched_marks);
        assert!(prefs.show_still_images);
        assert_eq!(prefs.part, super::SchedulePart::AllAnime);
    }

    #[tokio::test]
    async fn calendar_preferences_persist_per_profile() {
        let directory = tempfile::tempdir().unwrap();
        let config = StartConfig {
            database_path: directory.path().join("calendar-prefs.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        let app = App::start(config.clone(), secrets.clone()).await.unwrap();
        let first = app.active_profile().unwrap();
        let second = app.create_profile("Second".into(), None).await.unwrap();

        let prefs = CalendarPreferences {
            release_filter: ReleaseFilter::PreferDub,
            week_start: WeekStart::Sunday,
            show_watched_marks: false,
            show_still_images: false,
            part: super::SchedulePart::Following,
        };

        app.set_calendar_preferences(first.id.clone(), prefs)
            .await
            .unwrap();
        app.switch_profile(second.id, None).await.unwrap();

        assert_eq!(
            app.calendar_preferences().unwrap(),
            CalendarPreferences::default()
        );

        app.switch_profile(first.id, None).await.unwrap();

        assert_eq!(app.calendar_preferences().unwrap(), prefs);

        app.shutdown().await;
    }

    #[tokio::test]
    async fn calendar_includes_local_library_matched_anilist_titles_without_sign_in() {
        let addr = spawn_dub_mock().await;
        let directory = tempfile::tempdir().unwrap();
        let library_dir = directory.path().join("anime");
        let show_dir = library_dir.join("One Piece");

        std::fs::create_dir_all(&show_dir).unwrap();
        std::fs::write(show_dir.join("One Piece - 1163.mkv"), b"video").unwrap();

        let config = StartConfig {
            database_path: directory.path().join("calendar-library.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        let app = App::start(config, secrets).await.unwrap();

        let mut candidate = Candidate::new(TitleKey::AniList(AniListId::new(21)), "ONE PIECE");

        candidate.format = CandidateFormat::Tv;
        candidate.year = Some(1999);
        app.replace_library_candidates(vec![candidate]);

        let (_, summary) = app.add_library_root(library_dir).await.unwrap();

        assert_eq!(summary.discovered, 1);

        let inbox = app.match_inbox().await.unwrap();

        if let Some(item) = inbox.to_review.iter().flat_map(|g| &g.items).next() {
            let reviewed = app
                .review_match(
                    item.file.id.clone(),
                    MatchDecision::Fix {
                        title: TitleKey::AniList(AniListId::new(21)),
                        episodes: Some(EpisodeSpan::single(EpisodeRef::Main { number: 1163 })),
                    },
                )
                .await
                .unwrap();

            assert!(matches!(reviewed.assignment, Assignment::Matched { .. }));
        }

        let source_cfg = CalendarSourceConfig {
            dub_endpoints: DubEndpoints {
                schedule_url: format!("http://{addr}/dub-schedule.json"),
                feed_url: format!("http://{addr}/dub-episode-feed.json"),
            },
            online: true,
            anilist_online: false,
            allow_private: true,
            ..CalendarSourceConfig::default()
        };

        let snapshot = app
            .calendar_with(&[], ReleaseFilter::DubOnly, true, &source_cfg)
            .await
            .unwrap();

        assert!(!snapshot.anilist_signed_in);
        assert_eq!(snapshot.tracked_count, 1);
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(
            snapshot.entries[0].entry.anilist_id,
            Some(AniListId::new(21))
        );
        assert_eq!(snapshot.entries[0].entry.episode_number, 1164);
        assert!(snapshot.entries[0].resolvable);

        app.shutdown().await;
    }
}
