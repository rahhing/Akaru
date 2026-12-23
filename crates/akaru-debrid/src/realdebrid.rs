use async_trait::async_trait;
use serde::{Deserialize, de::IgnoredAny};

use crate::{
    AccountStatus, AddMode, CacheStatus, DebridError, DebridProvider, FileId, InfoHash, MediaLink,
    ProviderKind, Torrent, TorrentFile, TorrentId, TorrentSource, TorrentState,
    http::{Body, Http, Request},
    model::iso_timestamp,
    rate::MINUTE,
    rules::{Code, Failure, Refusal, Reply, Rules},
};

pub(crate) const RULES: Rules = Rules {
    base: "https://api.real-debrid.com/rest/1.0",
    windows: &[(250, MINUTE)],
    open: |http| Box::new(RealDebrid(http)),
    valid_id: |id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    },
    read: |response, document| Reply {
        success: Some(response.is_success()),
        code: document["error_code"].as_i64().map(Code::Number),
    },
    data: |document| document,
    classify,
};

fn classify(refusal: &Refusal<'_>) -> Option<Failure> {
    let Some(Code::Number(code)) = refusal.code else {
        return None;
    };

    Some(match code {
        8 | 10..=13 => Failure::Authentication,
        9 | 14 | 15 | 20 | 22 => Failure::PermissionDenied,
        18 | 21 | 23 | 29 | 36 => Failure::Quota,
        16 | 26 | 28 | 30 | 35 => Failure::UnsupportedFile,
        7 | 24 => Failure::NotFound,
        33 => Failure::DuplicateTransfer,
        5 | 34 => Failure::RateLimited,
        -1 | 6 | 17 | 19 | 25 => Failure::ProviderOutage,
        _ => return None,
    })
}

pub(crate) struct RealDebrid(Http);

#[async_trait]
impl DebridProvider for RealDebrid {
    fn kind(&self) -> ProviderKind {
        ProviderKind::RealDebrid
    }

    fn selects_every_video(&self) -> bool {
        true
    }

    async fn account_status(&self) -> Result<AccountStatus, DebridError> {
        let response: Account = self.0.get(&["user"], &[]).await?;

        Ok(AccountStatus {
            premium: response.kind == "premium",
            premium_until: response.expiration.as_deref().and_then(iso_timestamp),
            quota_used: None,
        })
    }

    async fn check_cache(&self, hashes: &[InfoHash]) -> Result<Vec<CacheStatus>, DebridError> {
        Ok(vec![CacheStatus::Unsupported; hashes.len()])
    }

    async fn add(
        &self,
        source: TorrentSource<'_>,
        mode: AddMode,
    ) -> Result<TorrentId, DebridError> {
        source.validate(self, mode)?;

        let response: Created = match source {
            TorrentSource::Magnet(magnet) => {
                self.0
                    .post(&["torrents", "addMagnet"], Body::form([("magnet", magnet)]))
                    .await?
            }
            TorrentSource::File(bytes) => {
                self.0
                    .request(Request {
                        body: Some(Body::raw("application/x-bittorrent", bytes.to_vec())),
                        ..Request::new("PUT", &["torrents", "addTorrent"])
                    })
                    .await?
            }
        };

        self.0.torrent_id(response.id)
    }

    async fn poll(&self, id: &TorrentId) -> Result<Torrent, DebridError> {
        let response = self.details(id).await?;
        let state = response.state();

        Ok(Torrent {
            id: id.clone(),
            name: response.filename,
            hash: response
                .hash
                .as_deref()
                .and_then(|hash| InfoHash::new(hash).ok()),
            state,
            progress: response
                .progress
                .map(|value| (value / 100.0).clamp(0.0, 1.0)),
            files: response
                .files
                .into_iter()
                .map(|file| TorrentFile {
                    id: FileId::new(file.id.to_string()),
                    path: file.path,
                    size: file.bytes,
                    selected: Some(file.selected == 1),
                })
                .collect(),
        })
    }

