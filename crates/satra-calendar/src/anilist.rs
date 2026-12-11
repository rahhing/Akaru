use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use satra_anilist::{AiringEpisode, AiringFilter, AniList, MediaFormat, Page};
use satra_types::{AniListId, ArtworkSet, Timestamp};

use crate::{
    CalendarEntry, CalendarError, CalendarQuery, CalendarSource, CalendarSourceKind, FeedCache,
    ReleaseFlags, ReleaseKind, SourceOutcome, TimeRange, TrackedTitle, cache::CachedEntries,
};

const ANILIST_CHUNK_SIZE: usize = 50;
const ANILIST_PAGE_SIZE: u8 = 50;

pub struct AniListAiringSource {
    anilist: Arc<AniList>,
    cache: FeedCache,
    cache_key: String,
    online: bool,
}

impl AniListAiringSource {
    pub fn new(
        anilist: Arc<AniList>,
        cache: FeedCache,
        cache_key: impl Into<String>,
        online: bool,
    ) -> Self {
        Self {
            anilist,
            cache,
            cache_key: cache_key.into(),
            online,
        }
    }

    async fn fetch_window(
        &self,
        range: Option<TimeRange>,
        tracked: &BTreeMap<AniListId, &TrackedTitle>,
    ) -> Result<CachedEntries, CalendarError> {
        let now = Timestamp::now();
        let ids: Vec<_> = tracked.keys().copied().collect();
        let after = range.map(|range| {
            let first_second = range.start.unix_millis().div_euclid(1000);

            Timestamp::from_unix_millis((first_second - 1) * 1000)
        });
        let before = range.map(|range| {
            let last_millis = range.end.unix_millis();

            Timestamp::from_unix_millis(
                last_millis.div_euclid(1000) * 1000
                    + if last_millis.rem_euclid(1000) == 0 {
                        0
                    } else {
                        1000
                    },
            )
        });
        let mut entries = Vec::new();

        for chunk in ids.chunks(ANILIST_CHUNK_SIZE) {
            for number in 1..=u16::MAX {
                let filter = AiringFilter {
                    media_ids: Some(chunk.to_vec()),
                    after,
                    before,
                    upcoming_only: false,
                    newest_first: false,
                };
                let page = self
                    .anilist
                    .airing(
                        filter,
                        Page {
                            number,
                            size: ANILIST_PAGE_SIZE,
                        },
                    )
                    .await?;

                entries.extend(page.airing_schedules.iter().filter_map(|airing| {
                    let title = tracked.get(&airing.media_id())?;

                    map_airing_episode(airing, title)
                }));

                if !page
                    .page_info
                    .and_then(|info| info.has_next_page)
                    .unwrap_or_default()
                {
                    break;
                }
            }
        }

        Ok(CachedEntries {
            fetched_at: now,
            range,
            tracked: ids,
            entries,
        })
    }
}

impl CalendarSource for AniListAiringSource {
    fn kind(&self) -> CalendarSourceKind {
        CalendarSourceKind::AniListAiring
    }

    fn cached(&self, query: &CalendarQuery) -> Result<Option<SourceOutcome>, CalendarError> {
        let cached = self.cache.read_entries(&self.cache_key)?;

        if cached.0.is_empty() {
            return Ok(None);
        }

        let mut outcome = SourceOutcome {
            from_cache: true,
            ..SourceOutcome::default()
        };

        for range in requested_windows(query) {
            merge_cached(&mut outcome, &cached.0, query, range);
        }

        Ok(Some(outcome))
    }

    fn fetch<'a>(
        &'a self,
        query: &'a CalendarQuery,
    ) -> Pin<Box<dyn Future<Output = Result<SourceOutcome, CalendarError>> + Send + 'a>> {
        Box::pin(async move {
            if !self.online {
                return Ok(self.cached(query)?.unwrap_or_default());
            }

            let tracked: BTreeMap<_, _> = query
                .tracked
                .iter()
                .filter_map(|title| title.anilist_id.map(|id| (id, title)))
                .collect();

            if tracked.is_empty() {
                return Ok(SourceOutcome::default());
            }

            let now = Timestamp::now();
            let cached = self.cache.read_entries(&self.cache_key)?;
            let mut outcome = SourceOutcome {
                from_cache: true,
                ..SourceOutcome::default()
            };

            for range in requested_windows(query) {
                let fresh = cached.0.iter().find(|stored| {
                    covers(stored.range, range)
                        && stored.tracked.iter().copied().eq(tracked.keys().copied())
                        && self.cache.is_fresh(stored.fetched_at, now)
                });

                if !query.force_refresh
                    && let Some(fresh) = fresh
                {
                    merge_window(&mut outcome, fresh, query, range);
                    continue;
                }

                match self.fetch_window(range, &tracked).await {
                    Ok(window) => {
                        merge_window(&mut outcome, &window, query, range);
                        self.cache.write_entries(&self.cache_key, window)?;
                        outcome.from_cache = false;
                    }
                    Err(error) => {
                        if cached.0.is_empty() && outcome.last_updated.is_none() {
                            return Err(error);
                        }

                        merge_cached(&mut outcome, &cached.0, query, range);
                    }
                }
            }

            Ok(outcome)
        })
    }
}

