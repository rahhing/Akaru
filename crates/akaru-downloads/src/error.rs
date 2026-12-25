use std::{io, path::PathBuf};

use akaru_net::FetchError;
use akaru_store::StoreError;
use akaru_types::ServerId;
use akaru_web_video::WebVideoError;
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
    #[error("couldn’t find {host}. Check your connection")]
    DnsFailure { host: String },
    #[error("{host} doesn’t answer. Check that it is running")]
    ConnectionRefused { host: String },
    #[error("sign in to the server again")]
    Unauthorized,
    #[error("your account may not download this")]
    Forbidden,
    #[error("the file is no longer on the server")]
    NotFound,
    #[error("the server didn’t accept the download")]
    ClientError { code: u16 },
    #[error("the server had a problem. Try again later")]
    ServerError { code: u16 },
    #[error("the server is busy. Try again later")]
    RateLimited { retry_after_ms: Option<u64> },
    #[error("the server didn’t answer in time")]
    Timeout,
    #[error("the connection was lost")]
    Transport,
    #[error("the download address is wrong")]
    InvalidUrl,
    #[error("this kind of address can’t be downloaded")]
    UnsupportedScheme,
    #[error("Akaru doesn’t download from {host}")]
    BlockedAddress { host: String },
    #[error("the video stream is damaged")]
    InvalidPlaylist,
    #[error("this stream is protected and can’t be saved")]
    EncryptedHls,
    #[error("the file arrived damaged. Try again")]
    ChecksumMismatch,
    #[error("the download folder can’t be used")]
    InvalidPath,
    #[error("there is no free space left. Free some up and try again")]
    DiskFull,
    #[error("couldn’t write to the download folder")]
    Io { kind: IoErrorKind },
    #[error("this can’t be downloaded from here")]
    MissingSource,
    #[error("the server isn’t connected. Sign in to it again")]
    CredentialsUnavailable { server: ServerId },
    #[error(transparent)]
    WebVideo(WebVideoError),
}

impl DownloadErrorClass {
    pub fn is_permanent(&self) -> bool {
        if let Self::WebVideo(error) = self {
            return !matches!(
                error,
                WebVideoError::TimedOut | WebVideoError::NoAnswer | WebVideoError::Stopped
            );
        }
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
        )
    }

    pub fn is_out_of_reach(&self) -> bool {
        matches!(
            self,
            Self::DnsFailure { .. }
                | Self::ConnectionRefused { .. }
                | Self::Timeout
                | Self::Transport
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
    #[error("couldn’t find your downloads folder. Choose one in Settings")]
    DataDirectoryUnavailable,
    #[error("the file would be saved outside the download folder")]
    PathEscape { path: PathBuf },
    #[error("the file would be saved outside the download folder")]
    AbsolutePath { path: PathBuf },
    #[error("couldn’t write to {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum HlsError {
    #[error("the video stream is empty or damaged")]
    InvalidPlaylist { url: String },
    #[error("this stream is protected and can’t be saved")]
    Encrypted { url: String },
    #[error("invalid HLS URI {uri}")]
    InvalidUri { uri: String },
    #[error("couldn’t load the video stream")]
    Fetch(#[from] FetchError),
    #[error("the video stream answered with an error")]
    HttpStatus {
        code: u16,
        retry_after_ms: Option<u64>,
    },
    #[error("couldn’t save the video stream")]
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
    #[error("that download no longer exists")]
    NotFound(String),
    #[error("another download already uses that file name")]
    PathInUse,
    #[error("that rule no longer exists")]
    SyncRuleNotFound(u64),
    #[error("these download settings can’t be used")]
    InvalidSettings,
    #[error("the download stopped. Try again")]
    Worker(#[from] tokio::task::JoinError),
}
