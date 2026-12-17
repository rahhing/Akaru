use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::Arc,
};

use akaru_ids::{AnimeEpisode, CatalogId, Index, SeriesId};
use akaru_net::ScopedClient;
use akaru_types::{
    AniDbId, AniListId, IdLinks, ImdbId, MalId, MediaDuration, TmdbKey, TmdbKind, TvdbId,
};
use serde::Deserialize;

use crate::{
    AnimeMetadata, AnimeQuery, ArtworkOrigin, EpisodeMetadata, EpisodeMetadataProvider,
    MetadataError, SeriesCoordinate,
    sources::{get, nonempty, optional_json, path, title_is_placeholder},
};

pub struct AniZipProvider {
    client: ScopedClient,
    base: String,
}

impl AniZipProvider {
    pub fn new(client: ScopedClient, base: String) -> Self {
        Self { client, base }
    }

    async fn lookup(&self, id: AniListId) -> Result<Option<ZipTitle>, MetadataError> {
        let mut url = path(&self.base, &["mappings"])?;

        url.query_pairs_mut()
            .append_pair("anilist_id", &id.to_string());

        optional_json(get(&self.client, url).await?)
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct TvdbAnimeMap {
    pub anime: AniListId,
    pub series: TvdbId,
    pub episodes: BTreeMap<u32, TvdbEpisode>,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct TvdbEpisode {
    pub id: Option<u32>,
    pub season: Option<u16>,
    pub number: Option<u16>,
}

impl AniZipProvider {
    pub async fn tvdb_episode_map(
        &self,
        series: TvdbId,
        anime: Option<AniListId>,
    ) -> Result<Option<TvdbAnimeMap>, MetadataError> {
        let (key, value) = match anime {
            Some(id) => ("anilist_id", id.get()),
            None => ("thetvdb_id", series.get()),
        };
        let mut url = path(&self.base, &["mappings"])?;

        url.query_pairs_mut().append_pair(key, &value.to_string());

        let Some(raw): Option<ZipTitle> = optional_json(get(&self.client, url).await?)? else {
            return Ok(None);
        };
        let id = |key| {
            raw.mappings
                .get(key)
                .and_then(|v| {
                    v.as_u64()
                        .and_then(|v| u32::try_from(v).ok())
                        .or_else(|| v.as_str()?.parse().ok())
                })
                .filter(|id| *id != 0)
        };
        let Some(found) = id("anilist_id").map(AniListId::new) else {
            return Ok(None);
        };

        if raw.episodes.contains_key("0")
            || anime.is_some_and(|expected| expected != found)
            || id("thetvdb_id") != Some(series.get())
            || !raw
                .mappings
                .get("type")
                .and_then(|v| v.as_str())
                .is_some_and(|v| matches!(v, "TV" | "TV Short" | "ONA"))
        {
            return Ok(None);
        }

        let episodes = raw
            .episodes
            .into_iter()
            .filter_map(|(code, ep)| {
                let anime_number = code.parse::<u32>().ok().filter(|n| *n > 0)?;

                if ep.tvdb_show_id.is_some_and(|v| v != series.get()) {
                    return None;
                }
                Some((
                    anime_number,
                    TvdbEpisode {
                        id: ep.tvdb_id.filter(|n| *n > 0),
                        season: ep.season_number,
                        number: ep.episode_number,
                    },
                ))
            })
            .collect();
        Ok(Some(TvdbAnimeMap {
            anime: found,
            series,
            episodes,
        }))
    }
}

impl EpisodeMetadataProvider for AniZipProvider {
    fn name(&self) -> &str {
        "anizip"
    }

    fn apply<'a>(
        &'a self,
        query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            if let Some(title) = self.lookup(query.id).await? {
                merge_title(metadata, title);
            }

            if let Some(parent) = query.parent.filter(|parent| parent.id != query.id)
                && let Some(title) = self.lookup(parent.id).await?
            {
                let count = query
                    .episode_count
                    .or(query.aired_episode_count)
                    .unwrap_or(metadata.episode_count)
                    .max(u32::from(query.movie));

                for number in 1..=count.min(100_000) {
                    let special = i64::from(number) + i64::from(parent.special_offset);

                    if special <= 0 {
                        continue;
                    }

                    let code = format!("S{special}");
                    if let Some(raw) = title.episodes.get(&code) {
                        let mut borrowed = raw.to_episode(None);

                        borrowed.series.clear();
                        borrowed.absolute_number = None;
                        borrowed.borrowed_from = Some((parent.id, code));
                        borrow_episode(
                            metadata.episodes.entry(number.to_string()).or_default(),
                            borrowed,
                        );
                    }
                }
            }

            Ok(())
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ZipTitle {
    titles: BTreeMap<String, Option<String>>,
    episodes: BTreeMap<String, ZipEpisode>,
    mappings: BTreeMap<String, serde_json::Value>,
    images: Vec<ZipImage>,
    episode_count: u32,
    special_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZipImage {
    cover_type: String,
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZipEpisode {
    title: Option<BTreeMap<String, Option<String>>>,
    anidb_title: Option<String>,
    tvdb_title: Option<String>,
    tvdb_id: Option<u32>,
    tvdb_show_id: Option<u32>,
    anidb_eid: Option<u32>,
    absolute_episode_number: Option<u32>,
    season_number: Option<u16>,
    episode_number: Option<u16>,
    image: Option<String>,
    air_date: Option<String>,
    #[serde(rename = "airdate")]
    anidb_air_date: Option<String>,
    length: Option<u64>,
    runtime: Option<u64>,
    summary: Option<String>,
    overview: Option<String>,
}

impl ZipEpisode {
    fn to_episode(&self, tvdb: Option<TvdbId>) -> EpisodeMetadata {
        let tvdb = self
            .tvdb_show_id
            .filter(|id| *id != 0)
            .map(TvdbId::new)
            .or(tvdb);
        let mut series = BTreeSet::new();

        if let (Some(id), Some(season), Some(number)) =
            (tvdb, self.season_number, self.episode_number)
        {
            series.insert(SeriesCoordinate::Tvdb { id, season, number });
        }

        let localized = self.title.as_ref().and_then(|titles| {
            ["en", "x-jat", "ja"]
                .into_iter()
                .find_map(|language| nonempty(titles.get(language).cloned().flatten()))
        });
        let anidb_title = nonempty(self.anidb_title.clone());
        let tvdb_title = nonempty(self.tvdb_title.clone()).or(localized);

        let title = match anidb_title {
            Some(title) if !title_is_placeholder(&title) => Some(title),
            fallback => tvdb_title.or(fallback),
        };
        let duration = self
            .runtime
            .filter(|minutes| *minutes > 0)
            .or(self.length)
            .filter(|minutes| *minutes > 0)
            .map(|minutes| MediaDuration::from_millis(minutes.saturating_mul(60_000)));
        let image = nonempty(self.image.clone());
        let image_origin = image.as_ref().map(|_| ArtworkOrigin::AniZip);

        EpisodeMetadata {
            title,
            air_date: nonempty(self.air_date.clone())
                .or_else(|| nonempty(self.anidb_air_date.clone())),
            duration,
            image,
            image_origin,
            summary: nonempty(self.summary.clone()).or_else(|| nonempty(self.overview.clone())),
            overview: nonempty(self.overview.clone()).or_else(|| nonempty(self.summary.clone())),
            anidb_episode_id: self.anidb_eid.filter(|id| *id != 0),
            tvdb_episode_id: self.tvdb_id.filter(|id| *id != 0),
            absolute_number: self.absolute_episode_number.filter(|number| *number != 0),
            series,
            ..EpisodeMetadata::default()
        }
    }
}

fn borrow_episode(child: &mut EpisodeMetadata, parent: EpisodeMetadata) {
    let mut borrowed = false;

    if child.title.as_deref().is_none_or(title_is_placeholder) && parent.title.is_some() {
        child.title = parent.title;
        borrowed = true;
    }
    if child.image.is_none() && parent.image.is_some() {
        child.image = parent.image;
        child.image_origin = parent.image_origin;
        borrowed = true;
    }
    if child.air_date.is_none() && parent.air_date.is_some() {
        child.air_date = parent.air_date;
        borrowed = true;
    }
    if child.duration.is_none() && parent.duration.is_some() {
        child.duration = parent.duration;
        borrowed = true;
    }
    if child.summary.is_none() && parent.summary.is_some() {
        child.summary = parent.summary;
        borrowed = true;
    }
    if child.overview.is_none() && parent.overview.is_some() {
        child.overview = parent.overview;
        borrowed = true;
    }

    if borrowed {
        child.borrowed_from = parent.borrowed_from;
    }
}

fn merge_title(metadata: &mut AnimeMetadata, title: ZipTitle) {
    let get = |key: &str| {
        title.mappings.get(key).and_then(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_u64().map(|id| id.to_string()))
        })
    };
    let number = |key| {
        get(key)
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|id| *id != 0)
    };

    metadata.links.mal = metadata
        .links
        .mal
        .or_else(|| number("mal_id").map(MalId::new));
    metadata.links.anidb = metadata
        .links
        .anidb
        .or_else(|| number("anidb_id").map(AniDbId::new));
    metadata.links.tvdb = metadata
        .links
        .tvdb
        .or_else(|| number("thetvdb_id").map(TvdbId::new));
    metadata.links.imdb = metadata
        .links
        .imdb
        .take()
        .or_else(|| get("imdb_id").map(ImdbId::new));
    metadata.links.tmdb = metadata.links.tmdb.or_else(|| {
        number("themoviedb_id").map(|id| TmdbKey {
            id,
            kind: if metadata.movie {
                TmdbKind::Movie
            } else {
                TmdbKind::Tv
            },
        })
    });
    metadata.catalog_ids.extend(
        title
            .mappings
            .keys()
            .filter_map(|key| get(key).map(|value| (key.clone(), value))),
    );
    metadata.episode_count = title.episode_count;
    metadata.special_count = title.special_count;

    for (language, name) in title.titles {
        if let Some(name) = nonempty(name) {
            metadata.titles.entry(language).or_insert(name);
        }
    }

    if metadata.banner.is_none() {
        metadata.banner = ["Fanart", "Banner"].into_iter().find_map(|cover_type| {
            title
                .images
                .iter()
                .filter(|image| image.cover_type == cover_type)
                .find_map(|image| nonempty(image.url.clone()))
        });
    }

    metadata.episodes.extend(
        title
            .episodes
            .into_iter()
            .map(|(code, episode)| (code, episode.to_episode(metadata.links.tvdb))),
    );
}

pub struct AnimeListsProvider {
    index: Arc<Index>,
}

impl AnimeListsProvider {
    pub fn new(index: Arc<Index>) -> Self {
        Self { index }
    }

    fn ids_for(&self, id: CatalogId) -> BTreeSet<CatalogId> {
        self.index
            .lookup(&id)
            .flat_map(|entry| entry.ids.iter().cloned())
            .collect()
    }
}

impl EpisodeMetadataProvider for AnimeListsProvider {
    fn name(&self) -> &str {
        "anime-lists"
    }

    fn apply<'a>(
        &'a self,
        query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            let ids = metadata.links.anidb.map_or_else(
                || self.ids_for(CatalogId::AniList(query.id.get())),
                |id| self.ids_for(CatalogId::AniDb(id.get())),
            );

            apply_links(&mut metadata.links, &ids, query.movie);

            let Some(anidb) = metadata.links.anidb else {
                return Ok(());
            };
            let source_count = metadata.episode_count.max(
                metadata
                    .episodes
                    .keys()
                    .filter_map(|code| code.parse::<u32>().ok())
                    .max()
                    .unwrap_or_default(),
            );
            let count = if source_count == 0 {
                query
                    .episode_count
                    .or(query.aired_episode_count)
                    .unwrap_or_default()
            } else {
                source_count
            };

            if !query.movie {
                for number in 1..=count.min(u32::from(u16::MAX)) {
                    let anime = AnimeEpisode {
                        anidb: anidb.get(),
                        season: 1,
                        number: number as u16,
                    };
                    let coordinates = self.index.to_series_episodes(anime);

                    if !coordinates.is_empty() {
                        let episode = metadata.episodes.entry(number.to_string()).or_default();

                        merge_coordinates(episode, coordinates.into_iter().map(series_coordinate));
                    }
                }
            }

            for (code, episode) in &mut metadata.episodes {
                if let Some(number) = code
                    .strip_prefix('S')
                    .and_then(|number| number.parse().ok())
                {
                    let anime = AnimeEpisode {
                        anidb: anidb.get(),
                        season: 0,
                        number,
                    };

                    merge_coordinates(
                        episode,
                        self.index
                            .to_series_episodes(anime)
                            .into_iter()
                            .map(series_coordinate),
                    );
                }
            }

            Ok(())
        })
    }
}

