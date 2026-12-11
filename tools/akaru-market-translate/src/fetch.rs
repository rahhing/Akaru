use std::path::PathBuf;

use akaru_net::{ClientProfile, FetchError, FetchRequest, ScopedClient};
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum FetchFailure {
    #[error("network client could not be created")]
    Client(#[source] FetchError),
    #[error("request to {url} failed")]
    Network {
        url: String,
        #[source]
        source: FetchError,
    },
    #[error("{url} answered HTTP {status}")]
    Status { url: String, status: u16 },
    #[error("{url} is not cached and the run is offline")]
    NotCached { url: String },
    #[error("cache file {path} could not be used")]
    Cache {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePolicy {
    PreferCache,
    Refresh,
}

pub struct Fetcher {
    client: ScopedClient,
    cache: PathBuf,
    offline: bool,
}

impl Fetcher {
    pub fn new(cache: PathBuf, offline: bool) -> Result<Self, FetchFailure> {
        std::fs::create_dir_all(&cache).map_err(|source| FetchFailure::Cache {
            path: cache.clone(),
            source,
        })?;

        let client = ScopedClient::new(ClientProfile::default()).map_err(FetchFailure::Client)?;
        Ok(Self {
            client,
            cache,
            offline,
        })
    }

    pub async fn get(&self, url: &str, policy: CachePolicy) -> Result<Vec<u8>, FetchFailure> {
        let path = self.cache.join(hex::encode(Sha256::digest(url.as_bytes())));

        if (policy == CachePolicy::PreferCache || self.offline) && path.is_file() {
            return tokio::fs::read(&path)
                .await
                .map_err(|source| FetchFailure::Cache { path, source });
        }
        if self.offline {
            return Err(FetchFailure::NotCached {
                url: url.to_owned(),
            });
        }

        let response = self
            .client
            .fetch(FetchRequest::get(url))
            .await
            .map_err(|source| FetchFailure::Network {
                url: url.to_owned(),
                source,
            })?;

        if !response.is_success() {
            return Err(FetchFailure::Status {
                url: url.to_owned(),
                status: response.status,
            });
        }

        let body = response.body.to_vec();

        tokio::fs::write(&path, &body)
            .await
            .map_err(|source| FetchFailure::Cache { path, source })?;
        Ok(body)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
