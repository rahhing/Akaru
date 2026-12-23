use async_trait::async_trait;
use serde::{Deserialize, de::IgnoredAny};

use crate::{
    AccountStatus, AddMode, CacheStatus, DebridError, DebridProvider, FileId, InfoHash, MediaLink,
    ProviderKind, ResponseIssue, Torrent, TorrentFile, TorrentId, TorrentSource, TorrentState,
    http::{Body, Http, Part},
    model::unix_seconds,
    rate::{MINUTE, SECOND},
    rules::{Code, Failure, Refusal, Reply, Rules, numeric, status_mark, wrapped},
};

pub(crate) const RULES: Rules = Rules {
    base: "https://api.alldebrid.com",
    windows: &[(12, SECOND), (600, MINUTE)],
    open: |http| Box::new(AllDebrid(http)),
    valid_id: numeric,
    read: |_, document| Reply {
        success: status_mark(document),
        code: document["error"]["code"].as_str().map(Code::Text),
    },
    data: wrapped,
    classify,
};

fn classify(refusal: &Refusal<'_>) -> Option<Failure> {
    let named = match refusal.code {
        Some(Code::Text(code)) => classify_code(code),
        _ => None,
    };
    let overloaded = refusal.status == 503 && refusal.retry_after.is_some();

    named.or(overloaded.then_some(Failure::RateLimited))
}

fn classify_code(code: &str) -> Option<Failure> {
    Some(match code {
        "AUTH_MISSING_APIKEY" | "AUTH_BAD_APIKEY" => Failure::Authentication,
        "AUTH_BLOCKED" | "AUTH_USER_BANNED" | "MAGNET_MUST_BE_PREMIUM" => Failure::PermissionDenied,
        "LINK_TOO_MANY_DOWNLOADS"
        | "LINK_HOST_LIMIT_REACHED"
        | "FREE_TRIAL_LIMIT_REACHED"
        | "MAGNET_TOO_MANY_ACTIVE"
        | "MAGNET_TOO_MANY"
        | "MAGNET_TOO_LARGE" => Failure::Quota,
        "MAGNET_INVALID_FILE" | "LINK_NOT_SUPPORTED" | "LINK_HOST_NOT_SUPPORTED" => {
            Failure::UnsupportedFile
        }
        "MAGNET_INVALID_ID" | "LINK_DOWN" => Failure::NotFound,
        "MAGNET_NO_SERVER"
        | "LINK_HOST_UNAVAILABLE"
        | "LINK_TEMPORARY_UNAVAILABLE"
        | "LINK_HOST_FULL" => Failure::ProviderOutage,
        _ => return None,
    })
}

pub(crate) struct AllDebrid(Http);

#[async_trait]
impl DebridProvider for AllDebrid {
    fn kind(&self) -> ProviderKind {
        ProviderKind::AllDebrid
    }

