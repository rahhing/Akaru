mod catalog;

use std::{collections::BTreeSet, time::Duration};

use akaru_types::Timestamp;
use time::{Month, OffsetDateTime};

use self::catalog::Title;
use crate::{CachedFeed, CalendarError, FeedCache, TimeRange};

const POPULAR_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const SHOW_LIMIT: usize = 30;
const MOVIE_LIMIT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopularKind {
    Show,
    Movie,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PopularRelease {
    pub imdb_id: String,
    pub title: String,
    pub kind: PopularKind,
    pub season: Option<u32>,
    pub first_episode: Option<u32>,
    pub last_episode: Option<u32>,
    pub episode_title: Option<String>,
    pub air_time: Timestamp,
    pub day_only: bool,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub still: Option<String>,
    pub rating: Option<f32>,
    pub rank: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PopularSchedule {
    pub releases: Vec<PopularRelease>,
    pub updated: Option<Timestamp>,
    pub from_cache: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopularEndpoints {
    pub catalog_url: String,
}

impl Default for PopularEndpoints {
    fn default() -> Self {
        Self {
            catalog_url: "https://v3-cinemeta.strem.io/catalog".to_owned(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Series,
    Year(i32),
    Upcoming,
}

impl PopularEndpoints {
    fn url(&self, list: List) -> String {
        let base = self.catalog_url.trim_end_matches('/');

        match list {
            List::Series => format!("{base}/series/top.json"),
            List::Year(year) => format!("{base}/movie/year/genre={year}.json"),
            List::Upcoming => format!("{base}/movie/top.json"),
        }
    }
}

fn day(timestamp: Timestamp) -> i64 {
    timestamp.unix_millis().div_euclid(86_400_000)
}

fn lists(range: TimeRange, today: i64) -> [Option<List>; 4] {
    let date = |millis: i64| OffsetDateTime::from_unix_timestamp(millis.div_euclid(1000));
    let (Ok(start), Ok(end)) = (
        date(range.start.unix_millis()),
        date(range.end.unix_millis().saturating_sub(1)),
    ) else {
        return [None; 4];
    };

    if range.start >= range.end {
        return [None; 4];
    }

    let year = start.year();
    let next = end.year() > year || end.month() == Month::December;

    [
        Some(List::Series),
        Some(List::Year(year)),
        next.then_some(List::Year(year + 1)),
        (end.unix_timestamp().div_euclid(86400) > today).then_some(List::Upcoming),
    ]
}

pub struct PopularSource {
    cache: FeedCache,
    endpoints: PopularEndpoints,
    online: bool,
}

impl PopularSource {
    pub fn new(cache: FeedCache, endpoints: PopularEndpoints, online: bool) -> Self {
        Self {
            cache: cache.with_ttl(POPULAR_TTL),
            endpoints,
            online,
        }
    }

    pub fn cached(&self, range: TimeRange) -> Result<PopularSchedule, CalendarError> {
        let today = day(Timestamp::now());
        let feeds = lists(range, today).into_iter().flatten().map(|list| {
            let feed = self.cache.read_feed(&self.endpoints.url(list))?;

            Ok(feed.map(|feed| (list, feed, true)))
        });

        schedule(feeds, range, today)
    }

    pub async fn fetch(
        &self,
        range: TimeRange,
        _force: bool,
    ) -> Result<PopularSchedule, CalendarError> {
        if !self.online {
            return self.cached(range);
        }

        let today = day(Timestamp::now());
        let [series, movies, next, upcoming] = lists(range, today);
        let fetch = |list: Option<List>| async move {
            let Some(list) = list else {
                return Ok(None);
            };
            let url = self.endpoints.url(list);

            let (feed, cached) = self
                .cache
                .fetch_reduced(&url, |body| catalog::reduce(body, list, today))
                .await?;

            Ok(Some((list, feed, cached)))
        };

        let (series, movies, next, upcoming) =
            tokio::join!(fetch(series), fetch(movies), fetch(next), fetch(upcoming));

        schedule([series, movies, next, upcoming], range, today)
    }
}

fn schedule(
    feeds: impl IntoIterator<Item = Result<Option<(List, CachedFeed, bool)>, CalendarError>>,
    range: TimeRange,
    today: i64,
) -> Result<PopularSchedule, CalendarError> {
    let mut titles = Vec::new();
    let mut error = None;
    let mut result = PopularSchedule {
        from_cache: true,
        ..Default::default()
    };

    for feed in feeds {
        let (list, feed, cached) = match feed {
            Ok(Some(feed)) => feed,
            Ok(None) => continue,
            Err(failure) => {
                error.get_or_insert(failure);
                continue;
            }
        };
        let mut batch: Vec<Title> =
            serde_json::from_slice(&feed.body).map_err(CalendarError::PopularCache)?;

        batch.retain_mut(|title| {
            if let Some(date) = title.movie_date {
                return range.contains(date) && (list != List::Upcoming || day(date) > today);
            }

            title
                .episodes
                .retain(|episode| range.contains(episode.air_time));
            !title.episodes.is_empty()
        });
        titles.append(&mut batch);
        result.updated = result.updated.max(Some(feed.fetched_at));
        result.from_cache &= cached;
    }

    if result.updated.is_none()
        && let Some(error) = error
    {
        return Err(error);
    }

    let score = |title: &Title| title.popularity.unwrap_or(f64::NEG_INFINITY);

    titles.sort_by(|a, b| score(b).total_cmp(&score(a)));

    let mut seen = BTreeSet::new();
    let mut movies = MOVIE_LIMIT;
    let mut shows = SHOW_LIMIT;

    for title in titles {
        let remaining = if title.movie_date.is_some() {
            &mut movies
        } else {
            &mut shows
        };

        if *remaining == 0 || !seen.insert(title.id.clone()) {
            continue;
        }

        *remaining -= 1;
        title.add_releases(seen.len() as u16, &mut result.releases);
    }

    result
        .releases
        .sort_by_key(|release| (release.air_time, release.rank));
    Ok(result)
}

impl Title {
    fn add_releases(mut self, rank: u16, releases: &mut Vec<PopularRelease>) {
        let release = |kind, air_time| PopularRelease {
            imdb_id: self.id.clone(),
            title: self.name.clone(),
            kind,
            season: None,
            first_episode: None,
            last_episode: None,
            episode_title: None,
            air_time,
            day_only: kind == PopularKind::Movie,
            poster: self.poster.clone(),
            backdrop: self.backdrop.clone(),
            still: None,
            rating: self.rating,
            rank,
        };

        if let Some(date) = self.movie_date {
            releases.push(release(PopularKind::Movie, date));
            return;
        }

        let group = |episode: &catalog::Episode| (day(episode.air_time), episode.season);

        self.episodes
            .sort_by_key(|episode| (group(episode), episode.number));

        for episodes in self.episodes.chunk_by(|a, b| group(a) == group(b)) {
            let first = &episodes[0];
            let last = &episodes[episodes.len() - 1];
            let air_time = episodes
                .iter()
                .map(|episode| episode.air_time)
                .min()
                .unwrap();

            releases.push(PopularRelease {
                season: Some(first.season),
                first_episode: Some(first.number),
                last_episode: Some(last.number),
                episode_title: if first.number == last.number {
                    first.name.clone()
                } else {
                    None
                },
                still: episodes.iter().find_map(|episode| episode.still.clone()),
                ..release(PopularKind::Show, air_time)
            });
        }
    }
}
