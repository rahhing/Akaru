use std::collections::HashSet;

use async_trait::async_trait;
use serde::{Deserialize, de::IgnoredAny};

use crate::{
    AccountStatus, AddMode, CacheStatus, DebridError, DebridProvider, FileId, InfoHash, MediaLink,
    ProviderKind, ResponseIssue, Torrent, TorrentFile, TorrentId, TorrentSource, TorrentState,
    http::{Body, Http, Part},
    model::{premium_active, unix_seconds},
    rules::{Code, Failure, Refusal, Reply, Rules, status_mark},
};

pub(crate) const RULES: Rules = Rules {
    base: "https://www.premiumize.me/api",
    windows: &[],
    open: |http| Box::new(Premiumize(http)),
    valid_id: |id| !id.trim().is_empty(),
    read: |_, document| Reply {
        success: status_mark(document),
        code: document["code"].as_str().map(Code::Text),
    },
    data: |document| document,
    classify,
};

fn classify(refusal: &Refusal<'_>) -> Option<Failure> {
    let Some(Code::Text(code)) = refusal.code else {
        return None;
    };

    Some(match code {
        "authentication_failed" => Failure::Authentication,
        "permission_denied" => Failure::PermissionDenied,
        "service_limit_reached" | "account_limit_reached" => Failure::Quota,
        "service_unsupported" => Failure::UnsupportedFile,
        "not_found" => Failure::NotFound,
        "rate_limit_reached" => Failure::RateLimited,
        "service_down" | "transient_error" | "link_generation_failed" => Failure::ProviderOutage,
        _ => return None,
    })
}

pub(crate) struct Premiumize(Http);

#[async_trait]
impl DebridProvider for Premiumize {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Premiumize
    }

    async fn account_status(&self) -> Result<AccountStatus, DebridError> {
        let response: Account = self.0.get(&["account", "info"], &[]).await?;
        let premium_until = response
            .premium_until
            .filter(|&value| value > 0)
            .map(unix_seconds);

        Ok(AccountStatus {
            premium: premium_active(premium_until),
            premium_until,
            quota_used: response.limit_used,
        })
    }

    async fn check_cache(&self, hashes: &[InfoHash]) -> Result<Vec<CacheStatus>, DebridError> {
        let mut results = Vec::with_capacity(hashes.len());

        for batch in hashes.chunks(100) {
            let response: CacheResponse = self
                .0
                .post(
                    &["cache", "check"],
                    Body::form(batch.iter().map(|hash| ("items[]", hash.magnet()))),
                )
                .await?;

            if response.response.len() != batch.len() {
                return Err(self.0.invalid(ResponseIssue::CacheResultCount));
            }

            results.extend(
                response
                    .response
                    .into_iter()
                    .enumerate()
                    .map(|(index, hit)| {
                        if hit {
                            CacheStatus::Hit {
                                name: response.filename.get(index).cloned().flatten(),
                                size: response
                                    .filesize
                                    .get(index)
                                    .and_then(|size| size.as_ref()?.bytes()),
                                files: Vec::new(),
                            }
                        } else {
                            CacheStatus::Miss
                        }
                    }),
            );
        }

        Ok(results)
    }

    async fn add(
        &self,
        source: TorrentSource<'_>,
        mode: AddMode,
    ) -> Result<TorrentId, DebridError> {
        source.validate(self, mode)?;

        let body = match source {
            TorrentSource::Magnet(magnet) => Body::form([("src", magnet)]),
            TorrentSource::File(bytes) => Body::multipart(&[Part::File("src", bytes)]),
        };
        let response: Created = self.0.post(&["transfer", "create"], body).await?;

        self.0.torrent_id(response.id)
    }

    async fn poll(&self, id: &TorrentId) -> Result<Torrent, DebridError> {
        let transfer = self.transfer(id).await?;
        let state = transfer.state();

        let files = if state == TorrentState::Ready {
            self.files(&transfer).await?
        } else {
            Vec::new()
        };

        Ok(Torrent {
            id: id.clone(),
            name: transfer.name,
            hash: None,
            state,
            progress: transfer.progress.map(|value| value.clamp(0.0, 1.0)),
            files: files
                .into_iter()
                .map(|entry| TorrentFile {
                    id: FileId::new(entry.id),
                    path: entry.path,
                    size: entry.size,
                    selected: None,
                })
                .collect(),
        })
    }

    async fn select_files(&self, torrent: &Torrent, files: &[FileId]) -> Result<(), DebridError> {
        torrent.validate_selection(self.kind(), files)
    }

    async fn file_link(&self, id: &TorrentId, file: &FileId) -> Result<MediaLink, DebridError> {
        let transfer = self.transfer(id).await?;

        transfer.state().require_ready(id)?;

        let entry = self
            .files(&transfer)
            .await?
            .into_iter()
            .find(|entry| entry.id == file.as_str())
            .ok_or_else(|| DebridError::FileNotFound {
                id: id.clone(),
                file: file.clone(),
            })?;
        let link = entry.link.ok_or(DebridError::UnsupportedFile {
            provider: self.kind(),
        })?;

        MediaLink::new(self.kind(), &link)
    }

    async fn delete(&self, id: &TorrentId) -> Result<(), DebridError> {
        let value = id.for_provider(self.kind())?;

        self.0
            .post::<IgnoredAny>(&["transfer", "delete"], Body::form([("id", value)]))
            .await?;
        Ok(())
    }
}