    async fn account_status(&self) -> Result<AccountStatus, DebridError> {
        let response: User = self.0.get(&["v4", "user"], &[]).await?;

        Ok(AccountStatus {
            premium: response.user.is_premium,
            premium_until: response
                .user
                .premium_until
                .filter(|&value| value > 0)
                .map(unix_seconds),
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

        let response: Uploaded = match source {
            TorrentSource::Magnet(magnet) => {
                self.0
                    .post(
                        &["v4", "magnet", "upload"],
                        Body::multipart(&[Part::Field("magnets[]", magnet)]),
                    )
                    .await?
            }
            TorrentSource::File(bytes) => {
                self.0
                    .post(
                        &["v4", "magnet", "upload", "file"],
                        Body::multipart(&[Part::File("files[]", bytes)]),
                    )
                    .await?
            }
        };

        let mut entries = match response {
            Uploaded::Magnets { magnets } => magnets,
            Uploaded::Files { files } => files,
        };

        let entry = entries
            .pop()
            .filter(|_| entries.is_empty())
            .ok_or_else(|| self.0.invalid(ResponseIssue::UnexpectedData))?;

        if let Some(error) = entry.error {
            return Err(self.0.item_error(&error.code));
        }

        let id = entry
            .id
            .ok_or_else(|| self.0.invalid(ResponseIssue::InvalidTorrentId))?;

        self.0.torrent_id(id.to_string())
    }

    async fn poll(&self, id: &TorrentId) -> Result<Torrent, DebridError> {
        let response = self.details(id).await?;
        let state = response.state();

        let files = if state == TorrentState::Ready {
            match response.files {
                Some(files) => flatten(files),
                None => self.files(id).await?,
            }
        } else {
            Vec::new()
        };

        Ok(Torrent {
            id: id.clone(),
            name: response.filename,
            hash: response
                .hash
                .as_deref()
                .and_then(|hash| InfoHash::new(hash).ok()),
            state,
            progress: if state == TorrentState::Ready {
                Some(1.0)
            } else {
                response
                    .downloaded
                    .zip(response.size)
                    .filter(|&(_, size)| size > 0)
                    .map(|(downloaded, size)| (downloaded as f64 / size as f64).min(1.0))
            },
            files: files
                .into_iter()
                .map(|entry| TorrentFile {
                    id: FileId::new(entry.path.clone()),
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
        let entry = self
            .files(id)
            .await?
            .into_iter()
            .find(|entry| entry.path == file.as_str())
            .ok_or_else(|| DebridError::FileNotFound {
                id: id.clone(),
                file: file.clone(),
            })?;
        let restricted = entry.link.ok_or(DebridError::UnsupportedFile {
            provider: self.kind(),
        })?;
        let response: Unlocked = self
            .0
            .post(
                &["v4", "link", "unlock"],
                Body::multipart(&[Part::Field("link", &restricted)]),
            )
            .await?;

        MediaLink::new(self.kind(), &response.link)
    }

    async fn delete(&self, id: &TorrentId) -> Result<(), DebridError> {
        let value = id.for_provider(self.kind())?;

        self.0
            .post::<IgnoredAny>(
                &["v4", "magnet", "delete"],
                Body::multipart(&[Part::Field("id", value)]),
            )
            .await?;

        Ok(())
    }
}

impl AllDebrid {
    async fn details(&self, id: &TorrentId) -> Result<MagnetStatus, DebridError> {
        let value = id.for_provider(self.kind())?;
        let response: StatusResponse = self
            .0
            .post(
                &["v4.1", "magnet", "status"],
                Body::multipart(&[Part::Field("id", value)]),
            )
            .await?;

        let magnet = match response.magnets {
            MagnetStatuses::One(magnet) => magnet,
            MagnetStatuses::Many(magnets) => magnets
                .into_iter()
                .find(|magnet| magnet.id.to_string() == value)
                .ok_or(DebridError::NotFound {
                    provider: self.kind(),
                })?,
        };

        self.0.check_id(id, &magnet.id.to_string())?;
        Ok(magnet)
    }

    async fn files(&self, id: &TorrentId) -> Result<Vec<MagnetFile>, DebridError> {
        let value = id.for_provider(self.kind())?;
        let response: FilesResponse = self
            .0
            .post(
                &["v4", "magnet", "files"],
                Body::multipart(&[Part::Field("id[]", value)]),
            )
            .await?;

        let magnet = response
            .magnets
            .into_iter()
            .find(|magnet| magnet.id.to_string() == value)
            .ok_or(DebridError::NotFound {
                provider: self.kind(),
            })?;

        if let Some(error) = magnet.error {
            return Err(self.0.item_error(&error.code));
        }

        Ok(flatten(magnet.files.unwrap_or_default()))
    }
}

#[derive(Deserialize)]
struct User {
    user: Account,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    is_premium: bool,
    premium_until: Option<i64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Uploaded {
    Magnets { magnets: Vec<Upload> },
    Files { files: Vec<Upload> },
}

#[derive(Deserialize)]
struct Upload {
    id: Option<u64>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
}

#[derive(Deserialize)]
struct StatusResponse {
    magnets: MagnetStatuses,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum MagnetStatuses {
    One(MagnetStatus),
    Many(Vec<MagnetStatus>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MagnetStatus {
    id: u64,
    filename: String,
    hash: Option<String>,
    size: Option<u64>,
    downloaded: Option<u64>,
    status_code: u8,
    files: Option<Vec<FileNode>>,
}

impl MagnetStatus {
    fn state(&self) -> TorrentState {
        match self.status_code {
            0 => TorrentState::Queued,
            1 => TorrentState::Downloading,
            2 | 3 => TorrentState::Processing,
            4 => TorrentState::Ready,
            5..=15 => TorrentState::Failed,
            _ => TorrentState::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct FilesResponse {
    magnets: Vec<FilesResult>,
}

#[derive(Deserialize)]
struct FilesResult {
    #[serde(deserialize_with = "magnet_id")]
    id: u64,
    files: Option<Vec<FileNode>>,
    error: Option<ApiError>,
}

fn magnet_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum WireId {
        Number(u64),
        String(String),
    }

    match WireId::deserialize(deserializer)? {
        WireId::Number(value) => Ok(value),
        WireId::String(value) => value.parse().map_err(serde::de::Error::custom),
    }
}

#[derive(Deserialize)]
struct FileNode {
    #[serde(rename = "n")]
    name: String,
    #[serde(rename = "s")]
    size: Option<u64>,
    #[serde(rename = "l")]
    link: Option<String>,
    #[serde(rename = "e")]
    entries: Option<Vec<FileNode>>,
}

struct MagnetFile {
    path: String,
    size: u64,
    link: Option<String>,
}

fn flatten(nodes: Vec<FileNode>) -> Vec<MagnetFile> {
    fn descend(nodes: Vec<FileNode>, prefix: &str, files: &mut Vec<MagnetFile>) {
        for node in nodes {
            let path = format!("{prefix}{}", node.name);

            if let Some(entries) = node.entries {
                descend(entries, &format!("{path}/"), files);
            } else if let Some(size) = node.size {
                files.push(MagnetFile {
                    path,
                    size,
                    link: node.link,
                });
            }
        }
    }

    let mut files = Vec::new();

    descend(nodes, "", &mut files);
    files
}

#[derive(Deserialize)]
struct Unlocked {
    link: String,
}