fn apply_links(links: &mut IdLinks, ids: &BTreeSet<CatalogId>, movie: bool) {
    links.anidb = links.anidb.or_else(|| {
        unique(ids, |id| match id {
            CatalogId::AniDb(id) => Some(AniDbId::new(*id)),
            _ => None,
        })
    });
    links.mal = links.mal.or_else(|| {
        unique(ids, |id| match id {
            CatalogId::MyAnimeList(id) => Some(MalId::new(*id)),
            _ => None,
        })
    });
    links.tvdb = links.tvdb.or_else(|| {
        unique(ids, |id| match id {
            CatalogId::TvdbSeries(id) if !movie => Some(TvdbId::new(*id)),
            CatalogId::TvdbMovie(id) if movie => Some(TvdbId::new(*id)),
            _ => None,
        })
    });
    links.tmdb = links.tmdb.or_else(|| {
        unique(ids, |id| match id {
            CatalogId::TmdbSeries(id) if !movie => Some(TmdbKey {
                id: *id,
                kind: TmdbKind::Tv,
            }),
            CatalogId::TmdbMovie(id) if movie => Some(TmdbKey {
                id: *id,
                kind: TmdbKind::Movie,
            }),
            _ => None,
        })
    });
    links.imdb = links.imdb.take().or_else(|| {
        unique(ids, |id| match id {
            CatalogId::Imdb(id) => Some(ImdbId::new(id.clone())),
            _ => None,
        })
    });
}

