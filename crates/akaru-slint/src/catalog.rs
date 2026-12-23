use std::{
    io::Write,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_app::{AniListRequestError, anilist_discover_document};
use akaru_net::ScopedClient;
use serde::Deserialize;

const CACHE_FILE: &str = "anilist-discover-v4.json";
const LEGACY_CACHE_FILES: [&str; 3] = [
    "anilist-discover-v3.json",
    "anilist-discover-v2.json",
    "anilist-discover.json",
];
const CACHE_LIFETIME: Duration = Duration::from_secs(6 * 60 * 60);
const STALE_LIFETIME: Duration = Duration::from_secs(30 * 86400);
const AIRED_WINDOW_SECONDS: i64 = 7 * 24 * 60 * 60;
const SCHEDULE_WINDOW_SECONDS: i64 = 14 * 24 * 60 * 60;
const QUERY: &str = r#"query Discover($since: Int, $until: Int, $season: MediaSeason, $year: Int, $pastSeason: MediaSeason, $pastYear: Int, $scheduleSince: Int, $scheduleUntil: Int) {
  trending: Page(page: 1, perPage: 24) {
    media(type: ANIME, sort: [TRENDING_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  currentSeason: Page(page: 1, perPage: 18) {
    media(type: ANIME, season: $season, seasonYear: $year, sort: [SCORE_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  pastSeason: Page(page: 1, perPage: 18) {
    media(type: ANIME, season: $pastSeason, seasonYear: $pastYear, sort: [SCORE_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  upcoming: Page(page: 1, perPage: 18) {
    media(type: ANIME, status: NOT_YET_RELEASED, sort: [TRENDING_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  movies: Page(page: 1, perPage: 18) {
    media(type: ANIME, format: MOVIE, status_in: [RELEASING, FINISHED], sort: [TRENDING_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  manga: Page(page: 1, perPage: 18) {
    media(type: MANGA, countryOfOrigin: "JP", sort: [TRENDING_DESC], isAdult: false) { ...media }
  }
  manhwa: Page(page: 1, perPage: 18) {
    media(type: MANGA, countryOfOrigin: "KR", sort: [TRENDING_DESC], isAdult: false) { ...media }
  }
  manhua: Page(page: 1, perPage: 18) {
    media(type: MANGA, countryOfOrigin: "CN", sort: [TRENDING_DESC], isAdult: false) { ...media }
  }
  airing1: Page(page: 1, perPage: 50) {
    airingSchedules(airingAt_greater: $scheduleSince, airingAt_lesser: $scheduleUntil, sort: TIME) {
      episode airingAt media { ...scheduledMedia }
    }
  }
  airing2: Page(page: 2, perPage: 50) {
    airingSchedules(airingAt_greater: $scheduleSince, airingAt_lesser: $scheduleUntil, sort: TIME) {
      episode airingAt media { ...scheduledMedia }
    }
  }
  airing3: Page(page: 3, perPage: 50) {
    airingSchedules(airingAt_greater: $scheduleSince, airingAt_lesser: $scheduleUntil, sort: TIME) {
      episode airingAt media { ...scheduledMedia }
    }
  }
  airing4: Page(page: 4, perPage: 50) {
    airingSchedules(airingAt_greater: $scheduleSince, airingAt_lesser: $scheduleUntil, sort: TIME) {
      episode airingAt media { ...scheduledMedia }
    }
  }
  aired: Page(page: 1, perPage: 24) {
    airingSchedules(airingAt_greater: $since, airingAt_lesser: $until, sort: TIME_DESC) {
      episode airingAt media { ...media }
    }
  }
}
fragment scheduledMedia on Media {
  id type countryOfOrigin format isAdult
  title { userPreferred romaji english native }
  coverImage { extraLarge large }
  bannerImage genres meanScore episodes duration status season seasonYear
  description(asHtml: false)
}
fragment media on Media {
  id
  title { userPreferred romaji english native }
  coverImage { extraLarge large }
  bannerImage genres meanScore episodes duration status format season seasonYear isAdult
  startDate { year }
  description(asHtml: false)
  nextAiringEpisode { episode airingAt }
}"#;

const SEQUEL_QUERY: &str = r#"query DiscoverSequels($ids: [Int]) {
  Page(page: 1, perPage: 24) {
    media(id_in: $ids, type: ANIME, isAdult: false) {
      id
      relations { edges { relationType(version: 2) node { ...media } } }
    }
  }
}
fragment media on Media {
  id type
  title { userPreferred romaji english native }
  coverImage { extraLarge large }
  bannerImage genres meanScore episodes duration status format season seasonYear isAdult
  description(asHtml: false)
  nextAiringEpisode { episode airingAt }
}"#;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Request(#[from] AniListRequestError),
    #[error("couldn’t read AniList’s answer. Try again")]
    Decode(#[from] serde_json::Error),
    #[error("AniList didn’t accept the request. Try again later")]
    Rejected { messages: Vec<String> },
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub trending: Vec<Title>,
    pub aired: Vec<Aired>,
    pub scheduled: Vec<Aired>,
    // A missing schedule page is not a successful empty schedule.
    pub schedule_available: bool,
    pub shelves: Vec<Shelf>,
}

#[derive(Clone, Debug)]
pub struct Shelf {
    pub kind: ShelfKind,
    pub titles: Vec<Title>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    CurrentSeason,
    PastSeason,
    Upcoming,
    Movies,
    Manga,
    Manhwa,
    Manhua,
    MissedSequels,
}

impl ShelfKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CurrentSeason => "Best this season",
            Self::PastSeason => "Best last season",
            Self::Upcoming => "Coming soon",
            Self::Movies => "Trending movies",
            Self::Manga => "Trending manga",
            Self::Manhwa => "Trending manhwa",
            Self::Manhua => "Trending manhua",
            Self::MissedSequels => "You may have missed",
        }
    }

    pub const fn manga(self) -> bool {
        matches!(self, Self::Manga | Self::Manhwa | Self::Manhua)
    }

    pub const fn filters_by_genre(self) -> bool {
        matches!(self, Self::CurrentSeason | Self::PastSeason)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Title {
    pub id: i32,
    pub title: String,
    pub alt_title: String,
    pub genres: Vec<String>,
    pub score: Option<u8>,
    pub releasing: bool,
    pub next_episode: Option<NextEpisode>,
    pub episodes: Option<u32>,
    pub duration: Option<u32>,
    pub format: Option<String>,
    pub season: Option<String>,
    pub year: Option<i32>,
    pub synopsis: String,
    pub cover: Option<String>,
    pub banner: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct NextEpisode {
    pub episode: u32,
    pub airing_at: i64,
}

#[derive(Clone, Debug)]
pub struct Aired {
    pub title: Title,
    pub episode: u32,
    pub aired_at: i64,
}

#[derive(Deserialize)]
struct Envelope {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<RemoteError>,
}

#[derive(Deserialize)]
struct RemoteError {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    trending: MediaPage,
    aired: SchedulePage,
    airing1: Option<SchedulePage>,
    airing2: Option<SchedulePage>,
    airing3: Option<SchedulePage>,
    airing4: Option<SchedulePage>,
    current_season: Option<MediaPage>,
    past_season: Option<MediaPage>,
    upcoming: Option<MediaPage>,
    movies: Option<MediaPage>,
    manga: Option<MediaPage>,
    manhwa: Option<MediaPage>,
    manhua: Option<MediaPage>,
}

#[derive(Deserialize)]
struct MediaPage {
    media: Vec<Option<Media>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchedulePage {
    airing_schedules: Vec<Option<Schedule>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Schedule {
    episode: u32,
    airing_at: i64,
    media: Option<Media>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: i32,
    #[serde(rename = "type")]
    kind: Option<String>,
    country_of_origin: Option<String>,
    title: MediaTitle,
    cover_image: Option<CoverImage>,
    banner_image: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    mean_score: Option<u8>,
    episodes: Option<u32>,
    duration: Option<u32>,
    status: Option<String>,
    format: Option<String>,
    season: Option<String>,
    season_year: Option<i32>,
    start_date: Option<FuzzyYear>,
    description: Option<String>,
    next_airing_episode: Option<NextAiring>,
    #[serde(default)]
    is_adult: bool,
}

#[derive(Deserialize)]
struct FuzzyYear {
    year: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaTitle {
    user_preferred: Option<String>,
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoverImage {
    extra_large: Option<String>,
    large: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NextAiring {
    episode: u32,
    airing_at: i64,
}

pub async fn load(
    client: &ScopedClient,
    cache: &Path,
    refresh: bool,
) -> Result<(Catalog, bool), CatalogError> {
    load_with(cache, refresh, |body| {
        anilist_discover_document(client, body)
    })
    .await
}

async fn load_with<Fut>(
    cache: &Path,
    refresh: bool,
    fetch: impl Fn(Vec<u8>) -> Fut,
) -> Result<(Catalog, bool), CatalogError>
where
    Fut: std::future::Future<Output = Result<Vec<u8>, AniListRequestError>>,
{
    let path = cache.join(CACHE_FILE);

    if !refresh && let Some(catalog) = cached(&path) {
        return Ok((catalog, false));
    }

    let now = now_seconds();
    let today = jiff::ZonedDateTime::now().date();
    let ((season, year), (past_season, past_year)) =
        season_pair(i32::from(today.year()), i32::from(today.month()));
    let body = serde_json::to_vec(&serde_json::json!({
        "query": QUERY,
        "variables": {
            "since": now - AIRED_WINDOW_SECONDS, "until": now,
            "season": season, "year": year,
            "pastSeason": past_season, "pastYear": past_year,
            "scheduleSince": now - 36 * 3600, "scheduleUntil": now + SCHEDULE_WINDOW_SECONDS,
        },
    }))?;
    let body = match fetch(body.clone()).await {
        Ok(body) => body,
        Err(error) => {
            if !refresh
                && let Some(catalog) =
                    recent_saved(&path, STALE_LIFETIME).or_else(|| legacy_saved(cache))
            {
                return Ok((catalog.stale(), true));
            }
            if !refresh && matches!(error, AniListRequestError::RateLimited { .. }) {
                // The shared gate waits for the server's deadline. Retry the initial load once.
                fetch(body).await?
            } else {
                return Err(error.into());
            }
        }
    };
    let catalog = parse(&body)?;

    // Atomically replace saved data. A full or unwritable cache must not
    // hide results we already fetched successfully.
    let _ = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(cache)?;
        let mut file = tempfile::NamedTempFile::new_in(cache)?;
        file.write_all(&body)?;
        file.persist(path)?;
        Ok(())
    })();

    Ok((catalog, false))
}

pub(crate) fn saved_schedule(directory: &Path) -> Option<Catalog> {
    cached(&directory.join(CACHE_FILE)).or_else(|| saved_stale(directory))
}

pub(crate) fn saved_stale(directory: &Path) -> Option<Catalog> {
    let path = directory.join(CACHE_FILE);
    match std::fs::metadata(&path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| modified.elapsed().ok())
    {
        Some(age) if age <= CACHE_LIFETIME => None,
        Some(age) if age <= STALE_LIFETIME => read_cache(&path),
        _ => legacy_saved(directory),
    }
    .map(Catalog::stale)
}

fn legacy_saved(directory: &Path) -> Option<Catalog> {
    LEGACY_CACHE_FILES
        .into_iter()
        .find_map(|file| recent_saved(&directory.join(file), STALE_LIFETIME))
}

pub async fn missed_sequels(
    sources: Vec<i32>,
    already_listed: std::collections::HashSet<i32>,
) -> Result<Vec<Title>, CatalogError> {
    let client = ScopedClient::new(akaru_net::ClientProfile::default())
        .map_err(AniListRequestError::from)?;
    let body = serde_json::to_vec(&serde_json::json!({
        "query": SEQUEL_QUERY,
        "variables": { "ids": sources },
    }))?;
    let payload = anilist_discover_document(&client, body).await?;
    parse_sequels(&payload, &sources, already_listed)
}

fn parse_sequels(
    body: &[u8],
    sources: &[i32],
    mut already_listed: std::collections::HashSet<i32>,
) -> Result<Vec<Title>, CatalogError> {
    #[derive(Deserialize)]
    struct Response {
        data: SequelData,
    }
    #[derive(Deserialize)]
    struct SequelData {
        #[serde(rename = "Page")]
        page: SequelPage,
    }
    #[derive(Deserialize)]
    struct SequelPage {
        media: Vec<Option<SourceTitle>>,
    }
    #[derive(Deserialize)]
    struct SourceTitle {
        id: i32,
        relations: Option<Relations>,
    }
    #[derive(Deserialize)]
    struct Relations {
        edges: Vec<Option<Relation>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Relation {
        relation_type: Option<String>,
        node: Option<Sequel>,
    }
    #[derive(Deserialize)]
    struct Sequel {
        #[serde(rename = "type")]
        kind: Option<String>,
        #[serde(flatten)]
        media: Media,
    }
    let mut found = serde_json::from_slice::<Response>(body)?
        .data
        .page
        .media
        .into_iter()
        .flatten()
        .map(|title| (title.id, title))
        .collect::<std::collections::HashMap<_, _>>();
    let mut suggestions = Vec::new();
    for id in sources {
        let Some(relations) = found.remove(id).and_then(|title| title.relations) else {
            continue;
        };
        for sequel in relations.edges.into_iter().flatten().filter_map(|edge| {
            (edge.relation_type.as_deref() == Some("SEQUEL"))
                .then_some(edge.node)
                .flatten()
        }) {
            if sequel.kind.as_deref() == Some("ANIME")
                && !sequel.media.is_adult
                && sequel.media.id > 0
                && matches!(
                    sequel.media.status.as_deref(),
                    Some("FINISHED" | "RELEASING")
                )
                && already_listed.insert(sequel.media.id)
            {
                suggestions.push(Title::from(sequel.media));
                if suggestions.len() == 10 {
                    return Ok(suggestions);
                }
            }
        }
    }
    Ok(suggestions)
}

fn read_cache(path: &Path) -> Option<Catalog> {
    parse(&std::fs::read(path).ok()?).ok()
}

pub fn parse(body: &[u8]) -> Result<Catalog, CatalogError> {
    let envelope: Envelope = serde_json::from_slice(body)?;
    let Some(data) = envelope.data else {
        return Err(CatalogError::Rejected {
            messages: envelope
                .errors
                .into_iter()
                .map(|error| error.message)
                .collect(),
        });
    };

    let trending = data
        .trending
        .media
        .into_iter()
        .flatten()
        .filter(|media| !media.is_adult)
        .map(Title::from)
        .collect();
    let aired = data
        .aired
        .airing_schedules
        .into_iter()
        .flatten()
        .filter_map(|schedule| {
            let media = schedule.media.filter(|media| !media.is_adult)?;

            Some(Aired {
                title: Title::from(media),
                episode: schedule.episode,
                aired_at: schedule.airing_at,
            })
        })
        .collect();

    let schedule_available = data.airing1.is_some() && envelope.errors.is_empty();
    let mut schedule_seen = std::collections::HashSet::new();
    let mut scheduled = [data.airing1, data.airing2, data.airing3, data.airing4]
        .into_iter()
        .flatten()
        .flat_map(|page| page.airing_schedules)
        .flatten()
        .filter_map(|row| {
            let item = row.media?;
            if item.is_adult
                || item.kind.as_deref() != Some("ANIME")
                || item.country_of_origin.as_deref() != Some("JP")
                || item.format.as_deref() == Some("TV_SHORT")
                || !schedule_seen.insert((item.id, row.episode, row.airing_at))
            {
                return None;
            }
            Some(Aired {
                title: Title::from(item),
                episode: row.episode,
                aired_at: row.airing_at,
            })
        })
        .collect::<Vec<_>>();
    scheduled.sort_by_key(|row| row.aired_at);

    let shelves = [
        (ShelfKind::CurrentSeason, data.current_season),
        (ShelfKind::PastSeason, data.past_season),
        (ShelfKind::Upcoming, data.upcoming),
        (ShelfKind::Movies, data.movies),
        (ShelfKind::Manga, data.manga),
        (ShelfKind::Manhwa, data.manhwa),
        (ShelfKind::Manhua, data.manhua),
    ]
    .into_iter()
    .filter_map(|(kind, page)| {
        let titles: Vec<_> = page?
            .media
            .into_iter()
            .flatten()
            .filter(|media| !media.is_adult)
            .map(|media| {
                let publication_year = media
                    .start_date
                    .as_ref()
                    .and_then(|date| date.year)
                    .filter(|&year| year > 0);
                let mut title = Title::from(media);
                if kind.manga() {
                    title.season = None;
                    title.year = publication_year;
                }
                title
            })
            .collect();
        (!titles.is_empty()).then_some(Shelf { kind, titles })
    })
    .collect();
    Ok(Catalog {
        trending,
        aired,
        scheduled,
        schedule_available,
        shelves,
    })
}

pub fn synthetic() -> Catalog {
    const GENRES: [&str; 8] = [
        "Action",
        "Adventure",
        "Comedy",
        "Drama",
        "Fantasy",
        "Romance",
        "Sci-Fi",
        "Slice of Life",
    ];
    const SEASONS: [&str; 4] = ["WINTER", "SPRING", "SUMMER", "FALL"];

    let now = now_seconds();
    let trending: Vec<Title> = (0..20u8)
        .map(|index| {
            let genre = usize::from(index);
            let releasing = index % 3 == 0;

            Title {
                id: 1000 + i32::from(index),
                title: format!("Placeholder title {}", index + 1),
                alt_title: format!("Synthetic entry {}", index + 1),
                genres: vec![
                    GENRES[genre % GENRES.len()].to_owned(),
                    GENRES[(genre + 3) % GENRES.len()].to_owned(),
                ],
                score: Some(55 + index * 2),
                releasing,
                next_episode: releasing.then(|| NextEpisode {
                    episode: 4 + u32::from(index % 5),
                    airing_at: now + 86_400 * (1 + i64::from(index % 6)),
                }),
                episodes: Some(if index % 2 == 0 { 12 } else { 24 }),
                duration: Some(24),
                format: Some("TV".to_owned()),
                season: Some(SEASONS[genre % SEASONS.len()].to_owned()),
                year: Some(2026),
                synopsis: "A synthetic title used when AniList cannot be reached, so the \
                           layout can be reviewed offline."
                    .to_owned(),
                cover: None,
                banner: None,
            }
        })
        .collect();

    let aired = trending
        .iter()
        .take(10)
        .enumerate()
        .map(|(index, title)| Aired {
            title: title.clone(),
            episode: 3 + index as u32,
            aired_at: now - 3_600 * (1 + index as i64 * 5),
        })
        .collect();

    let shelves = [
        ShelfKind::CurrentSeason,
        ShelfKind::PastSeason,
        ShelfKind::Upcoming,
        ShelfKind::Movies,
        ShelfKind::Manga,
        ShelfKind::Manhwa,
        ShelfKind::Manhua,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, kind)| Shelf {
        kind,
        titles: trending
            .iter()
            .skip(2 * index)
            .take(7)
            .cloned()
            .map(|mut title| {
                if kind.manga() {
                    title.id += 1000 + index as i32 * 100;
                    title.title = format!(
                        "{} · {}",
                        crate::text::format_name(kind.label().trim_start_matches("Trending ")),
                        title.title
                    );
                    title.releasing = false;
                    title.next_episode = None;
                    title.format = Some("MANGA".into());
                    title.season = None;
                }
                title
            })
            .collect(),
    })
    .collect();
    let scheduled = trending
        .iter()
        .take(15)
        .enumerate()
        .map(|(index, title)| Aired {
            title: title.clone(),
            episode: 3 + index as u32,
            aired_at: now
                + 3600
                + i64::try_from(index).unwrap_or_default() / 4 * 86400
                + (index as i64 % 4) * 1960,
        })
        .collect();
    Catalog {
        trending,
        aired,
        scheduled,
        schedule_available: true,
        shelves,
    }
}

impl Catalog {
    fn stale(mut self) -> Self {
        // Old future times remain useful; a stale, exhausted window is
        // not evidence that no further episodes are scheduled.
        self.schedule_available = false;
        self
    }

    pub(crate) fn releases_since(&self, start: i64) -> Vec<Aired> {
        let mut events = self
            .aired
            .iter()
            .filter(|row| row.aired_at >= start)
            .cloned()
            .collect::<Vec<_>>();

        events.extend(self.upcoming(start));
        events
    }

    pub(crate) fn upcoming(&self, now: i64) -> Vec<Aired> {
        let mut events = self
            .scheduled
            .iter()
            .filter(|row| row.aired_at > now)
            .cloned()
            .collect::<Vec<_>>();
        let titles = self.trending.iter().chain(
            self.shelves
                .iter()
                .filter(|s| !s.kind.manga() && s.kind != ShelfKind::MissedSequels)
                .flat_map(|s| &s.titles),
        );
        events.extend(titles.filter_map(|title| {
            let next = title.next_episode?;
            (next.airing_at > now && title.format.as_deref() != Some("TV_SHORT")).then(|| Aired {
                title: title.clone(),
                episode: next.episode,
                aired_at: next.airing_at,
            })
        }));
        events
    }
}

fn season_pair(year: i32, month: i32) -> ((&'static str, i32), (&'static str, i32)) {
    match month {
        1..=3 => (("WINTER", year), ("FALL", year - 1)),
        4..=6 => (("SPRING", year), ("WINTER", year)),
        7..=9 => (("SUMMER", year), ("SPRING", year)),
        _ => (("FALL", year), ("SUMMER", year)),
    }
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn cached(path: &Path) -> Option<Catalog> {
    recent_saved(path, CACHE_LIFETIME)
}

fn recent_saved(path: &Path, max_age: Duration) -> Option<Catalog> {
    let metadata = std::fs::metadata(path).ok()?;
    let age = metadata.modified().ok()?.elapsed().ok()?;

    if age > max_age {
        return None;
    }

    read_cache(path)
}

impl From<Media> for Title {
    fn from(media: Media) -> Self {
        let MediaTitle {
            user_preferred,
            romaji,
            english,
            native,
        } = media.title;

        let title = user_preferred
            .clone()
            .or_else(|| romaji.clone())
            .or_else(|| english.clone())
            .unwrap_or_default();
        let alt_title = [english, romaji, native]
            .into_iter()
            .flatten()
            .find(|candidate| *candidate != title)
            .unwrap_or_default();
        let cover = media
            .cover_image
            .and_then(|cover| cover.extra_large.or(cover.large));

        Self {
            id: media.id,
            title,
            alt_title,
            genres: media.genres,
            score: media.mean_score,
            releasing: media.status.as_deref() == Some("RELEASING"),
            next_episode: media.next_airing_episode.map(|next| NextEpisode {
                episode: next.episode,
                airing_at: next.airing_at,
            }),
            episodes: media.episodes,
            duration: media.duration,
            format: media.format,
            season: media.season,
            year: media.season_year,
            synopsis: media.description.unwrap_or_default(),
            cover,
            banner: media.banner_image,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_schedule_merges_public_pages_and_deduplicates_anime_airings() {
        let row = |id, episode, at, country, format, adult| {
            serde_json::json!({
                "episode": episode,"airingAt":at, "media":{
                    "id": id, "title":{"userPreferred":"Series"}, "type":"ANIME",
                    "countryOfOrigin":country,"format":format,"isAdult":adult,
                }
            })
        };
        let early = row(10, 4, 1000, "JP", "TV", false);
        let late = row(10, 5, 2000, "JP", "TV", false);
        let result = serde_json::json!({"data":{
            "trending":{"media":[]},"aired":{"airingSchedules":[]},
            "airing1":{"airingSchedules":[late.clone(), row(20,1,1000,"CN","TV",false), null]},
            "airing2":{"airingSchedules":[early, late, row(30,1,1000,"JP","TV_SHORT",false)]},
            "airing4":{"airingSchedules":[row(40,1,1000,"JP","TV",true)]},
        }});
        let catalog = parse(result.to_string().as_bytes()).unwrap();
        let episodes = catalog
            .scheduled
            .iter()
            .map(|event| (event.title.id, event.episode, event.aired_at))
            .collect::<Vec<_>>();
        assert_eq!(episodes, vec![(10, 4, 1000), (10, 5, 2000)]);
    }

    #[test]
    fn discover_seasons_roll_over_from_winter_to_previous_year() {
        assert_eq!(season_pair(2027, 1), (("WINTER", 2027), ("FALL", 2026)));
        assert_eq!(season_pair(2027, 10), (("FALL", 2027), ("SUMMER", 2027)));
    }

    #[test]
    fn discover_catalog_loads_seasonal_and_regional_shelves() {
        let page = |id| {
            serde_json::json!({"media":[
                null,
                {"id": id, "title":{"userPreferred":"Title"}},
                {"id": id+1, "title":{"userPreferred":"Adult"}, "isAdult":true}
            ]})
        };
        let response = serde_json::json!({"data": {
            "trending": page(1), "aired": {"airingSchedules":[]}, "currentSeason":page(10),
            "pastSeason":page(20), "upcoming":page(30), "movies":page(40),
            "manga":page(50), "manhwa":page(60), "manhua":page(70),
        }});
        let result = parse(response.to_string().as_bytes()).unwrap();
        assert_eq!(result.shelves.len(), 7);
        assert!(result.shelves.iter().all(|shelf| shelf.titles.len() == 1));
        assert_eq!(result.shelves[0].kind, ShelfKind::CurrentSeason);
        assert_eq!(
            result
                .shelves
                .iter()
                .filter(|shelf| shelf.kind.manga())
                .count(),
            3
        );
        assert_eq!(result.shelves[6].titles[0].id, 70);
    }

    #[test]
    fn discover_reading_shelves_use_the_publication_year_not_the_anime_season() {
        let media = |id, publication: Option<i32>| {
            serde_json::json!({
                "id": id, "title": {"userPreferred": "Title"},
                "season": "FALL", "seasonYear": 2026,
                "startDate": {"year": publication}
            })
        };
        let page = |id, year| serde_json::json!({"media": [media(id, year)]});
        let response = serde_json::json!({"data": {
            "trending": page(1, Some(1989)), "aired": {"airingSchedules":[]},
            "manga": page(50, Some(1999)),
            "manhwa": page(60, Some(2024)),
            "manhua": page(70, None),
        }});
        let result = parse(response.to_string().as_bytes()).unwrap();
        assert_eq!(result.trending[0].season.as_deref(), Some("FALL"));
        assert_eq!(result.trending[0].year, Some(2026));
        assert_eq!(
            result
                .shelves
                .iter()
                .map(|shelf| {
                    let title = &shelf.titles[0];
                    assert_eq!(title.season, None);
                    (shelf.kind, title.year)
                })
                .collect::<Vec<_>>(),
            [
                (ShelfKind::Manga, Some(1999)),
                (ShelfKind::Manhwa, Some(2024)),
                (ShelfKind::Manhua, None),
            ]
        );
    }

    #[test]
    fn discover_sequel_recommendations_only_include_released_unlisted_anime() {
        let entry = |id, kind, status, adult| {
            serde_json::json!({
                "relationType":"SEQUEL", "node":{
                    "id":id, "type":kind, "status":status, "isAdult":adult,
                    "title":{"userPreferred":"Example"}
                }
            })
        };
        let result = serde_json::json!({"data":{"Page":{"media":[
            {"id":1, "relations":{"edges":[
                entry(3, "ANIME", "FINISHED", false),
                entry(4, "ANIME", "RELEASING", false),
                entry(4, "ANIME", "RELEASING", false),
                entry(5, "MANGA", "FINISHED", false),
                entry(6, "ANIME", "NOT_YET_RELEASED", false),
                entry(7, "ANIME", "FINISHED", true),
            ]}},
        ]}}});
        let result = parse_sequels(
            result.to_string().as_bytes(),
            &[1],
            [3].into_iter().collect(),
        )
        .unwrap();
        assert_eq!(
            result.iter().map(|title| title.id).collect::<Vec<_>>(),
            vec![4]
        );
    }

    #[tokio::test]
    async fn manual_refresh_bypasses_a_fresh_cache_and_keeps_it_if_the_fetch_fails() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path();
        let document = |id| {
            serde_json::to_vec(&serde_json::json!({
                "data": {
                    "trending": { "media": [{ "id": id, "title": { "userPreferred": "Title" } }] },
                    "aired": { "airingSchedules": [] }
                }
            }))
            .unwrap()
        };
        std::fs::write(cache.join(CACHE_FILE), document(1)).unwrap();

        let startup = load_with(cache, false, |_| async {
            panic!("fresh cache should avoid a request")
        })
        .await
        .unwrap();
        assert_eq!(startup.0.trending[0].id, 1);

        let refreshed = load_with(cache, true, |_| async { Ok(document(2)) })
            .await
            .unwrap();
        assert_eq!(refreshed.0.trending[0].id, 2);

        let error = load_with(cache, true, |_| async {
            Err(AniListRequestError::Http { status: 503 })
        })
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            CatalogError::Request(AniListRequestError::Http { status: 503 })
        ));
        assert_eq!(
            read_cache(&cache.join(CACHE_FILE)).unwrap().trending[0].id,
            2
        );
    }

    #[tokio::test]
    async fn stale_discover_catalog_is_available_while_anilist_is_rate_limited() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path();
        let path = cache.join(CACHE_FILE);
        let document = br#"{"data":{"trending":{"media":[{"id":42,"title":{"userPreferred":"Saved"}}]},"aired":{"airingSchedules":[]}}}"#;
        std::fs::write(&path, document).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - CACHE_LIFETIME - Duration::from_secs(60))
            .unwrap();
        assert_eq!(saved_stale(cache).unwrap().trending[0].id, 42);
        let (result, stale) = load_with(cache, false, |_| async {
            Err(AniListRequestError::RateLimited {
                until: tokio::time::Instant::now(),
            })
        })
        .await
        .unwrap();
        assert_eq!(result.trending[0].id, 42);
        assert!(stale);
        assert_eq!(std::fs::read(path).unwrap(), document);
    }

    #[test]
    fn a_response_with_errors_and_no_data_is_rejected() {
        let body = br#"{"data":null,"errors":[{"message":"Too Many Requests."}]}"#;

        let error = parse(body).unwrap_err();

        assert!(
            matches!(error, CatalogError::Rejected { messages } if messages == ["Too Many Requests."])
        );
    }

    #[test]
    fn adult_titles_and_missing_media_are_dropped() {
        let body = br#"{"data":{
            "trending":{"media":[
                {"id":1,"title":{"userPreferred":"Kept","english":"Kept EN"},"isAdult":false,"status":"RELEASING"},
                {"id":2,"title":{"userPreferred":"Dropped"},"isAdult":true},
                null
            ]},
            "aired":{"airingSchedules":[
                {"episode":3,"airingAt":10,"media":{"id":1,"title":{"userPreferred":"Kept"}}},
                {"episode":4,"airingAt":11,"media":null}
            ]}
        }}"#;

        let catalog = parse(body).unwrap();

        assert_eq!(catalog.trending.len(), 1);
        assert_eq!(catalog.trending[0].alt_title, "Kept EN");
        assert!(catalog.trending[0].releasing);
        assert_eq!(catalog.aired.len(), 1);
        assert_eq!(catalog.aired[0].episode, 3);
    }
}
