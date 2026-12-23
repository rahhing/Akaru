use std::collections::HashMap;

use async_trait::async_trait;
use serde::{Deserialize, de::IgnoredAny};
use serde_json::json;

use crate::{
    AccountStatus, AddMode, CacheStatus, CachedFile, DebridError, DebridProvider, FileId, InfoHash,
    MediaLink, ProviderKind, ResponseIssue, TORBOX_API, Torrent, TorrentFile, TorrentId,
    TorrentSource, TorrentState,
    http::{Body, Http, KeyPlacement, Part, Request},
    model::iso_timestamp,
    rate::MINUTE,
    rules::{Code, Failure, Refusal, Reply, Rules, numeric, wrapped},
};

pub(crate) const RULES: Rules = Rules {
    base: TORBOX_API,
    windows: &[(300, MINUTE)],
    open: |http| Box::new(TorBox(http)),
    valid_id: numeric,
    read: |_, document| Reply {
        success: document["success"].as_bool(),
        code: document["error"].as_str().map(Code::Text),
    },
    data: wrapped,
    classify,
};

fn classify(refusal: &Refusal<'_>) -> Option<Failure> {
    let Some(Code::Text(code)) = refusal.code else {
        return None;
    };

    Some(match code {
        "NO_AUTH" | "BAD_TOKEN" | "AUTH_ERROR" => Failure::Authentication,
        "MONTHLY_LIMIT"
        | "COOLDOWN_LIMIT"
        | "ACTIVE_LIMIT"
        | "DOWNLOAD_TOO_LARGE"
        | "DOWNLOAD_LIMIT_REACHED"
        | "DAILY_BANDWIDTH_LIMIT_EXCEEDED"
        | "AIRLOCK_LIMIT_REACHED" => Failure::Quota,
        "DOWNLOAD_NOT_CACHED" => Failure::NotCached,
        "BOZO_TORRENT" | "BOZO_FILE" | "UNSUPPORTED_SITE" => Failure::UnsupportedFile,
        "ITEM_NOT_FOUND" => Failure::NotFound,
        "DUPLICATE_ITEM" => Failure::DuplicateTransfer,
        "RATE_LIMIT_EXCEEDED" => Failure::RateLimited,
        _ => return None,
    })
}

pub(crate) struct TorBox(Http);

#[async_trait]
impl DebridProvider for TorBox {
    fn kind(&self) -> ProviderKind {
        ProviderKind::TorBox
    }

    fn adds_only_cached(&self) -> bool {
        true
    }

    async fn account_status(&self) -> Result<AccountStatus, DebridError> {
        let response: Account = self.0.get(&["user", "me"], &[]).await?;

        Ok(AccountStatus {
            premium: response.plan > 0,
            premium_until: response
                .premium_expires_at
                .as_deref()
                .and_then(iso_timestamp),
            quota_used: None,
        })
    }

    async fn check_cache(&self, hashes: &[InfoHash]) -> Result<Vec<CacheStatus>, DebridError> {
        let mut results = Vec::with_capacity(hashes.len());

        for batch in hashes.chunks(100) {
            let hash_list = batch
                .iter()
                .map(InfoHash::as_str)
                .collect::<Vec<_>>()
                .join(",");
            let response: Vec<CacheEntry> = self
                .0
                .get(
                    &["torrents", "checkcached"],
                    &[
                        ("hash", &hash_list),
                        ("format", "list"),
                        ("list_files", "true"),
                    ],
                )
                .await?;
            let hits: HashMap<_, _> = response
                .into_iter()
                .map(|hit| {
                    (
                        hit.hash.to_ascii_lowercase(),
                        CacheStatus::Hit {
                            name: hit.name,
                            size: hit.size,
                            files: hit
                                .files
                                .unwrap_or_default()
                                .into_iter()
                                .map(|file| CachedFile {
                                    path: file.name,
                                    size: file.size,
                                })
                                .collect(),
                        },
                    )
                })
                .collect();

            results.extend(batch.iter().map(|hash| {
                hits.get(hash.as_str())
                    .cloned()
                    .unwrap_or(CacheStatus::Miss)
            }));
        }

        Ok(results)
    }

    async fn add(
        &self,
        source: TorrentSource<'_>,
        mode: AddMode,
    ) -> Result<TorrentId, DebridError> {
        source.validate(self, mode)?;

        let mut parts = vec![match source {
            TorrentSource::Magnet(magnet) => Part::Field("magnet", magnet),
            TorrentSource::File(bytes) => Part::File("file", bytes),
        }];

        if mode == AddMode::CachedOnly {
            parts.push(Part::Field("add_only_if_cached", "true"));
        }

        let response: Created = self
            .0
            .request(Request {
                body: Some(Body::multipart(&parts)),
                creating: true,
                ..Request::new("POST", &["torrents", "createtorrent"])
            })
            .await?;

        self.0.torrent_id(response.torrent_id.to_string())
    }