impl Premiumize {
    async fn transfer(&self, id: &TorrentId) -> Result<Transfer, DebridError> {
        let value = id.for_provider(self.kind())?;
        let response: Transfers = self.0.get(&["transfer", "list"], &[]).await?;

        response
            .transfers
            .into_iter()
            .find(|transfer| transfer.id == value)
            .ok_or(DebridError::NotFound {
                provider: self.kind(),
            })
    }

    async fn files(&self, transfer: &Transfer) -> Result<Vec<CloudFile>, DebridError> {
        if let Some(id) = transfer.file_id.as_deref().filter(|id| !id.is_empty()) {
            let response: FileDetails = self.0.get(&["item", "details"], &[("id", id)]).await?;

            if response.id != id {
                return Err(self.0.invalid(ResponseIssue::UnexpectedData));
            }

            return Ok(vec![CloudFile {
                id: response.id,
                path: response.name,
                size: response.size,
                link: response.link,
            }]);
        }

        let Some(id) = transfer.folder_id.as_deref().filter(|id| !id.is_empty()) else {
            return Ok(Vec::new());
        };

        let mut files = Vec::new();
        let mut folders = vec![(id.to_owned(), String::new())];
        let mut visited = HashSet::new();

        while let Some((id, prefix)) = folders.pop() {
            if !visited.insert(id.clone()) {
                return Err(self.0.invalid(ResponseIssue::FolderCycle));
            }

            let response: Folder = self.0.get(&["folder", "list"], &[("id", &id)]).await?;

            for entry in response.content {
                let path = format!("{prefix}{}", entry.name);

                match entry.kind.as_str() {
                    "folder" => folders.push((entry.id, format!("{path}/"))),
                    "file" => files.push(CloudFile {
                        id: entry.id,
                        path,
                        size: entry
                            .size
                            .ok_or_else(|| self.0.invalid(ResponseIssue::UnexpectedData))?,
                        link: entry.link,
                    }),
                    _ => return Err(self.0.invalid(ResponseIssue::UnexpectedData)),
                }
            }
        }

        Ok(files)
    }
}

#[derive(Deserialize)]
struct Account {
    premium_until: Option<i64>,
    limit_used: Option<f64>,
}

#[derive(Deserialize)]
struct CacheResponse {
    response: Vec<bool>,
    #[serde(default)]
    filename: Vec<Option<String>>,
    #[serde(default)]
    filesize: Vec<Option<WireSize>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireSize {
    Number(u64),
    Text(String),
}

impl WireSize {
    fn bytes(&self) -> Option<u64> {
        match self {
            Self::Number(bytes) => Some(*bytes),
            Self::Text(bytes) => bytes.parse().ok(),
        }
    }
}

#[derive(Deserialize)]
struct Created {
    id: String,
}

#[derive(Deserialize)]
struct Transfers {
    transfers: Vec<Transfer>,
}

#[derive(Deserialize)]
struct Transfer {
    id: String,
    name: String,
    status: String,
    progress: Option<f64>,
    file_id: Option<String>,
    folder_id: Option<String>,
}

impl Transfer {
    fn state(&self) -> TorrentState {
        match self.status.as_str() {
            "queued" => TorrentState::Queued,
            "running" => TorrentState::Downloading,
            "finished" | "seeding" => TorrentState::Ready,
            "error" => TorrentState::Failed,
            _ => TorrentState::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct FileDetails {
    id: String,
    name: String,
    size: u64,
    link: Option<String>,
}

#[derive(Deserialize)]
struct Folder {
    content: Vec<FolderEntry>,
}

#[derive(Deserialize)]
struct FolderEntry {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: Option<u64>,
    link: Option<String>,
}

struct CloudFile {
    id: String,
    path: String,
    size: u64,
    link: Option<String>,
}
