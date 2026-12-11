use std::{future::ready, path::PathBuf};

use akaru_net::{ClientProfile, ScopedClient};
use futures_util::{StreamExt, stream};

use crate::{
    artwork::{self, Artwork, ArtworkCache, Job},
    catalog::{self, Catalog},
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
    Status(String),
}

pub async fn run(source: Source, refresh: bool, deliver: impl Fn(Update)) {
    if source == Source::Offline {
        deliver(Update::Catalog(catalog::synthetic()));
        return;
    }

    let client = match ScopedClient::new(ClientProfile::default()) {
        Ok(client) => client,
        Err(error) => {
            deliver(Update::Status(format!(
                "AniList Discover isn’t available right now: {error}"
            )));
            return;
        }
    };
    let cache = cache_directory();

    if !refresh && let Some(saved) = catalog::saved_stale(&cache) {
        deliver(Update::Catalog(saved));
        deliver(Update::Status(
            "Showing saved Discover while checking AniList…".into(),
        ));
    }

    let (catalog, stale) = match catalog::load(&client, &cache, refresh).await {
        Ok(catalog) => catalog,
        Err(error) => {
            deliver(Update::Status(format!(
                "AniList Discover isn’t available right now: {error}"
            )));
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
        deliver(Update::Status(
            "Showing saved Discover. AniList couldn’t check for updates.".into(),
        ));
    } else if failures > 0 {
        deliver(Update::Status(format!(
            "{failures} images could not be loaded"
        )));
    }
}

pub fn cache_directory() -> PathBuf {
    akaru_app::cache_directory()
        .unwrap_or_else(|_| std::env::temp_dir().join("akaru"))
        .join("interface")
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
