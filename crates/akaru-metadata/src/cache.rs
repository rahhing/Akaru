use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use akaru_ids::Index;
use akaru_net::ScopedClient;
use akaru_store::{Record, Store, TableSpec};
use akaru_types::{AniListId, SeasonMetadata, Timestamp};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::{
    AniSkipProvider, AniZipProvider, AnimeFillerListProvider, AnimeListsProvider, AnimeMetadata,
    AnimeQuery, DEFAULT_TTL, MetadataEndpoints, MetadataError, TmdbProvider,
};

pub trait EpisodeMetadataProvider: Send + Sync {
    fn name(&self) -> &str;

    fn apply<'a>(
        &'a self,
        query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderStage {
    Episodes,
    Enrichment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderRequirement {
    Required,
    BestEffort,
}

struct Provider {
    source: Box<dyn EpisodeMetadataProvider>,
    stage: ProviderStage,
    requirement: ProviderRequirement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadPolicy {
    PreferCache,
    Refresh,
    Offline,
}

#[derive(Clone, Debug)]
pub struct CachedMetadata {
    pub metadata: AnimeMetadata,
    pub fetched_at: Timestamp,
    pub tracked: bool,
}

#[derive(Debug)]
pub struct MetadataResult {
    pub cached: CachedMetadata,
    pub stale: bool,
    pub failures: Vec<ProviderFailure>,
}

#[derive(Debug)]
pub struct ProviderFailure {
    pub provider: String,
    pub error: MetadataError,
}

#[derive(Clone, Deserialize, Serialize)]
struct CachedRecord {
    query: AnimeQuery,
    metadata: AnimeMetadata,
    fetched_at: Timestamp,
}

impl Record for CachedRecord {}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    data: Option<CachedRecord>,
}

impl Record for Snapshot {}

#[derive(Clone, Deserialize, Serialize)]
struct CachedSeasonRecord {
    metadata: SeasonMetadata,
    fetched_at: Timestamp,
}

impl Record for CachedSeasonRecord {}

const CACHE: TableSpec<u32, CachedRecord> = TableSpec::new("anime_metadata_cache");
const SNAPSHOTS: TableSpec<u32, Snapshot> = TableSpec::new("anime_metadata_snapshots");
const TMDB_SEASONS: TableSpec<(u32, u32), CachedSeasonRecord> =
    TableSpec::new("tmdb_season_metadata_cache");

pub struct MetadataPipeline {
    providers: Vec<Provider>,
    tmdb: Option<TmdbProvider>,
    store: Arc<Store>,
    ttl: Duration,
    fetch_locks: [Mutex<()>; 32],
}

impl MetadataPipeline {
    pub fn new(store: Arc<Store>, ttl: Duration) -> Self {
        Self {
            providers: Vec::new(),
            tmdb: None,
            store,
            ttl,
            fetch_locks: std::array::from_fn(|_| Mutex::new(())),
        }
    }

    pub fn set_tmdb(&mut self, tmdb: TmdbProvider) {
        self.tmdb = Some(tmdb);
    }

    pub fn standard(
        store: Arc<Store>,
        client: ScopedClient,
        index: Arc<Index>,
        endpoints: MetadataEndpoints,
        tmdb_key: String,
    ) -> Self {
        let tmdb = TmdbProvider::new(client.clone(), endpoints.tmdb, tmdb_key);
        let mut pipeline = Self::new(store, DEFAULT_TTL);

        pipeline.tmdb = Some(tmdb.clone());
        pipeline.providers = vec![
            Provider {
                source: Box::new(AniZipProvider::new(client.clone(), endpoints.ani_zip)),
                stage: ProviderStage::Episodes,
                requirement: ProviderRequirement::Required,
            },
            Provider {
                source: Box::new(AnimeListsProvider::new(index)),
                stage: ProviderStage::Episodes,
                requirement: ProviderRequirement::Required,
            },
            Provider {
                source: Box::new(tmdb),
                stage: ProviderStage::Enrichment,
                requirement: ProviderRequirement::BestEffort,
            },
            Provider {
                source: Box::new(AnimeFillerListProvider::new(
                    client.clone(),
                    endpoints.filler_list,
                )),
                stage: ProviderStage::Enrichment,
                requirement: ProviderRequirement::BestEffort,
            },
            Provider {
                source: Box::new(AniSkipProvider::new(client, endpoints.ani_skip)),
                stage: ProviderStage::Enrichment,
                requirement: ProviderRequirement::BestEffort,
            },
        ];

        pipeline
    }

    pub fn add_provider(
        &mut self,
        stage: ProviderStage,
        requirement: ProviderRequirement,
        source: impl EpisodeMetadataProvider + 'static,
    ) -> Result<(), MetadataError> {
        if self
            .providers
            .iter()
            .any(|entry| entry.source.name() == source.name())
        {
            return Err(MetadataError::DuplicateProvider(source.name().to_owned()));
        }

        self.providers.push(Provider {
            source: Box::new(source),
            stage,
            requirement,
        });

        Ok(())
    }

    pub fn replace_provider(
        &mut self,
        name: &str,
        source: impl EpisodeMetadataProvider + 'static,
    ) -> Result<(), MetadataError> {
        if source.name() != name
            && self
                .providers
                .iter()
                .any(|entry| entry.source.name() == source.name())
        {
            return Err(MetadataError::DuplicateProvider(source.name().to_owned()));
        }

        let entry = self
            .providers
            .iter_mut()
            .find(|entry| entry.source.name() == name)
            .ok_or_else(|| MetadataError::UnknownProvider(name.to_owned()))?;

        entry.source = Box::new(source);

        Ok(())
    }

    pub fn set_tracked(&self, id: AniListId, tracked: bool) -> Result<(), MetadataError> {
        let transaction = self.store.write()?;
        let cache = transaction.open(&CACHE)?;
        let mut snapshots = transaction.open(&SNAPSHOTS)?;

        if tracked {
            let previous = snapshots.get(id.get())?.and_then(|snapshot| snapshot.data);

            snapshots.insert(
                id.get(),
                &Snapshot {
                    data: cache.get(id.get())?.or(previous),
                },
            )?;
        } else {
            snapshots.remove(id.get())?;
        }

        drop(snapshots);
        drop(cache);
        transaction.commit()?;

        Ok(())
    }

    pub fn snapshot(&self, id: AniListId) -> Result<Option<CachedMetadata>, MetadataError> {
        let transaction = self.store.read()?;

        let snapshot = transaction
            .open_if_exists(&SNAPSHOTS)?
            .map(|table| table.get(id.get()))
            .transpose()?
            .flatten();

        Ok(snapshot
            .and_then(|snapshot| snapshot.data)
            .map(|row| cached(row, true)))
    }

    /// Metadata used by an open page is cached even when the title does not
    /// have a retained offline snapshot. Showing it must not require tracking.
    pub fn latest(&self, id: AniListId) -> Result<Option<CachedMetadata>, MetadataError> {
        let (record, tracked) = self.previous(id)?;
        Ok(record.map(|record| cached(record, tracked)))
    }

    pub async fn load(
        &self,
        query: &AnimeQuery,
        policy: LoadPolicy,
    ) -> Result<MetadataResult, MetadataError> {
        if policy == LoadPolicy::Offline {
            let cached = self
                .snapshot(query.id)?
                .ok_or(MetadataError::MissingSnapshot(query.id))?;
            let stale = !self.is_current(cached.fetched_at);

            return Ok(MetadataResult {
                cached,
                stale,
                failures: Vec::new(),
            });
        }

        let _fetch_guard = self.fetch_locks[query.id.get() as usize % self.fetch_locks.len()]
            .lock()
            .await;
        let (previous, tracked) = self.previous(query.id)?;

        // A hit already owns the decoded episode map and its artwork strings.
        // Move it straight into the result; only misses need a fallback row.
        let previous = match previous {
            Some(record)
                if policy == LoadPolicy::PreferCache
                    && &record.query == query
                    && self.is_current(record.fetched_at) =>
            {
                return Ok(MetadataResult {
                    cached: cached(record, tracked),
                    stale: false,
                    failures: Vec::new(),
                });
            }
            other => other,
        };

        let mut metadata = AnimeMetadata::from_query(query);
        let mut failures = Vec::new();

        for stage in [ProviderStage::Episodes, ProviderStage::Enrichment] {
            for provider in self
                .providers
                .iter()
                .filter(|provider| provider.stage == stage)
            {
                if let Err(error) = provider.source.apply(query, &mut metadata).await {
                    if provider.requirement == ProviderRequirement::Required {
                        return match previous {
                            Some(record) => Ok(MetadataResult {
                                cached: cached(record, tracked),
                                stale: true,
                                failures: vec![ProviderFailure {
                                    provider: provider.source.name().to_owned(),
                                    error,
                                }],
                            }),
                            None => Err(error),
                        };
                    }

                    failures.push(ProviderFailure {
                        provider: provider.source.name().to_owned(),
                        error,
                    });
                }
            }

            if stage == ProviderStage::Episodes {
                metadata.normalize(query);
            }
        }

        if let Some(previous) = previous.as_ref().filter(|row| &row.query == query) {
            retain_failed_enrichment(&failures, &previous.metadata, &mut metadata);
        }

        metadata.apply_banner();

        let record = CachedRecord {
            query: query.clone(),
            metadata,
            fetched_at: Timestamp::now(),
        };
        let tracked = self.persist(query.id, &record)?;

        Ok(MetadataResult {
            cached: cached(record, tracked),
            stale: false,
            failures,
        })
    }

    pub async fn load_tmdb_season(
        &self,
        tmdb_id: u32,
        season: u32,
        policy: LoadPolicy,
    ) -> Result<Option<SeasonMetadata>, MetadataError> {
        let key = (tmdb_id, season);
        let previous = self.previous_season(key)?;

        if policy == LoadPolicy::Offline {
            return Ok(previous.map(|record| record.metadata));
        }

        if let Some(record) = &previous
            && policy == LoadPolicy::PreferCache
            && self.is_current(record.fetched_at)
        {
            return Ok(Some(record.metadata.clone()));
        }

        let Some(tmdb) = &self.tmdb else {
            return Ok(previous.map(|record| record.metadata));
        };

        let _fetch_guard = self.fetch_locks
            [(tmdb_id as usize).wrapping_add(season as usize) % self.fetch_locks.len()]
        .lock()
        .await;

        if let Some(record) = self.previous_season(key)?
            && policy == LoadPolicy::PreferCache
            && self.is_current(record.fetched_at)
        {
            return Ok(Some(record.metadata));
        }

        match tmdb.season(tmdb_id, season).await {
            Ok(Some(metadata)) => {
                let record = CachedSeasonRecord {
                    metadata: metadata.clone(),
                    fetched_at: Timestamp::now(),
                };

                self.persist_season(key, &record)?;
                Ok(Some(metadata))
            }
            Ok(None) => Ok(None),
            Err(error) => match previous {
                Some(record) => Ok(Some(record.metadata)),
                None => Err(error),
            },
        }
    }

    fn previous_season(
        &self,
        key: (u32, u32),
    ) -> Result<Option<CachedSeasonRecord>, MetadataError> {
        let transaction = self.store.read()?;

        Ok(transaction
            .open_if_exists(&TMDB_SEASONS)?
            .map(|table| table.get(key))
            .transpose()?
            .flatten())
    }

    fn persist_season(
        &self,
        key: (u32, u32),
        record: &CachedSeasonRecord,
    ) -> Result<(), MetadataError> {
        let transaction = self.store.write()?;
        let mut table = transaction.open(&TMDB_SEASONS)?;

        table.insert(key, record)?;
        drop(table);
        transaction.commit()?;

        Ok(())
    }

    fn is_current(&self, fetched_at: Timestamp) -> bool {
        let elapsed = Timestamp::now()
            .unix_millis()
            .saturating_sub(fetched_at.unix_millis());

        elapsed >= 0 && (elapsed as u128) < self.ttl.as_millis()
    }

    fn previous(&self, id: AniListId) -> Result<(Option<CachedRecord>, bool), MetadataError> {
        let transaction = self.store.read()?;
        let snapshot = transaction
            .open_if_exists(&SNAPSHOTS)?
            .map(|table| table.get(id.get()))
            .transpose()?
            .flatten();
        let tracked = snapshot.is_some();
        let cached = transaction
            .open_if_exists(&CACHE)?
            .map(|table| table.get(id.get()))
            .transpose()?
            .flatten();

        Ok((
            cached.or_else(|| snapshot.and_then(|snapshot| snapshot.data)),
            tracked,
        ))
    }

    fn persist(&self, id: AniListId, record: &CachedRecord) -> Result<bool, MetadataError> {
        let transaction = self.store.write()?;
        let mut cache = transaction.open(&CACHE)?;
        let mut snapshots = transaction.open(&SNAPSHOTS)?;

        let tracked = snapshots.get(id.get())?.is_some();

        cache.insert(id.get(), record)?;
        if tracked {
            snapshots.insert(
                id.get(),
                &Snapshot {
                    data: Some(record.clone()),
                },
            )?;
        }

        drop(snapshots);
        drop(cache);
        transaction.commit()?;

        Ok(tracked)
    }
}

fn retain_failed_enrichment(
    failures: &[ProviderFailure],
    previous: &AnimeMetadata,
    metadata: &mut AnimeMetadata,
) {
    let markers = failures.iter().any(|failure| failure.provider == "aniskip");
    let filler = failures
        .iter()
        .any(|failure| failure.provider == "animefillerlist");

    if !markers && !filler {
        return;
    }

    for (code, episode) in &mut metadata.episodes {
        if let Some(old) = previous.episodes.get(code) {
            if markers && episode.markers.is_empty() {
                episode.markers.clone_from(&old.markers);
            }
            if filler && episode.filler.is_none() {
                episode.filler = old.filler;
            }
        }
    }
}

fn cached(record: CachedRecord, tracked: bool) -> CachedMetadata {
    CachedMetadata {
        metadata: record.metadata,
        fetched_at: record.fetched_at,
        tracked,
    }
}
