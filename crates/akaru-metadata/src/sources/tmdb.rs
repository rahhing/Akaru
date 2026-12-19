use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
};

use akaru_net::ScopedClient;
use akaru_types::{MediaDuration, SeasonMetadata, TmdbKey, TmdbKind};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    AnimeMetadata, AnimeQuery, ArtworkOrigin, EpisodeMetadata, EpisodeMetadataProvider,
    MetadataError, MetadataPerson, SeriesCoordinate,
    sources::{get, nonempty, optional_json, path, title_is_placeholder},
};

#[derive(Clone)]
pub struct TmdbProvider {
    client: ScopedClient,
    base: String,
    key: String,
}

impl TmdbProvider {
    pub fn new(client: ScopedClient, base: String, key: String) -> Self {
        Self { client, base, key }
    }

    async fn lookup<T: DeserializeOwned>(
        &self,
        segments: &[&str],
        credits: bool,
    ) -> Result<Option<T>, MetadataError> {
        let mut url = path(&self.base, segments)?;

        url.query_pairs_mut().append_pair("api_key", &self.key);

        if credits {
            url.query_pairs_mut()
                .append_pair("append_to_response", "credits");
        }

        let response = get(&self.client, url)
            .await
            .map_err(|_| MetadataError::TmdbTransport)?;

        optional_json(response)
    }

    pub async fn title(&self, key: TmdbKey) -> Result<Option<TmdbTitle>, MetadataError> {
        if self.key.trim().is_empty() {
            return Ok(None);
        }

        let kind = match key.kind {
            TmdbKind::Movie => "movie",
            TmdbKind::Tv => "tv",
        };
        let details: Option<TitleWire> = self.lookup(&[kind, &key.id.to_string()], true).await?;

        Ok(details.map(TitleWire::title))
    }

    pub async fn season(
        &self,
        tmdb_id: u32,
        season: u32,
    ) -> Result<Option<SeasonMetadata>, MetadataError> {
        if self.key.trim().is_empty() {
            return Ok(None);
        }

        let wire: Option<SeasonWire> = self
            .lookup(
                &["tv", &tmdb_id.to_string(), "season", &season.to_string()],
                false,
            )
            .await?;

        Ok(wire.map(SeasonWire::into_metadata))
    }

    async fn seasons(&self, metadata: &mut AnimeMetadata, id: u32) -> Result<(), MetadataError> {
        let mut coordinates = BTreeMap::new();

        for (code, episode) in &metadata.episodes {
            if let Some((season, number)) = tmdb_coordinate(episode, id) {
                coordinates.insert(code.clone(), (season, number));
            }
        }

        let seasons: BTreeSet<_> = coordinates.values().map(|(season, _)| *season).collect();
        let requests = seasons.into_iter().map(|season| async move {
            let response = self
                .lookup::<SeasonWire>(
                    &["tv", &id.to_string(), "season", &season.to_string()],
                    false,
                )
                .await;

            (season, response)
        });
        let mut requests = stream::iter(requests).buffer_unordered(4);
        let mut by_number = BTreeMap::new();
        let mut first_error = Ok(());

        while let Some((season, result)) = requests.next().await {
            match result {
                Ok(Some(snapshot)) => by_number.extend(
                    snapshot
                        .episodes
                        .into_iter()
                        .map(|episode| ((season, episode.episode_number), episode)),
                ),
                Ok(None) => {}
                Err(error) if first_error.is_ok() => first_error = Err(error),
                Err(_) => {}
            }
        }

        for (code, coordinate) in coordinates {
            if let Some(details) = by_number.get(&coordinate) {
                let episode = metadata.episodes.get_mut(&code).expect("known episode");

                merge_episode(episode, details);
            }
        }

        first_error
    }
}

impl EpisodeMetadataProvider for TmdbProvider {
    fn name(&self) -> &str {
        "tmdb"
    }

    fn apply<'a>(
        &'a self,
        _query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            let Some(key) = metadata.links.tmdb.filter(|_| !self.key.trim().is_empty()) else {
                return Ok(());
            };

            if let Some(title) = self.title(key).await? {
                if let Some(name) = title.name.clone() {
                    metadata.titles.entry("en".to_owned()).or_insert(name);
                }
                metadata.banner = metadata.banner.take().or(title.backdrop.clone());
                metadata.people = title.people;

                if metadata.movie
                    && let Some(episode) = metadata.episodes.get_mut("1")
                {
                    merge_episode(
                        episode,
                        &EpisodeWire {
                            episode_number: 1,
                            name: title.name,
                            air_date: title.air_date,
                            runtime: title.runtime,
                            still_path: None,
                            overview: title.overview,
                        },
                    );
                    if episode.image.is_none() {
                        episode.image = title.backdrop;
                        episode.image_origin = episode.image.as_ref().map(|_| ArtworkOrigin::Tmdb);
                    }
                }
            }

            if key.kind == TmdbKind::Tv {
                self.seasons(metadata, key.id).await?;
            }

            Ok(())
        })
    }
}

