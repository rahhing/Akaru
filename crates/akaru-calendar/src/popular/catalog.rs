use akaru_types::Timestamp;
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{List, day};

#[derive(Deserialize)]
struct Catalog {
    metas: Vec<Meta>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    id: Option<String>,
    name: Option<String>,
    genres: Option<Vec<String>>,
    country: Option<String>,
    imdb_rating: Option<String>,
    popularity: Option<f64>,
    poster: Option<String>,
    background: Option<String>,
    released: Option<String>,
    videos: Option<Vec<Video>>,
}

#[derive(Deserialize)]
struct Video {
    season: Option<u32>,
    episode: Option<u32>,
    name: Option<String>,
    released: Option<String>,
    thumbnail: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Title {
    pub id: String,
    pub name: String,
    pub popularity: Option<f64>,
    pub rating: Option<f32>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub movie_date: Option<Timestamp>,
    pub episodes: Vec<Episode>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Episode {
    pub season: u32,
    pub number: u32,
    pub name: Option<String>,
    pub air_time: Timestamp,
    pub still: Option<String>,
}

pub(super) fn reduce(body: &[u8], list: List, today: i64) -> serde_json::Result<Vec<u8>> {
    let catalog: Catalog = serde_json::from_slice(body)?;
    let titles: Vec<_> = catalog
        .metas
        .into_iter()
        .filter_map(|meta| meta.title(list, today))
        .collect();

    serde_json::to_vec(&titles)
}

impl Meta {
    fn title(self, list: List, today: i64) -> Option<Title> {
        let id = self.id?;
        let digits = id.strip_prefix("tt")?;
        let name = self.name?.trim().to_owned();

        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) || name.is_empty()
        {
            return None;
        }

        let mut animation = false;

        for genre in self.genres.unwrap_or_default() {
            match genre.trim().to_ascii_lowercase().as_str() {
                "news" | "talk-show" | "talk show" | "talk" => return None,
                "animation" => animation = true,
                _ => {}
            }
        }

        if animation
            && self.country.as_deref().is_some_and(|countries| {
                countries
                    .split(',')
                    .any(|country| country.trim().eq_ignore_ascii_case("Japan"))
            })
        {
            return None;
        }

        let (movie_date, episodes) = match list {
            List::Series => {
                let episodes: Vec<_> = self
                    .videos?
                    .into_iter()
                    .filter_map(Video::episode)
                    .collect();

                if episodes.is_empty() {
                    return None;
                }

                (None, episodes)
            }
            List::Year(_) | List::Upcoming => {
                let date = timestamp(&self.released?)?;

                if list == List::Upcoming && day(date) <= today {
                    return None;
                }

                (Some(date), Vec::new())
            }
        };

        Some(Title {
            id,
            name,
            popularity: self.popularity,
            rating: self
                .imdb_rating
                .and_then(|rating| rating.parse().ok())
                .filter(|rating| (0.0..=10.0).contains(rating)),
            poster: self.poster,
            backdrop: self.background,
            movie_date,
            episodes,
        })
    }
}

impl Video {
    fn episode(self) -> Option<Episode> {
        Some(Episode {
            season: self.season.filter(|season| *season > 0)?,
            number: self.episode.filter(|number| *number > 0)?,
            name: self.name.filter(|name| !name.trim().is_empty()),
            air_time: timestamp(&self.released?)?,
            still: self.thumbnail,
        })
    }
}

fn timestamp(value: &str) -> Option<Timestamp> {
    let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    let millis = i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000).ok()?;

    Some(Timestamp::from_unix_millis(millis))
}