    async fn poll(&self, id: &TorrentId) -> Result<Torrent, DebridError> {
        let value = id.for_provider(self.kind())?;
        let response: TorrentDetails = self
            .0
            .get(
                &["torrents", "mylist"],
                &[("id", value), ("bypass_cache", "true")],
            )
            .await?;

        self.0.check_id(id, &response.id.to_string())?;

        let state = match response.download_state.as_str() {
            _ if response.download_finished && response.download_present => TorrentState::Ready,
            "completed" | "cached" => TorrentState::Ready,
            "metaDL" => TorrentState::FetchingMetadata,
            "downloading" | "forcedDL" => TorrentState::Downloading,
            "uploading" | "checkingResumeData" | "checkingDL" | "checkingUP" | "moving" => {
                TorrentState::Processing
            }
            "queued" | "queuedDL" | "queuedUP" => TorrentState::Queued,
            "stalled" | "stalled (no seeds)" | "stalledDL" => TorrentState::Stalled,
            "paused" | "pausedDL" | "stoppedDL" => TorrentState::Paused,
            "error" | "failed" | "missingFiles" => TorrentState::Failed,
            _ => TorrentState::Unknown,
        };

        Ok(Torrent {
            id: id.clone(),
            name: response.name,
            hash: response
                .hash
                .as_deref()
                .and_then(|hash| InfoHash::new(hash).ok()),
            state,
            progress: response.progress.map(|value| value.clamp(0.0, 1.0)),
            files: response
                .files
                .unwrap_or_default()
                .into_iter()
                .map(|file| TorrentFile {
                    id: FileId::new(file.id.to_string()),
                    path: file.name,
                    size: file.size,
                    selected: None,
                })
                .collect(),
        })
    }

    async fn select_files(&self, torrent: &Torrent, files: &[FileId]) -> Result<(), DebridError> {
        torrent.validate_selection(self.kind(), files)
    }

    async fn file_link(&self, id: &TorrentId, file: &FileId) -> Result<MediaLink, DebridError> {
        let value = id.for_provider(self.kind())?;

        if file.as_str().parse::<u64>().is_err()
            || !file.as_str().bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(DebridError::FileNotFound {
                id: id.clone(),
                file: file.clone(),
            });
        }

        let response: String = self
            .0
            .request(Request {
                query: &[
                    ("torrent_id", value),
                    ("file_id", file.as_str()),
                    ("redirect", "false"),
                    ("append_name", "true"),
                ],
                key: KeyPlacement::Query("token"),
                ..Request::new("GET", &["torrents", "requestdl"])
            })
            .await?;
        let link = MediaLink::new(self.kind(), &response)?;

        if link.url().path().ends_with("/torrents/requestdl") {
            return Err(self.0.invalid(ResponseIssue::InvalidMediaUrl));
        }

        Ok(link)
    }

    async fn delete(&self, id: &TorrentId) -> Result<(), DebridError> {
        let value: u64 = id
            .for_provider(self.kind())?
            .parse()
            .expect("numeric TorBox ID");
        let body = Body::raw(
            "application/json",
            json!({
                "torrent_id": value, "operation": "delete"
            })
            .to_string()
            .into_bytes(),
        );

        self.0
            .post::<IgnoredAny>(&["torrents", "controltorrent"], body)
            .await?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Account {
    plan: u32,
    premium_expires_at: Option<String>,
}

#[derive(Deserialize)]
struct Created {
    torrent_id: u64,
}

#[derive(Deserialize)]
struct TorrentDetails {
    id: u64,
    name: String,
    hash: Option<String>,
    download_state: String,
    #[serde(default)]
    download_finished: bool,
    #[serde(default)]
    download_present: bool,
    progress: Option<f64>,
    files: Option<Vec<TorBoxFile>>,
}

#[derive(Deserialize)]
struct TorBoxFile {
    id: u64,
    name: String,
    size: u64,
}

#[derive(Deserialize)]
struct CacheEntry {
    hash: String,
    name: Option<String>,
    size: Option<u64>,
    files: Option<Vec<CacheFile>>,
}

#[derive(Deserialize)]
struct CacheFile {
    name: String,
    size: u64,
}