    async fn select_files(&self, torrent: &Torrent, files: &[FileId]) -> Result<(), DebridError> {
        torrent.validate_selection(self.kind(), files)?;

        if torrent.state != TorrentState::AwaitingFileSelection {
            if files.iter().all(|file| {
                torrent
                    .files
                    .iter()
                    .any(|entry| entry.id == *file && entry.selected == Some(true))
            }) {
                return Ok(());
            }

            return Err(DebridError::SelectionUnavailable {
                id: torrent.id.clone(),
            });
        }

        let mut selection = files
            .iter()
            .map(|file| {
                file.as_str()
                    .parse::<u64>()
                    .map_err(|_| DebridError::FileNotFound {
                        id: torrent.id.clone(),
                        file: file.clone(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;

        selection.sort_unstable();
        selection.dedup();

        let value = selection
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");

        let status = self
            .0
            .post_status(
                &["torrents", "selectFiles", torrent.id.as_str()],
                Body::form([("files", value.as_str())]),
            )
            .await?;

        if status == 202 {
            let current = self.details(&torrent.id).await?;

            if !selection.iter().all(|id| {
                current
                    .files
                    .iter()
                    .any(|entry| entry.id == *id && entry.selected == 1)
            }) {
                return Err(DebridError::SelectionUnavailable {
                    id: torrent.id.clone(),
                });
            }
        }

        Ok(())
    }

    async fn file_link(&self, id: &TorrentId, file: &FileId) -> Result<MediaLink, DebridError> {
        let details = self.details(id).await?;

        details.state().require_ready(id)?;

        let file_number = file.as_str().parse::<u64>().ok();
        let requested = details
            .files
            .iter()
            .find(|entry| Some(entry.id) == file_number)
            .ok_or_else(|| DebridError::FileNotFound {
                id: id.clone(),
                file: file.clone(),
            })?;

        if requested.selected != 1 {
            return Err(DebridError::FileNotSelected {
                id: id.clone(),
                file: file.clone(),
            });
        }

        let mut selected = details.files.iter().filter(|entry| entry.selected == 1);

        let selected_count = selected.clone().count();

        if selected_count != details.links.len() {
            return Err(DebridError::UnsupportedFile {
                provider: self.kind(),
            });
        }

        let position = selected
            .position(|entry| entry.id == requested.id)
            .expect("requested file is selected");
        let response: Unrestricted = self
            .0
            .post(
                &["unrestrict", "link"],
                Body::form([("link", details.links[position].as_str())]),
            )
            .await?;

        MediaLink::new(self.kind(), &response.download)
    }

    async fn delete(&self, id: &TorrentId) -> Result<(), DebridError> {
        let value = id.for_provider(self.kind())?;

        self.0
            .request::<IgnoredAny>(Request::new("DELETE", &["torrents", "delete", value]))
            .await?;
        Ok(())
    }
}

impl RealDebrid {
    async fn details(&self, id: &TorrentId) -> Result<TorrentDetails, DebridError> {
        let value = id.for_provider(self.kind())?;
        let response: TorrentDetails = self.0.get(&["torrents", "info", value], &[]).await?;

        self.0.check_id(id, &response.id)?;
        Ok(response)
    }
}

#[derive(Deserialize)]
struct Account {
    #[serde(rename = "type")]
    kind: String,
    expiration: Option<String>,
}

#[derive(Deserialize)]
struct Created {
    id: String,
}

#[derive(Deserialize)]
struct TorrentDetails {
    id: String,
    filename: String,
    hash: Option<String>,
    status: String,
    progress: Option<f64>,
    #[serde(default)]
    files: Vec<RealDebridFile>,
    #[serde(default)]
    links: Vec<String>,
}

impl TorrentDetails {
    fn state(&self) -> TorrentState {
        match self.status.as_str() {
            "magnet_conversion" => TorrentState::FetchingMetadata,
            "waiting_files_selection" => TorrentState::AwaitingFileSelection,
            "queued" => TorrentState::Queued,
            "downloading" => TorrentState::Downloading,
            "compressing" | "uploading" => TorrentState::Processing,
            "downloaded" => TorrentState::Ready,
            "paused" => TorrentState::Paused,
            "magnet_error" | "error" | "virus" | "dead" => TorrentState::Failed,
            _ => TorrentState::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct RealDebridFile {
    id: u64,
    path: String,
    bytes: u64,
    selected: u8,
}

#[derive(Deserialize)]
struct Unrestricted {
    download: String,
}
