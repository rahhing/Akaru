use std::{collections::HashMap, time::Duration};

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use satra_types::{ImdbId, Timestamp, TmdbKey, TvdbId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::time::{Instant, sleep_until};

use crate::{
    TrackerClient, TrackerError, TrackerService,
    transport::{RequestBody, check_status},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MediaIds {
    pub imdb: Option<ImdbId>,
    pub tvdb: Option<TvdbId>,
    pub tmdb: Option<TmdbKey>,
    pub trakt: Option<u32>,
    pub simkl: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MediaTarget {
    pub ids: MediaIds,
    pub coordinates: Option<(u32, u32)>,
}

impl MediaTarget {
    pub fn movie(ids: MediaIds) -> Self {
        Self {
            ids,
            coordinates: None,
        }
    }

    pub fn episode(ids: MediaIds, season: u32, number: u32) -> Self {
        Self {
            ids,
            coordinates: Some((season, number)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct HistoryEntry {
    pub target: MediaTarget,
    pub watched_at: Option<Timestamp>,
}

impl HistoryEntry {
    pub fn new(target: MediaTarget, watched_at: Option<Timestamp>) -> Self {
        Self { target, watched_at }
    }
}

pub trait EpisodeHistoryTracker: Send + Sync {
    fn history_row_identity(&self, target: &MediaTarget) -> Option<String>;

    fn write_history<'a>(
        &'a self,
        entries: &'a [HistoryEntry],
        watched: bool,
    ) -> BoxFuture<'a, Result<(), TrackerError>>;
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum PlaybackState {
    Start,
    Pause,
    Seek,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrobblePolicy {
    pub resend_throttle: Duration,
    pub seek_throttle: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrobbleOutcome {
    Sent { watched: bool },
    Skipped,
}

pub trait RealtimeScrobbleTracker: Send + Sync {
    fn scrobble_policy(&self) -> ScrobblePolicy;

    fn scrobble<'a>(
        &'a self,
        target: &'a MediaTarget,
        state: PlaybackState,
        progress: f64,
    ) -> BoxFuture<'a, Result<ScrobbleOutcome, TrackerError>>;

    fn reconcile_watched_after_stop<'a>(
        &'a self,
        entry: &'a HistoryEntry,
        outcome: ScrobbleOutcome,
    ) -> BoxFuture<'a, Result<(), TrackerError>>;
}

#[derive(Clone)]
pub struct HistoryTracker {
    client: TrackerClient,
}

#[derive(Default)]
pub(crate) struct Playback {
    epoch: u64,
    next_simkl_request: Option<Instant>,
    items: HashMap<String, PlaybackItem>,
}

#[derive(Default)]
struct PlaybackItem {
    state: Option<PlaybackState>,
    last_report: Option<Instant>,
    last_seek: Option<Instant>,
}

impl HistoryTracker {
    pub fn new(client: TrackerClient) -> Result<Self, TrackerError> {
        if client.service() == TrackerService::Mal {
            return Err(TrackerError::Unsupported(client.service()));
        }

        Ok(Self { client })
    }

    pub fn client(&self) -> &TrackerClient {
        &self.client
    }

    async fn report(
        &self,
        target: &MediaTarget,
        state: PlaybackState,
        progress: f64,
    ) -> Result<ScrobbleOutcome, TrackerError> {
        let service = self.client.service();
        let policy = self.scrobble_policy();
        let Some(key) = self.history_row_identity(target) else {
            return Ok(ScrobbleOutcome::Skipped);
        };

        if !progress.is_finite() {
            return Err(TrackerError::InvalidPlaybackProgress);
        }

        let progress = progress.clamp(0.0, 100.0);
        let progress = match service {
            TrackerService::Simkl | TrackerService::Mdblist => (progress * 100.0).round() / 100.0,
            _ => progress,
        };
        let epoch = self.client.auth_epoch();
        let mut playback = self.client.playback().lock().await;

        self.client.ensure_epoch(epoch)?;
        if playback.epoch != epoch {
            *playback = Playback {
                epoch,
                ..Playback::default()
            };
        }

        let Some(action) = playback.action(&key, state, policy) else {
            return Ok(ScrobbleOutcome::Skipped);
        };

        if service == TrackerService::Simkl
            && let Some(next) = playback.next_simkl_request
        {
            sleep_until(next).await;
        }

        self.client.ensure_epoch(epoch)?;

        let payload = scrobble_body(service, target, progress);

        if state == PlaybackState::Seek && service == TrackerService::Trakt {
            self.send_scrobble("pause", payload.clone(), false).await?;
            self.client.ensure_epoch(epoch)?;
        }

        let stop = state == PlaybackState::Stop;

        if service == TrackerService::Simkl {
            playback.next_simkl_request = Some(Instant::now() + policy.resend_throttle);
        }

        let result = self.send_scrobble(action, payload, stop).await;

        if service == TrackerService::Simkl {
            playback.next_simkl_request = Some(Instant::now() + policy.resend_throttle);
        }
        if result.is_ok() || stop {
            playback.record(key, state);
        }
        result?;

        Ok(ScrobbleOutcome::Sent {
            watched: stop && progress >= 80.0,
        })
    }

    async fn send_scrobble(
        &self,
        action: &str,
        body: Value,
        stop: bool,
    ) -> Result<(), TrackerError> {
        let response = self
            .client
            .request(
                "POST",
                &format!("scrobble/{action}"),
                &[],
                RequestBody::Json(body),
            )
            .await?;

        match (self.client.service(), response.status, stop) {
            (TrackerService::Trakt, 409, _) | (TrackerService::Simkl, 409, true) => Ok(()),
            _ => {
                check_status(response)?;

                Ok(())
            }
        }
    }
}

impl EpisodeHistoryTracker for HistoryTracker {
    fn history_row_identity(&self, target: &MediaTarget) -> Option<String> {
        history_identity(self.client.service(), target)
    }

    fn write_history<'a>(
        &'a self,
        entries: &'a [HistoryEntry],
        watched: bool,
    ) -> BoxFuture<'a, Result<(), TrackerError>> {
        Box::pin(async move {
            let service = self.client.service();
            let Some(payload) = history_body(service, entries, watched)? else {
                return Ok(());
            };
            let route = match (service, watched) {
                (TrackerService::Mdblist, true) => "sync/watched",
                (TrackerService::Mdblist, false) => "sync/watched/remove",
                (_, true) => "sync/history",
                (_, false) => "sync/history/remove",
            };

            let response = self
                .client
                .request("POST", route, &[], RequestBody::Json(payload))
                .await?;

            check_status(response)?;

            Ok(())
        })
    }
}

impl RealtimeScrobbleTracker for HistoryTracker {
    fn scrobble_policy(&self) -> ScrobblePolicy {
        if self.client.service() == TrackerService::Simkl {
            ScrobblePolicy {
                resend_throttle: Duration::from_secs(20),
                seek_throttle: None,
            }
        } else {
            ScrobblePolicy {
                resend_throttle: Duration::from_secs(30),
                seek_throttle: Some(Duration::from_secs(5)),
            }
        }
    }

    fn scrobble<'a>(
        &'a self,
        target: &'a MediaTarget,
        state: PlaybackState,
        progress: f64,
    ) -> BoxFuture<'a, Result<ScrobbleOutcome, TrackerError>> {
        Box::pin(self.report(target, state, progress))
    }

    fn reconcile_watched_after_stop<'a>(
        &'a self,
        entry: &'a HistoryEntry,
        outcome: ScrobbleOutcome,
    ) -> BoxFuture<'a, Result<(), TrackerError>> {
        Box::pin(async move {
            if outcome == (ScrobbleOutcome::Sent { watched: true }) {
                return Ok(());
            }

            self.write_history(std::slice::from_ref(entry), true).await
        })
    }
}

impl Playback {
    fn action(
        &self,
        key: &str,
        state: PlaybackState,
        policy: ScrobblePolicy,
    ) -> Option<&'static str> {
        let item = self.items.get(key);

        if item.is_some_and(|item| {
            item.state == Some(state)
                && state != PlaybackState::Seek
                && item
                    .last_report
                    .is_some_and(|last| last.elapsed() < policy.resend_throttle)
        }) {
            return None;
        }

        match state {
            PlaybackState::Start => Some("start"),
            PlaybackState::Pause if item.is_some() => Some("pause"),
            PlaybackState::Stop if item.is_some() => Some("stop"),
            PlaybackState::Seek => {
                let item = item?;
                let window = policy.seek_throttle?;

                (item.state == Some(PlaybackState::Start)
                    && item.last_seek.is_none_or(|last| last.elapsed() >= window))
                .then_some("start")
            }
            _ => None,
        }
    }

    fn record(&mut self, key: String, state: PlaybackState) {
        if state == PlaybackState::Stop {
            self.items.remove(&key);
            return;
        }

        let item = self.items.entry(key).or_default();
        let now = Instant::now();

        if state == PlaybackState::Seek {
            item.last_seek = Some(now);
        } else {
            item.state = Some(state);
            item.last_report = Some(now);
        }
    }
}

