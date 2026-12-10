use std::{future::ready, path::PathBuf};

use futures_util::{StreamExt, stream};
use satra_net::{ClientProfile, ScopedClient};

use crate::{
    artwork::{self, Artwork, ArtworkCache},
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

pub async fn run(source: Source, deliver: impl Fn(Update)) {
    if source == Source::Offline {
        deliver(Update::Catalog(catalog::synthetic()));
        return;
    }

    let client = match ScopedClient::new(ClientProfile::default()) {
        Ok(client) => client,
        Err(error) => {
            deliver(Update::Status(format!(
                "Showing placeholder titles: {error}"
            )));
            deliver(Update::Catalog(catalog::synthetic()));
            return;
        }
    };
    let cache = cache_directory();

    let catalog = match catalog::load(&client, &cache).await {
        Ok(catalog) => catalog,
        Err(error) => {
            deliver(Update::Catalog(catalog::synthetic()));
            deliver(Update::Status(format!(
                "Showing placeholder titles: {error}"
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

    if failures > 0 {
        deliver(Update::Status(format!(
            "{failures} images could not be loaded"
        )));
    }
}

pub fn cache_directory() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);

    base.join("satra-next").join("interface")
}
