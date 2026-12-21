use std::{io, path::PathBuf};

use akaru_net::FetchError;
use akaru_store::StoreError;
use akaru_types::ServerId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum IoErrorKind {
    NotFound,
    PermissionDenied,
    AlreadyExists,
    StorageFull,
    Interrupted,
    UnexpectedEof,
    InvalidInput,
    InvalidData,
    WriteZero,
    BrokenPipe,
    TimedOut,
    OsError(Option<i32>),
}

impl IoErrorKind {
    pub fn from_io(error: &io::Error) -> Self {
        if error.kind() == io::ErrorKind::StorageFull || error.raw_os_error() == Some(28) {
            return Self::StorageFull;
        }

        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            io::ErrorKind::Interrupted => Self::Interrupted,
            io::ErrorKind::UnexpectedEof => Self::UnexpectedEof,
            io::ErrorKind::InvalidInput => Self::InvalidInput,
            io::ErrorKind::InvalidData => Self::InvalidData,
            io::ErrorKind::WriteZero => Self::WriteZero,
            io::ErrorKind::BrokenPipe => Self::BrokenPipe,
            io::ErrorKind::TimedOut => Self::TimedOut,
            _ => Self::OsError(error.raw_os_error()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum DownloadErrorClass {
    #[error("DNS resolution failed for {host}")]
    DnsFailure { host: String },
    #[error("connection refused by {host}")]
    ConnectionRefused { host: String },
    #[error("authentication required (HTTP 401)")]
    Unauthorized,
    #[error("access forbidden (HTTP 403)")]
    Forbidden,
    #[error("resource not found (HTTP 404)")]
    NotFound,
    #[error("HTTP client error {code}")]
    ClientError { code: u16 },
    #[error("HTTP server error {code}")]
    ServerError { code: u16 },
    #[error("rate limited by server")]
    RateLimited { retry_after_ms: Option<u64> },
    #[error("request timed out")]
    Timeout,
    #[error("network transport interrupted")]
    Transport,
    #[error("invalid download URL")]
    InvalidUrl,
    #[error("unsupported URL scheme")]
    UnsupportedScheme,
    #[error("blocked private address for {host}")]
    BlockedAddress { host: String },
    #[error("invalid HLS playlist")]
    InvalidPlaylist,
    #[error("encrypted HLS streams are not supported")]
    EncryptedHls,
    #[error("checksum mismatch")]
    ChecksumMismatch,
    #[error("invalid storage path")]
    InvalidPath,
    #[error("disk is full")]
    DiskFull,
    #[error("storage I/O failure ({kind:?})")]
    Io { kind: IoErrorKind },
    #[error("no downloadable source available")]
    MissingSource,
    #[error("server {server} is not connected, so its credentials are unavailable")]
    CredentialsUnavailable { server: ServerId },
    #[error("this download source is not supported on this platform")]
    PlatformUnsupported,
}

impl DownloadErrorClass {
    pub fn is_permanent(&self) -> bool {
        matches!(
            self,
            Self::Unauthorized
                | Self::Forbidden
                | Self::NotFound
                | Self::ClientError { .. }
                | Self::InvalidUrl
                | Self::UnsupportedScheme
                | Self::BlockedAddress { .. }
                | Self::InvalidPlaylist
                | Self::EncryptedHls
                | Self::ChecksumMismatch
                | Self::InvalidPath
                | Self::MissingSource
                | Self::PlatformUnsupported
        )
    }

    pub fn from_status(code: u16, retry_after_ms: Option<u64>) -> Self {
        match code {
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            404 => Self::NotFound,
            408 => Self::Timeout,
            429 => Self::RateLimited { retry_after_ms },
            400..=499 => Self::ClientError { code },
            _ => Self::ServerError { code },
        }
    }

    pub fn from_fetch_error(error: &FetchError, host: &str) -> Self {
        match error {
            FetchError::InvalidUrl { .. } => Self::InvalidUrl,
            FetchError::UnsupportedScheme { .. } => Self::UnsupportedScheme,
            FetchError::BlockedAddress { host } => Self::BlockedAddress { host: host.clone() },
            FetchError::Timeout { .. } => Self::Timeout,
            FetchError::Transport { source, .. } => classify_reqwest_error(source, host),
            FetchError::InvalidMethod { .. }
            | FetchError::InvalidHeader { .. }
            | FetchError::RedirectRejected { .. } => Self::InvalidUrl,
            FetchError::BodyTooLarge { .. } | FetchError::ClientBuild(_) | FetchError::Closed => {
                Self::Transport
            }
        }
    }
}

fn classify_reqwest_error(error: &impl std::error::Error, host: &str) -> DownloadErrorClass {
    let mut chain = Vec::new();
    let mut current: Option<&dyn std::error::Error> = Some(error);

    while let Some(item) = current {
        chain.push(item.to_string().to_ascii_lowercase());
        current = item.source();
    }

    let joined = chain.join(" ");

    if joined.contains("connection refused") || joined.contains("econnrefused") {
        return DownloadErrorClass::ConnectionRefused {
            host: host.to_owned(),
        };
    }

    if joined.contains("dns")
        || joined.contains("failed to lookup address")
        || joined.contains("name or service not known")
        || joined.contains("nodename nor servname")
        || joined.contains("no address associated with hostname")
        || joined.contains("temporary failure in name resolution")
    {
        return DownloadErrorClass::DnsFailure {
            host: host.to_owned(),
        };
    }

    if joined.contains("timed out") || joined.contains("timeout") {
        return DownloadErrorClass::Timeout;
    }

    DownloadErrorClass::Transport
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("could not resolve default downloads directory")]
    DataDirectoryUnavailable,
    #[error("download path {path} escapes the downloads root")]
    PathEscape { path: PathBuf },
    #[error("download path {path} must be relative")]
    AbsolutePath { path: PathBuf },
    #[error("filesystem operation failed at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum HlsError {
    #[error("HLS playlist at {url} is empty or invalid")]
    InvalidPlaylist { url: String },
    #[error("HLS stream at {url} uses unsupported encryption")]
    Encrypted { url: String },
    #[error("invalid HLS URI {uri}")]
    InvalidUri { uri: String },
    #[error("HLS playlist request failed")]
    Fetch(#[from] FetchError),
    #[error("HLS HTTP status {code}")]
    HttpStatus {
        code: u16,
        retry_after_ms: Option<u64>,
    },
    #[error("HLS storage I/O failed")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadEngineError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("download job {0} was not found")]
    NotFound(String),
    #[error("sync rule {0} was not found")]
    SyncRuleNotFound(u64),
    #[error("invalid engine settings")]
    InvalidSettings,
    #[error("download worker task failed")]
    Worker(#[from] tokio::task::JoinError),
}
