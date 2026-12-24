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
    #[error("choose a profile first")]
    ProfileRequired,
    #[error("the profile changed. Try again")]
    Closed(#[from] ScopeClosed),
    #[error("something went wrong with the media server. Try again")]
    Worker(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("this server’s saved address can’t be used. Connect it again")]
    InvalidEndpoint(#[source] url::ParseError),
    #[error("sign in to this server again")]
    MissingCredential(ServerId),
    #[error("sign in to this server again")]
    InvalidCredential(ServerId),
    #[error("this server isn’t connected")]
    ServerUnavailable(ServerId),
    #[error("this server can’t do that")]
    Capability {
        server: ServerId,
        capability: &'static str,
    },
    #[error("this title is no longer on your server")]
    UnknownTitle(TitleKey),
    #[error("this episode’s show isn’t available. You may still be able to play the episode")]
    EpisodeSeriesUnavailable,
    #[error("this can’t be played")]
    NotPlayable,
    #[error("too many sign-ins are open. Finish or cancel one first")]
    TooManySignIns,
    #[error("finish the sign-in in your browser first")]
    AuthorizationRequired(SignInId),
    #[error("this sign-in has expired. Start it again")]
    SignInExpired(SignInId),
    #[error("this server isn’t part of the account. Choose another")]
    ResourceUnavailable(ServerId),
    #[error("playback has already stopped")]
    PlaybackStopped,
    #[error("the connection changed while playing. Open the title again")]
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

impl ServerSummary {
    pub fn problem(&self) -> Option<ServerError> {
        match self.status {
            ConnectionStatus::Online => None,
            ConnectionStatus::Offline => Some(ServerError::Connect),
            ConnectionStatus::Unauthorized | ConnectionStatus::CredentialsUnavailable => {
                Some(ServerError::Status { code: 401 })
            }
            ConnectionStatus::Forbidden => Some(ServerError::Status { code: 403 }),
        }
    }
}
