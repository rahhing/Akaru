mod cache;
mod lookup;
pub mod mangabaka;
pub mod mangaupdates;
mod model;
mod sources;

use std::time::Duration;

use akaru_net::FetchError;
use akaru_store::StoreError;

pub use crate::{
    cache::{
        CachedMetadata, EpisodeMetadataProvider, LoadPolicy, MetadataPipeline, MetadataResult,
        ProviderFailure, ProviderRequirement, ProviderStage,
    },
    lookup::{LookupEndpoints, LookupMatch, LookupProvider, TitleLookup},
    model::{
        AnimeMetadata, AnimeQuery, AnimeRelation, ArtworkOrigin, CountDiscrepancy, EpisodeMetadata,
        FillerKind, Marker, MarkerKind, MetadataPerson, ParentMetadata, SeriesCoordinate,
    },
    sources::{
        AniSkipProvider, AniZipProvider, AnimeFillerListProvider, AnimeListsProvider,
        MetadataEndpoints, TmdbProvider, TmdbTitle, TvdbAnimeMap, TvdbEpisode,
    },
};

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("metadata network request failed")]
    Fetch(#[from] FetchError),
    #[error("TMDB network request failed")]
    TmdbTransport,
    #[error("invalid metadata endpoint")]
    Url(#[from] url::ParseError),
    #[error("metadata endpoint cannot be a base URL")]
    BaseUrl,
    #[error("metadata source returned HTTP {0}")]
    Status(u16),
    #[error("invalid metadata JSON")]
    Json(#[from] serde_json::Error),
    #[error("AnimeFillerList returned no episode rows")]
    FillerRowsMissing,
    #[error("metadata could not be stored")]
    Store(#[from] StoreError),
    #[error("provider {0} was not registered")]
    UnknownProvider(String),
    #[error("provider {0} is already registered")]
    DuplicateProvider(String),
    #[error("no offline metadata for AniList title {0}")]
    MissingSnapshot(akaru_types::AniListId),
}

pub const DEFAULT_TTL: Duration = Duration::from_secs(6 * 60 * 60);