pub(crate) fn history_identity(service: TrackerService, target: &MediaTarget) -> Option<String> {
    let ids = history_ids(service, &target.ids);
    let primary = ["imdb", "tmdb", "tvdb", "trakt", "simkl"]
        .into_iter()
        .find_map(|name| ids.get(name).map(|id| format!("{name}={id}")))?;

    Some(match target.coordinates {
        None => format!("movie/{primary}"),
        Some((season, episode)) => format!("episode/{primary}/{season}/{episode}"),
    })
}

fn history_ids(service: TrackerService, target: &MediaIds) -> Map<String, Value> {
    let mut ids = Map::new();

    if let Some(imdb) = &target.imdb {
        ids.insert("imdb".to_owned(), json!(imdb));
    }
    if let Some(tmdb) = target.tmdb {
        ids.insert("tmdb".to_owned(), json!(tmdb.id));
    }
    if let Some(tvdb) = target.tvdb.filter(|_| service != TrackerService::Mdblist) {
        ids.insert("tvdb".to_owned(), json!(tvdb));
    }
    if let Some(trakt) = target.trakt.filter(|_| service == TrackerService::Trakt) {
        ids.insert("trakt".to_owned(), json!(trakt));
    }
    if let Some(simkl) = target.simkl.filter(|_| service == TrackerService::Simkl) {
        ids.insert("simkl".to_owned(), json!(simkl));
    }

    ids
}

