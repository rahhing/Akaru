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
    #[error("the title has no available source")]
    NoSource,
    #[error("select a profile to make changes")]
    ProfileRequired,
    #[error("the title cannot be marked as watched")]
    UnsupportedTitleKind,
    #[error("the service for this action is unavailable")]
    ServiceUnavailable,
    #[error("a media server already has this title")]
    AlreadyOnServer,
    #[error("Seerr only knows titles that are listed on TMDB")]
    NotOnTmdb,
    #[error("connect Overseerr or Jellyseerr in Settings → Requests")]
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
    DownloadQueued { key: TitleKey },
}

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("title {0:?} was not found")]
    UnknownTitle(TitleKey),
    #[error(transparent)]
    Unavailable(#[from] ActionUnavailable),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Media(#[from] MediaError),
}

impl From<DownloadError> for ActionError {
    fn from(error: DownloadError) -> Self {
        match error {
            DownloadError::Media(media) => Self::Media(media),
            DownloadError::Profile(profile) => Self::Profile(profile),
            DownloadError::ProfileRequired => ActionUnavailable::ProfileRequired.into(),
            DownloadError::Synthetic | DownloadError::NotDownloadable => {
                ActionUnavailable::NoSource.into()
            }
            _ => ActionUnavailable::ServiceUnavailable.into(),
        }
    }
}
