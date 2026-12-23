use std::{fmt, time::SystemTime};

use akaru_types::Timestamp;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use url::Url;

use crate::{DebridError, ResponseIssue};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ProviderKind {
    TorBox,
    RealDebrid,
    AllDebrid,
    Premiumize,
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TorBox => "TorBox",
            Self::RealDebrid => "Real-Debrid",
            Self::AllDebrid => "AllDebrid",
            Self::Premiumize => "Premiumize",
        })
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct TorrentId {
    provider: ProviderKind,
    value: String,
}

impl TorrentId {
    pub fn new(provider: ProviderKind, value: impl Into<String>) -> Result<Self, DebridError> {
        let value = value.into();
        let valid = match provider {
            ProviderKind::TorBox | ProviderKind::AllDebrid => {
                value.parse::<u64>().is_ok() && value.bytes().all(|byte| byte.is_ascii_digit())
            }
            ProviderKind::RealDebrid => {
                !value.is_empty()
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            }
            ProviderKind::Premiumize => !value.trim().is_empty(),
        };

        if !valid {
            return Err(DebridError::InvalidTorrentId { provider });
        }

        Ok(Self { provider, value })
    }

    pub fn provider(&self) -> ProviderKind {
        self.provider
    }

    pub fn as_str(&self) -> &str {
        &self.value
    }

    pub(crate) fn for_provider(&self, expected: ProviderKind) -> Result<&str, DebridError> {
        if self.provider != expected {
            return Err(DebridError::WrongProvider {
                expected,
                actual: self.provider,
            });
        }

        Ok(&self.value)
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct InfoHash(String);

impl InfoHash {
    pub fn new(value: &str) -> Result<Self, DebridError> {
        if !matches!(value.len(), 40 | 64) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(DebridError::InvalidInfoHash);
        }

        Ok(Self(value.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn magnet(&self) -> String {
        match self.0.len() {
            40 => format!("magnet:?xt=urn:btih:{}", self.0),
            _ => format!("magnet:?xt=urn:btmh:1220{}", self.0),
        }
    }
}

#[derive(Clone, Copy)]
pub enum TorrentSource<'a> {
    Magnet(&'a str),
    File(&'a [u8]),
}

impl TorrentSource<'_> {
    pub(crate) fn validate(self, provider: ProviderKind, mode: AddMode) -> Result<(), DebridError> {
        if mode == AddMode::CachedOnly && provider != ProviderKind::TorBox {
            return Err(DebridError::CachedOnlyUnsupported { provider });
        }

        match self {
            Self::Magnet(magnet) if !magnet.starts_with("magnet:?") => {
                Err(DebridError::InvalidMagnet)
            }
            Self::File([]) => Err(DebridError::UnsupportedFile { provider }),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddMode {
    #[default]
    AllowUncached,
    CachedOnly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccountStatus {
    pub premium: bool,
    pub premium_until: Option<Timestamp>,
    pub quota_used: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheStatus {
    Unsupported,
    Miss,
    Hit {
        name: Option<String>,
        size: Option<u64>,
        files: Vec<CachedFile>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedFile {
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct FileId(String);

impl FileId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentFile {
    pub id: FileId,
    pub path: String,
    pub size: u64,
    pub selected: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Torrent {
    pub id: TorrentId,
    pub name: String,
    pub hash: Option<InfoHash>,
    pub state: TorrentState,
    pub progress: Option<f64>,
    pub files: Vec<TorrentFile>,
}

impl Torrent {
    pub(crate) fn find_file(&self, file: &FileId) -> Result<&TorrentFile, DebridError> {
        self.files
            .iter()
            .find(|candidate| candidate.id == *file)
            .ok_or_else(|| DebridError::FileNotFound {
                id: self.id.clone(),
                file: file.clone(),
            })
    }

    pub(crate) fn validate_selection(
        &self,
        provider: ProviderKind,
        files: &[FileId],
    ) -> Result<(), DebridError> {
        self.id.for_provider(provider)?;

        if files.is_empty() {
            return Err(DebridError::EmptySelection);
        }

        for file in files {
            self.find_file(file)?;
        }

        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TorrentState {
    Queued,
    FetchingMetadata,
    AwaitingFileSelection,
    Downloading,
    Processing,
    Stalled,
    Paused,
    Ready,
    Failed,
    Unknown,
}

impl TorrentState {
    pub(crate) fn require_ready(self, id: &TorrentId) -> Result<(), DebridError> {
        match self {
            Self::Ready => Ok(()),
            Self::Failed => Err(DebridError::TransferFailed { id: id.clone() }),
            _ => Err(DebridError::NotReady { id: id.clone() }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitFor {
    Files,
    Ready,
}

#[derive(Clone, PartialEq, Eq)]
pub struct MediaLink(Url);

impl MediaLink {
    pub fn new(provider: ProviderKind, value: &str) -> Result<Self, DebridError> {
        let invalid = || DebridError::InvalidResponse {
            provider,
            issue: ResponseIssue::InvalidMediaUrl,
        };
        let url = Url::parse(value).map_err(|_| invalid())?;

        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid());
        }

        Ok(Self(url))
    }

    pub fn url(&self) -> &Url {
        &self.0
    }
}

impl fmt::Debug for MediaLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MediaLink([redacted])")
    }
}

pub(crate) fn unix_seconds(seconds: i64) -> Timestamp {
    Timestamp::from_unix_millis(seconds.saturating_mul(1000))
}

pub(crate) fn iso_timestamp(value: &str) -> Option<Timestamp> {
    let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    let millis = i64::try_from(parsed.unix_timestamp_nanos().div_euclid(1_000_000)).ok()?;

    Some(Timestamp::from_unix_millis(millis))
}

pub(crate) fn premium_active(expiry: Option<Timestamp>) -> bool {
    expiry.is_some_and(|timestamp| timestamp > Timestamp::from(SystemTime::now()))
}

#[cfg(test)]
mod tests {
    use crate::ProviderKind;

    #[test]
    fn errors_and_labels_use_the_service_names() {
        let names = [
            ProviderKind::TorBox,
            ProviderKind::RealDebrid,
            ProviderKind::AllDebrid,
            ProviderKind::Premiumize,
        ]
        .map(|provider| provider.to_string());

        assert_eq!(names, ["TorBox", "Real-Debrid", "AllDebrid", "Premiumize"]);
    }
}
