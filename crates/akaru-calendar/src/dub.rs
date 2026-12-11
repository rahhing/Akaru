use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
};

use akaru_types::{AniListId, ArtworkSet, MalId, Timestamp, TitleKey};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    CachedFeed, CalendarEntry, CalendarError, CalendarQuery, CalendarSource, CalendarSourceKind,
    FeedCache, ReleaseFlags, ReleaseKind, SourceOutcome, TrackedTitle,
};

pub const DUB_SCHEDULE_URL: &str = "https://raw.githubusercontent.com/RockinChaos/AniSchedule/refs/heads/master/raw/v2/dub-schedule.json";
pub const DUB_FEED_URL: &str = "https://raw.githubusercontent.com/RockinChaos/AniSchedule/refs/heads/master/raw/dub-episode-feed.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DubEndpoints {
    pub schedule_url: String,
    pub feed_url: String,
}

impl Default for DubEndpoints {
    fn default() -> Self {
        Self {
            schedule_url: DUB_SCHEDULE_URL.to_owned(),
            feed_url: DUB_FEED_URL.to_owned(),
        }
    }
}

pub struct RockinChaosDubSource {
    cache: FeedCache,
    endpoints: DubEndpoints,
    online: bool,
}

impl RockinChaosDubSource {
    pub fn new(cache: FeedCache, endpoints: DubEndpoints, online: bool) -> Self {
        Self {
            cache,
            endpoints,
            online,
        }
    }
}

impl CalendarSource for RockinChaosDubSource {
    fn kind(&self) -> CalendarSourceKind {
        CalendarSourceKind::RockinChaosDub
    }

    fn cached(&self, query: &CalendarQuery) -> Result<Option<SourceOutcome>, CalendarError> {
        let schedule = self.cache.read_feed(&self.endpoints.schedule_url)?;
        let feed = self.cache.read_feed(&self.endpoints.feed_url)?;

        if schedule.is_none() && feed.is_none() {
            return Ok(None);
        }

        Ok(Some(dub_outcome(schedule, feed, query, true)?))
    }

    fn fetch<'a>(
        &'a self,
        query: &'a CalendarQuery,
    ) -> Pin<Box<dyn Future<Output = Result<SourceOutcome, CalendarError>> + Send + 'a>> {
        Box::pin(async move {
            if query.tracked.is_empty() {
                return Ok(SourceOutcome::default());
            }

            if !self.online {
                return Ok(self.cached(query)?.unwrap_or_default());
            }

            let (schedule, feed) = tokio::join!(
                self.cache
                    .fetch_feed::<Vec<ScheduleMediaWire>>(&self.endpoints.schedule_url),
                self.cache
                    .fetch_feed::<Vec<FeedItemWire>>(&self.endpoints.feed_url),
            );

            let from_cache = [schedule.as_ref(), feed.as_ref()]
                .into_iter()
                .all(|result| result.is_err() || result.is_ok_and(|(_, cached)| *cached));

            let (schedule, feed) = match (schedule, feed) {
                (Err(error), Err(_)) => return Err(error),
                (schedule, feed) => (
                    schedule.ok().map(|(data, _)| data),
                    feed.ok().map(|(data, _)| data),
                ),
            };

            dub_outcome(schedule, feed, query, from_cache)
        })
    }
}

