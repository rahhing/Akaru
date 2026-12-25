use akaru_app::{
    ActionError as AppActionError, ProfileError as AppProfileError, RouteError as AppRouteError,
    StartError as AppStartError, settings::SettingsError,
};

use crate::{ProfileId, TitleKey};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum StartError {
    #[error("could not initialize the application runtime")]
    Runtime,
    #[error("could not open application storage")]
    Store,
    #[error("could not initialize profiles")]
    Profiles { reason: ProfileError },
    #[error("startup task failed")]
    StartupTask,
    #[error("could not open the download engine")]
    Downloads,
}

impl From<AppStartError> for StartError {
    fn from(error: AppStartError) -> Self {
        match error {
            AppStartError::Runtime(_) => Self::Runtime,
            AppStartError::Store(_) => Self::Store,
            AppStartError::Profiles(reason) => Self::Profiles {
                reason: reason.into(),
            },
            AppStartError::StartupTask(_) => Self::StartupTask,
            AppStartError::Downloads(_) => Self::Downloads,
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ProfileError {
    #[error("profile name is blank")]
    EmptyName,
    #[error("profile {id} does not exist")]
    NotFound { id: ProfileId },
    #[error("a profile must be selected")]
    NoActiveProfile,
    #[error("profile {id} is no longer active")]
    InactiveProfile { id: ProfileId },
    #[error("profile {id} requires a PIN")]
    PinRequired { id: ProfileId },
    #[error("a PIN must have four ASCII digits")]
    PinFormat,
    #[error("PIN is incorrect for profile {id}")]
    IncorrectPin { id: ProfileId },
    #[error("verifier for profile {id} is missing from the secret store")]
    MissingVerifier { id: ProfileId },
    #[error("stored PIN verifier is not UTF-8")]
    VerifierEncoding,
    #[error("could not parse stored PIN verifier")]
    VerifierFormat,
    #[error("could not hash PIN")]
    HashPin,
    #[error("could not verify PIN")]
    VerifyPin,
    #[error("profile storage operation failed")]
    Store,
    #[error("profile secret operation failed")]
    Secret,
    #[error("profile creation failed and the verifier could not be deleted")]
    DeleteUncommittedVerifier,
    #[error("could not encode a watch state key")]
    WatchKey,
    #[error("navigation transparency {percent}% is outside 0–100%")]
    NavigationTransparency { percent: u8 },
    #[error("background opacity {percent}% is outside 0–100%")]
    BackgroundOpacity { percent: u8 },
    #[error("banner opacity {percent}% is outside 0–100%")]
    BannerOpacity { percent: u8 },
    #[error("interface zoom {percent}% is outside 80–150%")]
    InterfaceZoom { percent: u8 },
    #[error("subtitle scale {percent}% is outside 50–200%")]
    SubtitleScale { percent: u8 },
    #[error("volume {percent}% is outside 0–150%")]
    Volume { percent: u8 },
    #[error("playback speed {percent}% is outside 25–300%")]
    PlaybackSpeed { percent: u16 },
    #[error("invalid preferred track language {language:?}")]
    TrackLanguage { language: String },
    #[error("application scope closed")]
    Closed,
    #[error("the last profile cannot be deleted")]
    LastProfile,
    #[error("profile picture is {size} bytes, which is too large")]
    AvatarTooLarge { size: u64 },
    #[error("profile task failed")]
    Task,
}

impl From<AppProfileError> for ProfileError {
    fn from(error: AppProfileError) -> Self {
        match error {
            AppProfileError::EmptyName => Self::EmptyName,
            AppProfileError::NotFound(id) => Self::NotFound { id },
            AppProfileError::NoActiveProfile => Self::NoActiveProfile,
            AppProfileError::InactiveProfile(id) => Self::InactiveProfile { id },
            AppProfileError::PinRequired(id) => Self::PinRequired { id },
            AppProfileError::PinFormat => Self::PinFormat,
            AppProfileError::IncorrectPin(id) => Self::IncorrectPin { id },
            AppProfileError::MissingVerifier(id) => Self::MissingVerifier { id },
            AppProfileError::VerifierEncoding(_) => Self::VerifierEncoding,
            AppProfileError::VerifierFormat(_) => Self::VerifierFormat,
            AppProfileError::HashPin(_) => Self::HashPin,
            AppProfileError::VerifyPin(_) => Self::VerifyPin,
            AppProfileError::Store(_) => Self::Store,
            AppProfileError::Secret(_) => Self::Secret,
            AppProfileError::DeleteUncommittedVerifier { .. } => Self::DeleteUncommittedVerifier,
            AppProfileError::WatchKey(_) => Self::WatchKey,
            AppProfileError::Settings(SettingsError::NavigationTransparency(percent)) => {
                Self::NavigationTransparency { percent }
            }
            AppProfileError::Settings(SettingsError::BackgroundOpacity(percent)) => {
                Self::BackgroundOpacity { percent }
            }
            AppProfileError::Settings(SettingsError::BannerOpacity(percent)) => {
                Self::BannerOpacity { percent }
            }
            AppProfileError::Settings(SettingsError::InterfaceZoom(percent)) => {
                Self::InterfaceZoom { percent }
            }
            AppProfileError::Settings(SettingsError::SubtitleScale(percent)) => {
                Self::SubtitleScale { percent }
            }
            AppProfileError::Settings(SettingsError::Volume(percent)) => Self::Volume { percent },
            AppProfileError::Settings(SettingsError::PlaybackSpeed(percent)) => {
                Self::PlaybackSpeed { percent }
            }
            AppProfileError::Settings(SettingsError::TrackLanguage(language)) => {
                Self::TrackLanguage { language }
            }
            AppProfileError::Closed(_) => Self::Closed,
            AppProfileError::LastProfile => Self::LastProfile,
            AppProfileError::AvatarTooLarge { size } => Self::AvatarTooLarge {
                size: u64::try_from(size).unwrap_or(u64::MAX),
            },
            AppProfileError::Task(_) => Self::Task,
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RouteError {
    #[error("invalid deep link URL")]
    InvalidUrl,
    #[error("expected the akaru URL scheme")]
    Scheme,
    #[error("unknown Akaru deep link host")]
    Host,
    #[error("deep link query is not UTF-8")]
    QueryEncoding,
    #[error("unknown play mode")]
    PlayMode,
    #[error("invalid launcher content ID")]
    ContentId,
    #[error("server items require both a server and item ID")]
    IncompleteServerItem,
    #[error("catalog links require a movie or show type")]
    CatalogKind,
    #[error("catalog links require at least one catalog ID")]
    MissingCatalogId,
    #[error("invalid TMDB ID")]
    TmdbId,
    #[error("invalid TVDB ID")]
    TvdbId,
    #[error("invalid IMDb ID")]
    ImdbId,
    #[error("invalid Plex GUID hash")]
    PlexHash,
    #[error("live links require a channel")]
    MissingChannel,
    #[error("unknown live start position")]
    LiveStart,
    #[error("unknown Auto Downloader tab")]
    AutoDownloaderTab,
    #[error("the link is too long")]
    TooLong,
    #[error("invalid Akaru Link invite")]
    Invite,
}

impl From<AppRouteError> for RouteError {
    fn from(error: AppRouteError) -> Self {
        match error {
            AppRouteError::InvalidUrl(_) => Self::InvalidUrl,
            AppRouteError::Scheme => Self::Scheme,
            AppRouteError::Host => Self::Host,
            AppRouteError::QueryEncoding(_) => Self::QueryEncoding,
            AppRouteError::PlayMode => Self::PlayMode,
            AppRouteError::ContentId => Self::ContentId,
            AppRouteError::IncompleteServerItem => Self::IncompleteServerItem,
            AppRouteError::CatalogKind => Self::CatalogKind,
            AppRouteError::MissingCatalogId => Self::MissingCatalogId,
            AppRouteError::TmdbId => Self::TmdbId,
            AppRouteError::TvdbId => Self::TvdbId,
            AppRouteError::ImdbId => Self::ImdbId,
            AppRouteError::PlexHash => Self::PlexHash,
            AppRouteError::MissingChannel => Self::MissingChannel,
            AppRouteError::LiveStart => Self::LiveStart,
            AppRouteError::AutoDownloaderTab => Self::AutoDownloaderTab,
            AppRouteError::TooLong => Self::TooLong,
            AppRouteError::Invite => Self::Invite,
        }
    }
}

pub use akaru_app::ActionUnavailable;

#[uniffi::remote(Enum)]
pub enum ActionUnavailable {
    NoSource,
    ProfileRequired,
    UnsupportedTitleKind,
    ServiceUnavailable,
    AlreadyOnServer,
    NotOnTmdb,
    RequestsNotConnected,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ActionError {
    #[error("title {key:?} was not found")]
    UnknownTitle { key: TitleKey },
    #[error("{reason}")]
    Unavailable { reason: ActionUnavailable },
    #[error("{reason}")]
    Profile { reason: ProfileError },
    #[error("{reason}")]
    Media { reason: crate::MediaError },
}

impl From<AppActionError> for ActionError {
    fn from(error: AppActionError) -> Self {
        match error {
            AppActionError::UnknownTitle(key) => Self::UnknownTitle { key },
            AppActionError::Unavailable(reason) => Self::Unavailable { reason },
            AppActionError::Download(_) => Self::Unavailable {
                reason: ActionUnavailable::ServiceUnavailable,
            },
            AppActionError::Media(reason) => Self::Media {
                reason: (&reason).into(),
            },
            AppActionError::Profile(reason) => Self::Profile {
                reason: reason.into(),
            },
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PlatformError {
    #[error("platform secret store is unavailable")]
    Unavailable,
    #[error("platform secret store rejected the operation")]
    Rejected,
    #[error("platform secret callback failed")]
    Callback,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlatformError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Callback
    }
}
