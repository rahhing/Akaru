use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_app::{AniListRequestError, anilist_discover_document};
use akaru_net::ScopedClient;
use serde::Deserialize;

const CACHE_FILE: &str = "anilist-discover.json";
const CACHE_LIFETIME: Duration = Duration::from_secs(6 * 60 * 60);
const AIRED_WINDOW_SECONDS: i64 = 7 * 24 * 60 * 60;
const QUERY: &str = "query Discover($since: Int, $until: Int) {
  trending: Page(page: 1, perPage: 24) {
    media(type: ANIME, sort: [TRENDING_DESC, POPULARITY_DESC], isAdult: false) { ...media }
  }
  aired: Page(page: 1, perPage: 24) {
    airingSchedules(airingAt_greater: $since, airingAt_lesser: $until, sort: TIME_DESC) {
      episode airingAt media { ...media }
    }
  }
}
fragment media on Media {
  id
  title { userPreferred romaji english native }
  coverImage { extraLarge large }
  bannerImage genres meanScore episodes duration status format season seasonYear isAdult
  description(asHtml: false)
  nextAiringEpisode { episode airingAt }
}";

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Request(#[from] AniListRequestError),
    #[error("the AniList response could not be read")]
    Decode(#[from] serde_json::Error),
    #[error("AniList rejected the query: {}", messages.join("; "))]
    Rejected { messages: Vec<String> },
    #[error("the catalog cache at {path} could not be written")]
    CacheWrite {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub trending: Vec<Title>,
    pub aired: Vec<Aired>,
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
struct Data {
    trending: MediaPage,
    aired: SchedulePage,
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
    description: Option<String>,
    next_airing_episode: Option<NextAiring>,
    #[serde(default)]
    is_adult: bool,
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
) -> Result<Catalog, CatalogError> {
    load_with(cache, refresh, |body| {
        anilist_discover_document(client, body)
    })
    .await
}

async fn load_with<Fut>(
    cache: &Path,
    refresh: bool,
    fetch: impl Fn(Vec<u8>) -> Fut,
) -> Result<Catalog, CatalogError>
where
    Fut: std::future::Future<Output = Result<Vec<u8>, AniListRequestError>>,
{
    let path = cache.join(CACHE_FILE);

    if !refresh && let Some(catalog) = cached(&path) {
        return Ok(catalog);
    }

    let now = now_seconds();
    let body = serde_json::to_vec(&serde_json::json!({
        "query": QUERY,
        "variables": { "since": now - AIRED_WINDOW_SECONDS, "until": now },
    }))?;
    let body = match fetch(body.clone()).await {
        Ok(body) => body,
        Err(error) => {
            if !refresh && let Some(catalog) = read_cache(&path) {
                return Ok(catalog);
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

    std::fs::create_dir_all(cache)
        .and_then(|()| std::fs::write(&path, &body))
        .map_err(|source| CatalogError::CacheWrite { path, source })?;

    Ok(catalog)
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

    Ok(Catalog { trending, aired })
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

    Catalog { trending, aired }
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn cached(path: &Path) -> Option<Catalog> {
    let metadata = std::fs::metadata(path).ok()?;
    let age = metadata.modified().ok()?.elapsed().ok()?;

    if age > CACHE_LIFETIME {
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
        assert_eq!(startup.trending[0].id, 1);

        let refreshed = load_with(cache, true, |_| async { Ok(document(2)) })
            .await
            .unwrap();
        assert_eq!(refreshed.trending[0].id, 2);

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
