mod alldebrid;
mod error;
mod http;
mod model;
mod premiumize;
mod rate;
mod realdebrid;
mod selector;
mod torbox;
mod torbox_link;

#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Duration};

use akaru_net::ScopedClient;
use akaru_secrets::{SecretId, SecretStore};
use async_trait::async_trait;
use url::Url;

use crate::{
    alldebrid::AllDebrid, http::Http, premiumize::Premiumize, realdebrid::RealDebrid,
    torbox::TorBox,
};
pub use crate::{
    error::{DebridError, ResponseIssue},
    model::{
        AccountStatus, AddMode, CacheStatus, CachedFile, FileId, InfoHash, MediaLink, ProviderKind,
        Torrent, TorrentFile, TorrentId, TorrentSource, TorrentState, WaitFor,
    },
    selector::{EpisodeFileSelector, FileSelector},
    torbox_link::{LinkPoll, TORBOX_API, TorBoxLink, poll_torbox_link, start_torbox_link},
};

#[async_trait]
pub trait DebridProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    async fn account_status(&self) -> Result<AccountStatus, DebridError>;
    async fn check_cache(&self, hashes: &[InfoHash]) -> Result<Vec<CacheStatus>, DebridError>;
    async fn add(&self, source: TorrentSource<'_>, mode: AddMode)
    -> Result<TorrentId, DebridError>;
    async fn poll(&self, id: &TorrentId) -> Result<Torrent, DebridError>;
    async fn select_files(&self, torrent: &Torrent, files: &[FileId]) -> Result<(), DebridError>;
    async fn file_link(&self, id: &TorrentId, file: &FileId) -> Result<MediaLink, DebridError>;
    async fn delete(&self, id: &TorrentId) -> Result<(), DebridError>;
}

pub fn connect(
    provider: ProviderKind,
    client: ScopedClient,
    secrets: Arc<dyn SecretStore>,
    secret_id: SecretId,
) -> Box<dyn DebridProvider> {
    let base = match provider {
        ProviderKind::TorBox => "https://api.torbox.app/v1/api",
        ProviderKind::RealDebrid => "https://api.real-debrid.com/rest/1.0",
        ProviderKind::AllDebrid => "https://api.alldebrid.com",
        ProviderKind::Premiumize => "https://www.premiumize.me/api",
    };

    connect_at(
        provider,
        client,
        secrets,
        secret_id,
        Url::parse(base).expect("provider base URL"),
    )
}

pub fn connect_at(
    provider: ProviderKind,
    client: ScopedClient,
    secrets: Arc<dyn SecretStore>,
    secret_id: SecretId,
    base: Url,
) -> Box<dyn DebridProvider> {
    let http = Http::new(provider, client, secrets, secret_id, base);

    match provider {
        ProviderKind::TorBox => Box::new(TorBox(http)),
        ProviderKind::RealDebrid => Box::new(RealDebrid(http)),
        ProviderKind::AllDebrid => Box::new(AllDebrid(http)),
        ProviderKind::Premiumize => Box::new(Premiumize(http)),
    }
}

pub async fn wait_for_torrent(
    provider: &dyn DebridProvider,
    id: &TorrentId,
    goal: WaitFor,
    timeout: Duration,
) -> Result<Torrent, DebridError> {
    tokio::time::timeout(timeout, async {
        let mut backoff = Duration::from_secs(1);

        loop {
            let retry_after = match provider.poll(id).await {
                Ok(torrent) => match torrent.state {
                    TorrentState::AwaitingFileSelection if goal == WaitFor::Ready => {
                        return Err(DebridError::SelectionRequired { id: id.clone() });
                    }
                    TorrentState::Failed => {
                        return Err(DebridError::TransferFailed { id: id.clone() });
                    }
                    TorrentState::Ready => return Ok(torrent),
                    _ if goal == WaitFor::Files && !torrent.files.is_empty() => return Ok(torrent),
                    _ => None,
                },
                Err(DebridError::RateLimited { retry_after, .. })
                | Err(DebridError::ProviderOutage { retry_after, .. }) => retry_after,
                Err(DebridError::Network { .. } | DebridError::RequestTimeout { .. }) => None,
                Err(error) => return Err(error),
            };

            tokio::time::sleep(backoff.max(retry_after.unwrap_or_default())).await;
            backoff = (backoff * 2).min(Duration::from_secs(10));
        }
    })
    .await
    .map_err(|_| DebridError::PollTimeout {
        id: id.clone(),
        goal,
    })?
}
