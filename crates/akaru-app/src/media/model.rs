use std::fmt;

use akaru_core::ScopeClosed;
use akaru_images::ImageError;
use akaru_mediabrowser::Dialect;
use akaru_store::StoreError;

use crate::{SecretError, ServerBackend, ServerError, ServerId, TitleKey};

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("media servers are unavailable in the synthetic app")]
    Synthetic,
    #[error("select a profile to access media servers")]
    ProfileRequired,
    #[error("the media profile has closed")]
    Closed(#[from] ScopeClosed),
    #[error("a media worker failed")]
    Worker(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("saved server endpoint is invalid")]
    InvalidEndpoint(#[source] url::ParseError),
    #[error("saved server {0} has no credentials")]
    MissingCredential(ServerId),
    #[error("saved credential for server {0} is invalid")]
    InvalidCredential(ServerId),
    #[error("server {0} is not connected")]
    ServerUnavailable(ServerId),
    #[error("server {server} lacks {capability}")]
    Capability {
        server: ServerId,
        capability: &'static str,
    },
    #[error("title {0:?} was not found on a media server")]
    UnknownTitle(TitleKey),
    #[error(
        "This episode’s series is unavailable. You can still play the episode directly if the server provides it."
    )]
    EpisodeSeriesUnavailable,
    #[error("the item is not playable")]
    NotPlayable,
    #[error("too many in-progress sign-ins")]
    TooManySignIns,
    #[error("sign-in {0} is waiting for authorization")]
    AuthorizationRequired(SignInId),
    #[error("sign-in {0} is no longer active")]
    SignInExpired(SignInId),
    #[error("server {0} was not advertised for this sign-in")]
    ResourceUnavailable(ServerId),
    #[error("playback was already stopped")]
    PlaybackStopped,
    #[error("the connection changed during playback")]
    ConnectionChanged,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct SignInId(pub String);

impl fmt::Display for SignInId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaBrowserKind {
    Jellyfin,
    Emby,
}

impl From<MediaBrowserKind> for Dialect {
    fn from(kind: MediaBrowserKind) -> Self {
        match kind {
            MediaBrowserKind::Jellyfin => Self::Jellyfin,
            MediaBrowserKind::Emby => Self::Emby,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerResource {
    pub id: ServerId,
    pub name: String,
    pub owned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInState {
    PlexPin {
        id: SignInId,
        code: String,
        url: String,
    },
    QuickConnectCode {
        id: SignInId,
        code: String,
    },
    Pending {
        id: SignInId,
    },
    ChoosePlexServer {
        id: SignInId,
        resources: Vec<ServerResource>,
    },
    Connected {
        server: ServerSummary,
    },
    Expired {
        id: SignInId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Online,
    Offline,
    Unauthorized,
    Forbidden,
    CredentialsUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSummary {
    pub id: ServerId,
    pub name: String,
    pub backend: ServerBackend,
    pub version: Option<String>,
    pub status: ConnectionStatus,
}