fn dub_outcome(
    schedule: Option<CachedFeed>,
    feed: Option<CachedFeed>,
    query: &CalendarQuery,
    from_cache: bool,
) -> Result<SourceOutcome, CalendarError> {
    if query.tracked.is_empty() {
        return Ok(SourceOutcome::default());
    }

    let schedule_bytes = schedule.as_ref().map_or(&b"[]"[..], |item| &item.body);
    let feed_bytes = feed.as_ref().map_or(&b"[]"[..], |item| &item.body);

    let (mut entries, delayed_indefinitely) =
        parse_dub_feeds(schedule_bytes, feed_bytes, &query.tracked)?;
    let last_updated = schedule
        .into_iter()
        .chain(feed)
        .map(|data| data.fetched_at)
        .max();

    entries.retain(|entry| query.contains(entry.air_time));

    Ok(SourceOutcome {
        entries,
        last_updated,
        delayed_indefinitely,
        from_cache,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleMediaWire {
    #[serde(default)]
    id: u32,
    id_mal: Option<u32>,
    title: Option<ScheduleTitleWire>,
    format: Option<String>,
    episodes: Option<u32>,
    cover_image: Option<ScheduleCoverWire>,
    banner_image: Option<String>,
    airing_schedule: Option<ScheduleNodesWire>,
}

#[derive(Debug, Deserialize)]
struct ScheduleTitleWire {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleCoverWire {
    extra_large: Option<String>,
    large: Option<String>,
    medium: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ScheduleNodesWire {
    #[serde(default)]
    nodes: Vec<ScheduleNodeWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleNodeWire {
    episode: Option<u32>,
    airing_at: Option<i64>,
    #[serde(default)]
    delayed: bool,
    #[serde(default)]
    delayed_indefinitely: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedItemWire {
    #[serde(default)]
    id: u32,
    id_mal: Option<u32>,
    format: Option<String>,
    episode: Option<FeedEpisodeWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedEpisodeWire {
    aired: Option<u32>,
    aired_at: Option<String>,
}

struct MediaMeta {
    title_key: Option<TitleKey>,
    anilist_id: Option<AniListId>,
    mal_id: Option<MalId>,
    title: String,
    artwork: ArtworkSet,
    total_episodes: Option<u32>,
    is_movie: bool,
}

pub fn parse_dub_feeds(
    schedule_json: &[u8],
    feed_json: &[u8],
    tracked: &[TrackedTitle],
) -> Result<(Vec<CalendarEntry>, usize), CalendarError> {
    let schedule: Vec<ScheduleMediaWire> =
        serde_json::from_slice(schedule_json).map_err(CalendarError::DubScheduleJson)?;
    let feed: Vec<FeedItemWire> =
        serde_json::from_slice(feed_json).map_err(CalendarError::DubEpisodesJson)?;

    let tracked_by_anilist: BTreeMap<u32, &TrackedTitle> = tracked
        .iter()
        .filter_map(|item| item.anilist_id.map(|id| (id.get(), item)))
        .collect();
    let tracked_by_mal: BTreeMap<u32, &TrackedTitle> = tracked
        .iter()
        .filter(|item| item.anilist_id.is_none())
        .filter_map(|item| item.mal_id.map(|id| (id.get(), item)))
        .collect();
    let schedule_by_id: BTreeMap<u32, &ScheduleMediaWire> =
        schedule.iter().map(|item| (item.id, item)).collect();

    let filter_tracked = !tracked.is_empty();
    let mut delayed_indefinitely = 0usize;
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();

    for item in &feed {
        if item.id == 0 {
            continue;
        }

        let Some(episode) = &item.episode else {
            continue;
        };
        let (Some(episode_number), Some(aired_at)) = (episode.aired, &episode.aired_at) else {
            continue;
        };
        let Some(air_time) = parse_iso_timestamp(aired_at) else {
            continue;
        };
        let tracked_match =
            match_tracked(item.id, item.id_mal, &tracked_by_anilist, &tracked_by_mal);

        if filter_tracked && tracked_match.is_none() {
            continue;
        }
        if episode_number == 0 || !seen.insert((item.id, episode_number)) {
            continue;
        }

        let meta = resolve_meta(
            item.id,
            item.id_mal,
            item.format.as_deref(),
            schedule_by_id.get(&item.id).copied(),
            tracked_match,
        );

        entries.push(build_entry(meta, episode_number, air_time, false));
    }

    for media in &schedule {
        if media.id == 0 {
            continue;
        }

        let tracked_match =
            match_tracked(media.id, media.id_mal, &tracked_by_anilist, &tracked_by_mal);

        if filter_tracked && tracked_match.is_none() {
            continue;
        }

        let Some(nodes) = &media.airing_schedule else {
            continue;
        };

        for node in &nodes.nodes {
            if node.delayed_indefinitely {
                delayed_indefinitely += 1;
                continue;
            }

            let (Some(episode_number), Some(airing_at)) = (node.episode, node.airing_at) else {
                continue;
            };

            if episode_number == 0 || airing_at <= 0 || !seen.insert((media.id, episode_number)) {
                continue;
            }

            let air_time = Timestamp::from_unix_millis(airing_at.saturating_mul(1000));
            let meta = resolve_meta(
                media.id,
                media.id_mal,
                media.format.as_deref(),
                Some(media),
                tracked_match,
            );

            entries.push(build_entry(meta, episode_number, air_time, node.delayed));
        }
    }

    Ok((entries, delayed_indefinitely))
}

fn match_tracked<'a>(
    id: u32,
    id_mal: Option<u32>,
    by_anilist: &BTreeMap<u32, &'a TrackedTitle>,
    by_mal: &BTreeMap<u32, &'a TrackedTitle>,
) -> Option<&'a TrackedTitle> {
    by_anilist
        .get(&id)
        .copied()
        .or_else(|| id_mal.and_then(|mal| by_mal.get(&mal).copied()))
}

fn resolve_meta(
    id: u32,
    id_mal: Option<u32>,
    format: Option<&str>,
    schedule: Option<&ScheduleMediaWire>,
    tracked: Option<&TrackedTitle>,
) -> MediaMeta {
    let anilist_id = tracked
        .and_then(|item| item.anilist_id)
        .or_else(|| (id > 0).then(|| AniListId::new(id)));
    let mal_id = tracked
        .and_then(|item| item.mal_id)
        .or_else(|| id_mal.filter(|value| *value > 0).map(MalId::new));
    let title_key = tracked
        .map(|item| item.title_key.clone())
        .or_else(|| anilist_id.map(TitleKey::AniList));
    let title = tracked
        .and_then(|item| item.title.clone())
        .or_else(|| schedule.and_then(schedule_title))
        .unwrap_or_else(|| format!("AniList #{id}"));
    let schedule_poster = schedule
        .and_then(|item| item.cover_image.as_ref())
        .and_then(|cover| {
            cover
                .extra_large
                .clone()
                .or_else(|| cover.large.clone())
                .or_else(|| cover.medium.clone())
        });
    let schedule_backdrop = schedule.and_then(|item| item.banner_image.clone());

    let artwork = ArtworkSet {
        poster: tracked
            .and_then(|item| item.artwork.poster.clone())
            .or(schedule_poster),
        backdrop: tracked
            .and_then(|item| item.artwork.backdrop.clone())
            .or(schedule_backdrop),
        logo: tracked.and_then(|item| item.artwork.logo.clone()),
    };
    let total_episodes = tracked
        .and_then(|item| item.episode_count)
        .or_else(|| schedule.and_then(|item| item.episodes));
    let is_movie = tracked.is_some_and(|item| item.is_movie)
        || format
            .or_else(|| schedule.and_then(|item| item.format.as_deref()))
            .is_some_and(|kind| kind == "MOVIE");

    MediaMeta {
        title_key,
        anilist_id,
        mal_id,
        title,
        artwork,
        total_episodes,
        is_movie,
    }
}

fn build_entry(
    meta: MediaMeta,
    episode_number: u32,
    air_time: Timestamp,
    delayed: bool,
) -> CalendarEntry {
    let finale = meta
        .total_episodes
        .is_some_and(|total| total > 0 && episode_number == total);
    let premiere = !meta.is_movie && episode_number == 1;

    CalendarEntry {
        title_key: meta.title_key,
        anilist_id: meta.anilist_id,
        mal_id: meta.mal_id,
        title: meta.title,
        episode_number,
        total_episodes: meta.total_episodes,
        air_time,
        release_kind: ReleaseKind::Dub,
        flags: ReleaseFlags { premiere, finale },
        delayed,
        artwork: meta.artwork,
        source: CalendarSourceKind::RockinChaosDub,
        is_movie: meta.is_movie,
    }
}

fn schedule_title(media: &ScheduleMediaWire) -> Option<String> {
    let title = media.title.as_ref()?;

    title
        .english
        .clone()
        .or_else(|| title.romaji.clone())
        .or_else(|| title.native.clone())
}

fn parse_iso_timestamp(value: &str) -> Option<Timestamp> {
    let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    let millis = i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000).ok()?;

    Some(Timestamp::from_unix_millis(millis))
}