fn requested_windows(query: &CalendarQuery) -> impl Iterator<Item = Option<TimeRange>> + '_ {
    query
        .ranges
        .iter()
        .copied()
        .map(Some)
        .chain(query.ranges.is_empty().then_some(None))
}

fn covers(stored: Option<TimeRange>, requested: Option<TimeRange>) -> bool {
    match (stored, requested) {
        (None, _) => true,
        (Some(stored), Some(requested)) => {
            stored.start <= requested.start && stored.end >= requested.end
        }
        (Some(_), None) => false,
    }
}

fn merge_window(
    outcome: &mut SourceOutcome,
    window: &CachedEntries,
    query: &CalendarQuery,
    range: Option<TimeRange>,
) {
    outcome.last_updated = outcome.last_updated.max(Some(window.fetched_at));
    outcome.entries.extend(
        window
            .entries
            .iter()
            .filter(|entry| {
                range.is_none_or(|range| range.contains(entry.air_time))
                    && query
                        .tracked
                        .iter()
                        .any(|title| title.anilist_id == entry.anilist_id)
            })
            .cloned(),
    );
}

fn merge_cached(
    outcome: &mut SourceOutcome,
    windows: &[CachedEntries],
    query: &CalendarQuery,
    range: Option<TimeRange>,
) {
    for (index, window) in windows.iter().enumerate() {
        let start = outcome.entries.len();

        merge_window(outcome, window, query, range);

        let mut candidates = outcome.entries.split_off(start);

        candidates.retain(|entry| {
            !windows[..index].iter().any(|newer| {
                newer
                    .range
                    .is_none_or(|range| range.contains(entry.air_time))
                    && entry
                        .anilist_id
                        .is_some_and(|id| newer.tracked.contains(&id))
            })
        });
        outcome.entries.append(&mut candidates);
    }
}

fn map_airing_episode(schedule: &AiringEpisode, tracked: &TrackedTitle) -> Option<CalendarEntry> {
    let episode_number = u32::try_from(schedule.episode).ok()?;
    let media_id = schedule.media_id();
    let tracked_item = Some(tracked);
    let media = schedule.media.as_ref();

    let title = media
        .and_then(|summary| summary.title.as_ref())
        .and_then(|names| {
            names
                .user_preferred
                .clone()
                .or_else(|| names.english.clone())
                .or_else(|| names.romaji.clone())
                .or_else(|| names.native.clone())
        })
        .or_else(|| tracked_item.and_then(|item| item.title.clone()))
        .unwrap_or_else(|| format!("AniList #{media_id}"));

    let total_episodes = media
        .and_then(|summary| summary.episodes)
        .and_then(|count| u32::try_from(count).ok())
        .filter(|count| *count > 0)
        .or_else(|| tracked_item.and_then(|item| item.episode_count));
    let is_movie = media
        .and_then(|summary| summary.format)
        .is_some_and(|format| format == MediaFormat::Movie)
        || tracked_item.is_some_and(|item| item.is_movie);
    let poster = media
        .and_then(|summary| summary.cover_image.as_ref())
        .and_then(|image| {
            image
                .extra_large
                .clone()
                .or_else(|| image.large.clone())
                .or_else(|| image.medium.clone())
        })
        .or_else(|| tracked_item.and_then(|item| item.artwork.poster.clone()));
    let backdrop = media
        .and_then(|summary| summary.banner_image.clone())
        .or_else(|| tracked_item.and_then(|item| item.artwork.backdrop.clone()));

    Some(CalendarEntry {
        title_key: Some(tracked.title_key.clone()),
        anilist_id: Some(media_id),
        mal_id: media
            .and_then(|summary| summary.mal_id())
            .or_else(|| tracked_item.and_then(|item| item.mal_id)),
        title,
        episode_number,
        total_episodes,
        air_time: schedule.airing_time(),
        release_kind: ReleaseKind::Sub,
        flags: ReleaseFlags {
            premiere: !is_movie && episode_number == 1,
            finale: total_episodes.is_some_and(|total| total > 0 && episode_number == total),
        },
        delayed: false,
        artwork: ArtworkSet {
            poster,
            backdrop,
            logo: tracked_item.and_then(|item| item.artwork.logo.clone()),
        },
        source: CalendarSourceKind::AniListAiring,
        is_movie,
    })
}