fn unique<T>(ids: &BTreeSet<CatalogId>, map: impl FnMut(&CatalogId) -> Option<T>) -> Option<T> {
    let mut values = ids.iter().filter_map(map);

    let first = values.next()?;

    values.next().is_none().then_some(first)
}

fn series_coordinate(item: akaru_ids::SeriesEpisode) -> SeriesCoordinate {
    let akaru_ids::SeriesEpisode {
        series,
        season,
        number,
    } = item;

    match series {
        SeriesId::Tvdb(id) => SeriesCoordinate::Tvdb {
            id: TvdbId::new(id),
            season,
            number,
        },
        SeriesId::Tmdb(id) => SeriesCoordinate::Tmdb { id, season, number },
    }
}

fn merge_coordinates(
    episode: &mut EpisodeMetadata,
    coordinates: impl Iterator<Item = SeriesCoordinate>,
) {
    let next: BTreeSet<_> = coordinates.collect();

    episode.series.retain(|existing| {
        !next.iter().any(|new| match (existing, new) {
            (
                SeriesCoordinate::Tvdb { id: existing, .. },
                SeriesCoordinate::Tvdb { id: new, .. },
            ) => existing == new,
            (
                SeriesCoordinate::Tmdb { id: existing, .. },
                SeriesCoordinate::Tmdb { id: new, .. },
            ) => existing == new,
            _ => false,
        })
    });
    episode.series.extend(next);
}
