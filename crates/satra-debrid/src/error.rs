use std::time::Duration;

use satra_secrets::SecretError;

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
    #[error("could not load the {provider} credential")]
    SecretStore {
        provider: ProviderKind,
        #[source]
        source: SecretError,
    },
    #[error("no credential is configured for {provider}")]
    MissingCredential { provider: ProviderKind },
    #[error("the {provider} credential is malformed")]
    InvalidCredential { provider: ProviderKind },
    #[error("{provider} rejected the credential")]
    Authentication { provider: ProviderKind },
    #[error("{provider} denied the request")]
    PermissionDenied { provider: ProviderKind },
    #[error("{provider} account quota reached")]
    Quota { provider: ProviderKind },
    #[error("{provider} rate limit reached")]
    RateLimited {
        provider: ProviderKind,
        retry_after: Option<Duration>,
    },
    #[error("{provider} is unavailable")]
    ProviderOutage {
        provider: ProviderKind,
        retry_after: Option<Duration>,
    },
    #[error("{provider} does not have the requested content cached")]
    NotCached { provider: ProviderKind },
    #[error("{provider} does not support cached-only submission")]
    CachedOnlyUnsupported { provider: ProviderKind },
    #[error("{provider} does not support this file")]
    UnsupportedFile { provider: ProviderKind },
    #[error("{provider} could not find the requested resource")]
    NotFound { provider: ProviderKind },
    #[error("{provider} reported a duplicate transfer")]
    DuplicateTransfer { provider: ProviderKind },
    #[error("{provider} rejected the request with HTTP {status}")]
    Rejected { provider: ProviderKind, status: u16 },
    #[error("request to {provider} timed out")]
    RequestTimeout { provider: ProviderKind },
    #[error("network request to {provider} failed")]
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
    #[error("the magnet URI is invalid")]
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
    #[error("{id:?} failed")]
    TransferFailed { id: TorrentId },
    #[error("timed out waiting for {goal:?} in {id:?}")]
    PollTimeout { id: TorrentId, goal: WaitFor },
}