#[derive(Clone, Debug)]
pub struct TmdbTitle {
    pub name: Option<String>,
    pub original_name: Option<String>,
    pub air_date: Option<String>,
    pub overview: Option<String>,
    pub backdrop: Option<String>,
    pub poster: Option<String>,
    pub runtime: Option<u64>,
    pub people: Vec<MetadataPerson>,
}

#[derive(Deserialize)]
struct TitleWire {
    title: Option<String>,
    name: Option<String>,
    original_title: Option<String>,
    original_name: Option<String>,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    backdrop_path: Option<String>,
    poster_path: Option<String>,
    runtime: Option<u64>,
    credits: Option<Credits>,
}

#[derive(Deserialize)]
struct Credits {
    #[serde(default)]
    cast: Vec<Person>,
    #[serde(default)]
    crew: Vec<Person>,
}

#[derive(Deserialize)]
struct Person {
    id: u32,
    name: String,
    character: Option<String>,
    job: Option<String>,
    profile_path: Option<String>,
}

impl TitleWire {
    fn title(self) -> TmdbTitle {
        let people = self
            .credits
            .into_iter()
            .flat_map(|credits| {
                credits
                    .cast
                    .into_iter()
                    .chain(credits.crew)
                    .filter_map(|person| {
                        let role = nonempty(person.character).or_else(|| nonempty(person.job))?;

                        Some(MetadataPerson {
                            tmdb_id: person.id,
                            name: person.name,
                            role,
                            image: img("w185", person.profile_path),
                        })
                    })
            })
            .collect();

        TmdbTitle {
            name: nonempty(self.title).or_else(|| nonempty(self.name)),
            original_name: nonempty(self.original_title).or_else(|| nonempty(self.original_name)),
            air_date: nonempty(self.release_date).or_else(|| nonempty(self.first_air_date)),
            overview: nonempty(self.overview),
            backdrop: img("w1280", self.backdrop_path),
            poster: img("w500", self.poster_path),
            runtime: self.runtime,
            people,
        }
    }
}

#[derive(Deserialize)]
struct SeasonWire {
    name: Option<String>,
    overview: Option<String>,
    air_date: Option<String>,
    poster_path: Option<String>,
    #[serde(default)]
    episodes: Vec<EpisodeWire>,
}

impl SeasonWire {
    fn into_metadata(self) -> SeasonMetadata {
        let air_date = nonempty(self.air_date);
        let year = air_date
            .as_deref()
            .and_then(|date| date.get(..4))
            .and_then(|year| year.parse::<u16>().ok())
            .filter(|&year| year > 0);
        let episode_count = u32::try_from(self.episodes.len())
            .ok()
            .filter(|&count| count > 0);

        SeasonMetadata {
            title: nonempty(self.name),
            overview: nonempty(self.overview),
            poster: img("w500", self.poster_path),
            backdrop: None,
            year,
            air_date,
            episode_count,
        }
    }
}

#[derive(Deserialize)]
struct EpisodeWire {
    episode_number: u16,
    name: Option<String>,
    air_date: Option<String>,
    runtime: Option<u64>,
    still_path: Option<String>,
    overview: Option<String>,
}

fn tmdb_coordinate(episode: &EpisodeMetadata, tmdb: u32) -> Option<(u16, u16)> {
    let mut tmdb_matches = episode
        .series
        .iter()
        .filter_map(|coordinate| match *coordinate {
            SeriesCoordinate::Tmdb { id, season, number } if id == tmdb => Some((season, number)),
            _ => None,
        });

    if let Some(coordinate) = tmdb_matches.next() {
        return tmdb_matches.next().is_none().then_some(coordinate);
    }

    let mut tvdb_matches = episode
        .series
        .iter()
        .filter_map(|coordinate| match *coordinate {
            SeriesCoordinate::Tvdb { season, number, .. } => Some((season, number)),
            _ => None,
        });

    let candidate = tvdb_matches.next()?;

    tvdb_matches
        .all(|coordinate| coordinate == candidate)
        .then_some(candidate)
}

fn merge_episode(episode: &mut EpisodeMetadata, details: &EpisodeWire) {
    if episode.title.as_deref().is_none_or(title_is_placeholder)
        && nonempty(details.name.clone()).is_some()
    {
        episode.title.clone_from(&details.name);
    }
    if episode.air_date.is_none() {
        episode.air_date = nonempty(details.air_date.clone());
    }
    if episode.overview.is_none() {
        episode.overview = nonempty(details.overview.clone());
    }
    if episode.duration.is_none() {
        episode.duration = details
            .runtime
            .filter(|minutes| *minutes > 0)
            .map(|minutes| MediaDuration::from_millis(minutes.saturating_mul(60_000)));
    }
    if episode.image.is_none() {
        episode.image = img("w780", details.still_path.clone());
        episode.image_origin = episode.image.as_ref().map(|_| ArtworkOrigin::Tmdb);
    }
}

fn img(size: &str, path: Option<String>) -> Option<String> {
    path.filter(|path| path.starts_with('/') && !path.starts_with("//"))
        .map(|path| format!("https://image.tmdb.org/t/p/{size}{path}"))
}