type ShowsByIds = IndexMap<String, (Map<String, Value>, IndexMap<u32, IndexMap<u32, Value>>)>;

fn history_body(
    service: TrackerService,
    entries: &[HistoryEntry],
    watched: bool,
) -> Result<Option<Value>, TrackerError> {
    let mut movies = IndexMap::new();
    let mut shows = ShowsByIds::new();

    for entry in entries {
        let ids = history_ids(service, &entry.target.ids);

        if ids.is_empty() {
            continue;
        }

        let timestamp = entry
            .watched_at
            .filter(|_| watched)
            .map(rfc3339)
            .transpose()?;
        let key = Value::Object(ids.clone()).to_string();

        match entry.target.coordinates {
            None => {
                let item = with_timestamp(json!({ "ids": ids }), timestamp);

                movies.entry(key).or_insert(item);
            }
            Some((season, number)) => {
                let item = with_timestamp(json!({ "number": number }), timestamp);
                let (_, seasons) = shows.entry(key).or_insert_with(|| (ids, IndexMap::new()));

                seasons
                    .entry(season)
                    .or_default()
                    .entry(number)
                    .or_insert(item);
            }
        }
    }

    let mut body = Map::new();

    if !movies.is_empty() {
        body.insert(
            "movies".to_owned(),
            Value::Array(movies.into_values().collect()),
        );
    }
    if !shows.is_empty() {
        let shows = shows.into_values().map(|(ids, seasons)| {
            let seasons: Vec<_> = seasons.into_iter().map(|(number, episodes)| {
                json!({ "number": number, "episodes": episodes.into_values().collect::<Vec<_>>() })
            }).collect();

            json!({ "ids": ids, "seasons": seasons })
        });

        body.insert("shows".to_owned(), Value::Array(shows.collect()));
    }

    Ok((!body.is_empty()).then_some(Value::Object(body)))
}

fn with_timestamp(mut item: Value, watched_at: Option<String>) -> Value {
    if let Some(watched_at) = watched_at {
        item["watched_at"] = json!(watched_at);
    }

    item
}

fn rfc3339(stamp: Timestamp) -> Result<String, TrackerError> {
    let nanos = i128::from(stamp.unix_millis()) * 1_000_000;
    let date =
        OffsetDateTime::from_unix_timestamp_nanos(nanos).map_err(TrackerError::WatchedTimestamp)?;

    date.format(&Rfc3339).map_err(TrackerError::WatchedFormat)
}

fn scrobble_body(service: TrackerService, target: &MediaTarget, progress: f64) -> Value {
    let ids = history_ids(service, &target.ids);

    match target.coordinates {
        None => json!({ "movie": { "ids": ids }, "progress": progress }),
        Some((season, number)) if service == TrackerService::Mdblist => json!({
            "show": { "ids": ids, "season": { "number": season, "episode": { "number": number } } },
            "progress": progress,
        }),
        Some((season, number)) => json!({
            "show": { "ids": ids },
            "episode": { "season": season, "number": number },
            "progress": progress,
        }),
    }
}
