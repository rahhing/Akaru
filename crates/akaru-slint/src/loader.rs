use std::{future::ready, path::PathBuf};

use akaru_net::{ClientProfile, ScopedClient};
use futures_util::{StreamExt, stream};

use crate::{
    artwork::{self, Artwork, ArtworkCache, Job},
    catalog::{self, Catalog, CatalogError},
};

const PARALLEL_DOWNLOADS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    AniList,
    Offline,
}

pub enum Update {
    Catalog(Catalog),
    Artwork(Artwork),
    Failed(LoadError),
    Outdated,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("the connection to AniList couldn’t be prepared")]
    Client(#[from] akaru_net::FetchError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

pub async fn run(source: Source, refresh: bool, deliver: impl Fn(Update)) {
    if source == Source::Offline {
        deliver(Update::Catalog(catalog::synthetic()));
        return;
    }

    let client = match ScopedClient::new(ClientProfile::default()) {
        Ok(client) => client,
        Err(error) => {
            deliver(Update::Failed(error.into()));
            return;
        }
    };
    let cache = cache_directory();

    if !refresh && let Some(saved) = catalog::saved_stale(&cache) {
        deliver(Update::Catalog(saved));
    }

    let (catalog, stale) = match catalog::load(&client, &cache, refresh).await {
        Ok(catalog) => catalog,
        Err(error) => {
            deliver(Update::Failed(error.into()));
            return;
        }
    };
    let jobs = artwork::jobs(&catalog);
    let artwork = ArtworkCache::new(client, cache.join("artwork"));
    let mut failures = 0usize;

    deliver(Update::Catalog(catalog));

    stream::iter(jobs)
        .map(|job| artwork.load(job))
        .buffer_unordered(PARALLEL_DOWNLOADS)
        .for_each(|result| {
            match result {
                Ok(artwork) => deliver(Update::Artwork(artwork)),
                Err(_) => failures += 1,
            }

            ready(())
        })
        .await;

    if stale {
        deliver(Update::Outdated);
    }
    if failures > 0 {
        tracing::warn!(failures, "Discover pictures could not be loaded");
    }
}

fn system_cache() -> PathBuf {
    akaru_app::cache_directory().unwrap_or_else(|_| std::env::temp_dir().join("akaru"))
}

#[cfg(not(test))]
fn cache_root() -> PathBuf {
    system_cache()
}

#[cfg(test)]
fn cache_root() -> PathBuf {
    if std::env::var_os("XDG_CACHE_HOME").is_some() {
        system_cache()
    } else {
        std::env::current_exe().unwrap().with_extension("cache")
    }
}

pub fn cache_directory() -> PathBuf {
    cache_root().join("interface")
}

#[test]
fn tests_never_use_the_cache_of_the_person_at_this_computer() {
    if std::env::var_os("XDG_CACHE_HOME").is_none() {
        assert!(!cache_directory().starts_with(system_cache()));
    }
}

/// Supplemental rails only queue artwork once they enter the viewport.
pub async fn shelf_art(jobs: Vec<Job>, deliver: impl Fn(Job, Option<Artwork>)) {
    let Ok(client) = ScopedClient::new(ClientProfile::default()) else {
        for job in jobs {
            deliver(job, None);
        }
        return;
    };
    let artwork = ArtworkCache::new(client, cache_directory().join("artwork"));

    stream::iter(jobs)
        .map(|job| {
            let artwork = &artwork;
            async move {
                let result = artwork.load(job.clone()).await.ok();
                (job, result)
            }
        })
        .buffer_unordered(4)
        .for_each(|(job, art)| {
            deliver(job, art);
            ready(())
        })
        .await;
}
