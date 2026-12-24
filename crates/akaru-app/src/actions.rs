use akaru_types::{EpisodeRef, TitleKey};

use crate::{DownloadError, MediaError, ProfileError, Route};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaAction {
    OpenTitle {
        key: TitleKey,
    },
    Play {
        key: TitleKey,
        episode: Option<EpisodeRef>,
    },
    MarkWatched {
        key: TitleKey,
    },
    MarkUnwatched {
        key: TitleKey,
    },
    AddToList {
        key: TitleKey,
    },
    Download {
        key: TitleKey,
    },
    Match {
        key: TitleKey,
    },
    Delete {
        key: TitleKey,
    },
    Request {
        key: TitleKey,
    },
    ShareToWatchTogether {
        key: TitleKey,
    },
}

impl MediaAction {
    pub fn key(&self) -> &TitleKey {
        match self {
            Self::OpenTitle { key }
            | Self::Play { key, .. }
            | Self::MarkWatched { key }
            | Self::MarkUnwatched { key }
            | Self::AddToList { key }
            | Self::Download { key }
            | Self::Match { key }
            | Self::Delete { key }
            | Self::Request { key }
            | Self::ShareToWatchTogether { key } => key,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ActionUnavailable {
    #[error("there is nothing to play for this title yet")]
    NoSource,
    #[error("choose a profile first")]
    ProfileRequired,
    #[error("this title can’t be marked as watched")]
    UnsupportedTitleKind,
    #[error("that doesn’t work right now. Try again later")]
    ServiceUnavailable,
    #[error("this title is already on your server")]
    AlreadyOnServer,
    #[error("this title can’t be requested, because Seerr doesn’t know it")]
    NotOnTmdb,
    #[error("connect Overseerr or Jellyseerr first, in Settings under Requests")]
    RequestsNotConnected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemAction {
    pub action: MediaAction,
    pub availability: Result<(), ActionUnavailable>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionOutcome {
    Navigate { route: Route },
    WatchStateChanged { key: TitleKey, watched: bool },
    DownloadQueued { key: TitleKey, added: u32 },
}

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("this title is no longer available")]
    UnknownTitle(TitleKey),
    #[error(transparent)]
    Unavailable(#[from] ActionUnavailable),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Download(DownloadError),
}

impl From<DownloadError> for ActionError {
    fn from(error: DownloadError) -> Self {
        match error {
            DownloadError::Media(media) => Self::Media(media),
            DownloadError::Server(server) => Self::Media(server.into()),
            DownloadError::Profile(profile) => Self::Profile(profile),
            DownloadError::ProfileRequired => ActionUnavailable::ProfileRequired.into(),
            DownloadError::Synthetic | DownloadError::NotDownloadable => {
                ActionUnavailable::NoSource.into()
            }
            error => Self::Download(error),
        }
    }
}
