mod auth;
mod history;
mod mal;
mod queue;
mod stats;
mod transport;
pub use stats::AccountHistoryTotals;

use std::{sync::Arc, time::Duration};

use akaru_net::FetchError;
use akaru_secrets::SecretError;
use akaru_store::StoreError;

pub use crate::{
    auth::{DeviceAuthorization, DevicePoll, MalAuthorization},
    history::{
        EpisodeHistoryTracker, HistoryEntry, HistoryTracker, MediaIds, MediaTarget, PlaybackState,
        RealtimeScrobbleTracker, ScrobbleOutcome, ScrobblePolicy,
    },
    mal::{
        ListEntry, ListPage, ListPatch, ListStatus, MalProgress, MalTracker, SeriesProgressTracker,
    },
    queue::{PendingWrite, ReplayReport, TrackerQueue, WriteIntent},
    transport::{ClientConfig, OAuthTokens, TrackerAccount, TrackerClient, TrackerService},
};

#[derive(Debug, thiserror::Error)]
pub enum TrackerError {
    #[error("the tracker did not return recognizable watch stats")]
    HistoryStatsPayload,
    #[error("tracker {service} requires configuration for {field}")]
    MissingConfig {
        service: TrackerService,
        field: &'static str,
    },
    #[error("tracker {0} does not support this operation")]
    Unsupported(TrackerService),
    #[error("tracker credentials are missing or expired")]
    Unauthorized,
    #[error("tracker rejected the OAuth grant")]
    InvalidGrant,
    #[error("tracker issued an empty access token")]
    EmptyAccessToken,
    #[error("Simkl did not grant media:write")]
    MissingSimklWriteScope,
    #[error("OAuth callback does not match the authorization redirect")]
    CallbackRedirect,
    #[error("OAuth callback state does not match")]
    CallbackState,
    #[error("OAuth callback has no authorization code")]
    CallbackCode,
    #[error("tracker did not return a device verification URL")]
    MissingVerificationUrl,
    #[error("OAuth authorization was denied")]
    AuthorizationDenied,
    #[error("invalid tracker endpoint URL")]
    Url(#[from] url::ParseError),
    #[error("tracker endpoint cannot carry credentials")]
    EndpointCredentials,
    #[error("tracker endpoint is not HTTPS or loopback HTTP")]
    EndpointScheme,
    #[error("tracker endpoint cannot be a base URL")]
    EndpointBase,
    #[error("tracker request failed")]
    Fetch(#[from] FetchError),
    #[error("tracker returned HTTP {0}")]
    Status(u16),
    #[error("tracker rate limited the request")]
    RateLimited { retry_after: Option<Duration> },
    #[error("invalid tracker response JSON")]
    Response(#[source] serde_json::Error),
    #[error("could not encode tracker request")]
    Encode(#[source] serde_json::Error),
    #[error("could not read or write tracker credentials")]
    Secret(#[from] SecretError),
    #[error("could not decode tracker credentials")]
    DecodeCredentials(#[source] serde_json::Error),
    #[error("could not encode tracker credentials")]
    EncodeCredentials(#[source] serde_json::Error),
    #[error("could not generate OAuth entropy")]
    Entropy(getrandom::Error),
    #[error("tracker token refresh failed")]
    RefreshFailed(#[source] Arc<TrackerError>),
    #[error("tracker queue store access failed")]
    Store(#[from] StoreError),
    #[error("tracker queue sequence exhausted")]
    QueueSequence,
    #[error("tracker queue binding and client binding differ")]
    AccountMismatch,
    #[error("invalid playback progress")]
    InvalidPlaybackProgress,
    #[error("invalid tracker timestamp")]
    WatchedTimestamp(time::error::ComponentRange),
    #[error("tracker timestamp could not be formatted")]
    WatchedFormat(#[source] time::error::Format),
    #[error("tracker list pagination stopped advancing")]
    ListPagination,
}

impl TrackerError {
    fn retry_is_possible(&self) -> bool {
        match self {
            Self::RateLimited { .. } | Self::Fetch(_) | Self::Status(408 | 425 | 500..=599) => true,
            Self::RefreshFailed(error) => error.retry_is_possible(),
            _ => false,
        }
    }

    fn needs_auth(&self) -> bool {
        match self {
            Self::Unauthorized | Self::InvalidGrant => true,
            Self::RefreshFailed(error) => error.needs_auth(),
            _ => false,
        }
    }
}
