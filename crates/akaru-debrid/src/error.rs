use std::time::Duration;

use akaru_secrets::SecretError;

use crate::{FileId, ProviderKind, TorrentId, WaitFor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseIssue {
    InvalidJson,
    UnexpectedData,
    InvalidTorrentId,
    MismatchedTorrentId,
    InvalidMediaUrl,
    CacheResultCount,
    FolderCycle,
}

#[derive(Debug, thiserror::Error)]
pub enum DebridError {
    #[error(
        "couldn’t read your {provider} sign-in. Unlock your system’s password store and try again"
    )]
    SecretStore {
        provider: ProviderKind,
        #[source]
        source: SecretError,
    },
    #[error("connect {provider} in Settings under Media sources first")]
    MissingCredential { provider: ProviderKind },
    #[error("the saved {provider} key can’t be used. Connect it again")]
    InvalidCredential { provider: ProviderKind },
    #[error("{provider} didn’t accept your key. Connect it again")]
    Authentication { provider: ProviderKind },
    #[error("{provider} doesn’t allow this for your account")]
    PermissionDenied { provider: ProviderKind },
    #[error("you have reached your {provider} limit. Try again later")]
    Quota { provider: ProviderKind },
    #[error("{provider} is busy. Try again in a minute")]
    RateLimited {
        provider: ProviderKind,
        retry_after: Option<Duration>,
    },
    #[error("{provider} isn’t available right now. Try again later")]
    ProviderOutage {
        provider: ProviderKind,
        retry_after: Option<Duration>,
    },
    #[error("{provider} doesn’t have this release ready. Choose another")]
    NotCached { provider: ProviderKind },
    #[error("{provider} does not support cached-only submission")]
    CachedOnlyUnsupported { provider: ProviderKind },
    #[error("{provider} can’t use this file. Choose another")]
    UnsupportedFile { provider: ProviderKind },
    #[error("{provider} no longer has this release")]
    NotFound { provider: ProviderKind },
    #[error("{provider} reported a duplicate transfer")]
    DuplicateTransfer { provider: ProviderKind },
    #[error("{provider} didn’t accept the request. Try again")]
    Rejected { provider: ProviderKind, status: u16 },
    #[error("{provider} took too long to answer. Try again")]
    RequestTimeout { provider: ProviderKind },
    #[error("couldn’t reach {provider}. Check your connection and try again")]
    Network { provider: ProviderKind },
    #[error("{provider} attempted to redirect the API request")]
    Redirect { provider: ProviderKind },
    #[error("{provider} response exceeded {limit} bytes")]
    ResponseTooLarge {
        provider: ProviderKind,
        limit: usize,
    },
    #[error("network client rejected the request to {provider}")]
    RequestRejected { provider: ProviderKind },
    #[error("invalid {provider} response ({issue:?})")]
    InvalidResponse {
        provider: ProviderKind,
        issue: ResponseIssue,
    },
    #[error("an info hash must have 40 or 64 hexadecimal digits")]
    InvalidInfoHash,
    #[error("invalid {provider} torrent ID")]
    InvalidTorrentId { provider: ProviderKind },
    #[error("torrent belongs to {actual}, expected {expected}")]
    WrongProvider {
        expected: ProviderKind,
        actual: ProviderKind,
    },
    #[error("this release’s link doesn’t work. Choose another")]
    InvalidMagnet,
    #[error("file selection is empty")]
    EmptySelection,
    #[error("file {file:?} is absent from {id:?}")]
    FileNotFound { id: TorrentId, file: FileId },
    #[error("file {file:?} was not selected in {id:?}")]
    FileNotSelected { id: TorrentId, file: FileId },
    #[error("{id:?} has not reached file selection")]
    SelectionUnavailable { id: TorrentId },
    #[error("{id:?} needs a file selection")]
    SelectionRequired { id: TorrentId },
    #[error("{id:?} is not ready")]
    NotReady { id: TorrentId },
    #[error("the download failed at your debrid service. Choose another release")]
    TransferFailed { id: TorrentId },
    #[error("your debrid service is taking too long. Try again later")]
    PollTimeout { id: TorrentId, goal: WaitFor },
}
