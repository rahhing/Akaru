use std::{path::PathBuf, sync::Arc};

pub use akaru_app::{
    ConnectionStatus, ImageFit, ImageSize, MediaBrowserKind, PlayMethod, PlayOptions, PlaybackCue,
    PlaybackEvent, PlaybackPart, PlaybackProgress, PlaybackSource, PlaybackSubtitle, RequestHeader,
    ServerBackend, ServerLibrary, ServerLibraryKind, ServerLibraryQuery, ServerLibrarySort,
    ServerResource, ServerSummary, SignInId, SignInState,
};
use akaru_app::{
    EndpointError, ImageError, MediaError as AppError, ServerError as AppServerError, ViewUpdate,
};

use crate::{
    Akaru, CollectionView, EpisodeCard, HomeView, LibraryId, MediaDuration, ServerId,
    SubscriptionError, TitleKey, TitleView, VersionId,
};

uniffi::custom_type!(SignInId, String, {
    remote,
    lower: |id| id.0,
    try_lift: |value| Ok(SignInId(value)),
});

#[uniffi::remote(Enum)]
pub enum ServerBackend {
    Plex,
    Jellyfin,
    Emby,
}

#[uniffi::remote(Enum)]
pub enum MediaBrowserKind {
    Jellyfin,
    Emby,
}

#[uniffi::remote(Enum)]
pub enum ConnectionStatus {
    Online,
    Offline,
    Unauthorized,
    Forbidden,
    CredentialsUnavailable,
}

#[uniffi::remote(Enum)]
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

#[uniffi::remote(Record)]
pub struct ServerResource {
    pub id: ServerId,
    pub name: String,
    pub owned: bool,
}

#[uniffi::remote(Record)]
pub struct ServerSummary {
    pub id: ServerId,
    pub name: String,
    pub backend: ServerBackend,
    pub version: Option<String>,
    pub status: ConnectionStatus,
}

#[uniffi::remote(Enum)]
pub enum ServerLibraryKind {
    Movies,
    Shows,
    Mixed,
}

#[uniffi::remote(Record)]
pub struct ServerLibrary {
    pub server: ServerId,
    pub id: LibraryId,
    pub name: String,
    pub kind: ServerLibraryKind,
}

#[uniffi::remote(Enum)]
pub enum ServerLibrarySort {
    CatalogOrder,
    Title,
    Newest,
}

#[uniffi::remote(Record)]
pub struct ServerLibraryQuery {
    pub page_size: Option<u32>,
    pub kind: Option<ServerLibraryKind>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub watched: Option<bool>,
    pub sort: ServerLibrarySort,
}

#[derive(uniffi::Object)]
pub struct ServerTitleView(akaru_app::ServerTitleView);

#[derive(uniffi::Record)]
pub struct ServerSeason {
    pub key: TitleKey,
    pub number: Option<u32>,
    pub name: String,
    pub episodes: Vec<EpisodeCard>,
}

#[uniffi::export]
impl ServerTitleView {
    pub fn title(&self) -> Arc<TitleView> {
        Arc::new(TitleView(self.0.title.clone()))
    }

    pub fn seasons(&self) -> Vec<ServerSeason> {
        self.0
            .seasons
            .snapshot()
            .into_iter()
            .map(|season| ServerSeason {
                key: season.key,
                number: season.number,
                name: season.name,
                episodes: season.episodes.snapshot().into_iter().collect(),
            })
            .collect()
    }
}

#[derive(Debug, uniffi::Enum)]
pub enum PagingState {
    Ready,
    Loading,
    Exhausted,
    Failed { reason: MediaError },
}

impl From<&akaru_app::CollectionStatus> for PagingState {
    fn from(status: &akaru_app::CollectionStatus) -> Self {
        match status {
            akaru_app::CollectionStatus::Ready => Self::Ready,
            akaru_app::CollectionStatus::Loading => Self::Loading,
            akaru_app::CollectionStatus::Exhausted => Self::Exhausted,
            akaru_app::CollectionStatus::Failed(error) => Self::Failed {
                reason: error.as_ref().into(),
            },
        }
    }
}

#[derive(uniffi::Object)]
pub struct PagingSubscription(akaru_app::Subscription<akaru_app::CollectionStatus>);

#[uniffi::export]
impl PagingSubscription {
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

#[uniffi::export(with_foreign)]
pub trait PagingListener: Send + Sync {
    fn on_status(&self, status: PagingState);
}

#[uniffi::export]
impl CollectionView {
    pub fn paging_state(&self) -> Option<PagingState> {
        self.0
            .paging_status()?
            .snapshot()
            .front()
            .map(PagingState::from)
    }

    pub fn subscribe_paging(
        &self,
        listener: Arc<dyn PagingListener>,
    ) -> Result<Option<Arc<PagingSubscription>>, SubscriptionError> {
        let Some(view) = self.0.paging_status() else {
            return Ok(None);
        };
        let observed = view.clone();

        let subscription = view
            .subscribe_with(move |update| {
                let values = match update {
                    ViewUpdate::Snapshot(values) => values,
                    ViewUpdate::Diffs(_) => observed.snapshot(),
                };

                if let Some(state) = values.front() {
                    listener.on_status(state.into());
                }
            })
            .map_err(|_| SubscriptionError::ScopeClosed)?;

        Ok(Some(Arc::new(PagingSubscription(subscription))))
    }
}

#[uniffi::remote(Record)]
pub struct PlayOptions {
    pub version: Option<VersionId>,
    pub max_bitrate: Option<u32>,
    pub start: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub burn_subtitles: bool,
}

#[uniffi::remote(Record)]
pub struct RequestHeader {
    pub name: String,
    pub value: String,
}

#[uniffi::remote(Record)]
pub struct PlaybackPart {
    pub url: String,
    pub headers: Vec<RequestHeader>,
    pub duration: Option<MediaDuration>,
    pub timeline_offset: MediaDuration,
}

#[uniffi::remote(Record)]
pub struct PlaybackSubtitle {
    pub index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub forced: bool,
    pub url: Option<String>,
    pub headers: Vec<RequestHeader>,
}

#[uniffi::remote(Record)]
pub struct PlaybackCue {
    pub kind: String,
    pub start: MediaDuration,
    pub end: MediaDuration,
}

#[uniffi::remote(Enum)]
pub enum PlayMethod {
    DirectPlay,
    DirectStream,
    Transcode,
}

#[uniffi::remote(Record)]
pub struct PlaybackSource {
    pub title: String,
    pub parts: Vec<PlaybackPart>,
    pub initial_part: u32,
    pub start_in_part: MediaDuration,
    pub version: VersionId,
    pub available_versions: Vec<VersionId>,
    pub method: PlayMethod,
    pub subtitles: Vec<PlaybackSubtitle>,
    pub cues: Vec<PlaybackCue>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

#[uniffi::remote(Enum)]
pub enum PlaybackEvent {
    Started,
    Playing,
    Paused,
    Seeked,
    Stopped,
    Completed,
}

#[uniffi::remote(Record)]
pub struct PlaybackProgress {
    pub position: MediaDuration,
    pub duration: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

#[derive(uniffi::Object)]
pub struct PlaybackSession(akaru_app::PlaybackSession);

#[uniffi::export(async_runtime = "tokio")]
impl PlaybackSession {
    pub fn source(&self) -> PlaybackSource {
        self.0.source.clone()
    }

    pub async fn report(
        &self,
        event: PlaybackEvent,
        progress: PlaybackProgress,
    ) -> Result<(), MediaError> {
        self.0.report(event, progress).await.map_err(media_error)
    }
}

#[uniffi::remote(Enum)]
pub enum ImageFit {
    Contain,
    Cover,
}

#[uniffi::remote(Record)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
    pub fit: ImageFit,
    pub blurred: bool,
}

#[derive(uniffi::Record)]
pub struct ArtworkFile {
    pub path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
}

#[uniffi::export(async_runtime = "tokio")]
impl Akaru {
    pub fn servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        self.app.servers().map_err(media_error)
    }

    pub async fn restore_servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        self.app.restore_servers().await.map_err(media_error)
    }

    pub async fn reconnect_servers(&self) -> Result<Vec<ServerSummary>, MediaError> {
        self.app.reconnect_servers().await.map_err(media_error)
    }

    pub async fn start_plex_sign_in(&self) -> Result<SignInState, MediaError> {
        self.app.start_plex_sign_in().await.map_err(media_error)
    }

    pub async fn start_quick_connect(
        &self,
        addresses: Vec<String>,
        allow_lan_http: bool,
    ) -> Result<SignInState, MediaError> {
        self.app
            .start_quick_connect(addresses, allow_lan_http)
            .await
            .map_err(media_error)
    }

    pub async fn poll_sign_in(&self, id: SignInId) -> Result<SignInState, MediaError> {
        self.app.poll_sign_in(id).await.map_err(media_error)
    }

    pub async fn cancel_sign_in(&self, id: SignInId) -> Result<bool, MediaError> {
        self.app.cancel_sign_in(id).await.map_err(media_error)
    }

    pub async fn select_plex_server(
        &self,
        id: SignInId,
        server: ServerId,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        self.app
            .select_plex_server(id, server, allow_lan_http)
            .await
            .map_err(media_error)
    }

    pub async fn sign_in_with_password(
        &self,
        kind: MediaBrowserKind,
        addresses: Vec<String>,
        username: String,
        password: String,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        self.app
            .sign_in_with_password(kind, addresses, username, password, allow_lan_http)
            .await
            .map_err(media_error)
    }

    pub async fn server_home(&self, server: Option<ServerId>) -> Result<Arc<HomeView>, MediaError> {
        self.app
            .server_home(server)
            .await
            .map(|view| Arc::new(HomeView(view)))
            .map_err(media_error)
    }

    pub async fn server_libraries(
        &self,
        server: ServerId,
    ) -> Result<Vec<ServerLibrary>, MediaError> {
        self.app.server_libraries(server).await.map_err(media_error)
    }

    pub async fn server_library(
        &self,
        server: ServerId,
        library: LibraryId,
        query: ServerLibraryQuery,
    ) -> Result<Arc<CollectionView>, MediaError> {
        self.app
            .server_library(server, library, query)
            .await
            .map(|view| Arc::new(CollectionView(view)))
            .map_err(media_error)
    }

    pub async fn server_title(&self, key: TitleKey) -> Result<Arc<ServerTitleView>, MediaError> {
        self.app
            .server_title(key)
            .await
            .map(|view| Arc::new(ServerTitleView(view)))
            .map_err(media_error)
    }

    pub async fn set_server_watched(&self, key: TitleKey, watched: bool) -> Result<(), MediaError> {
        self.app
            .set_server_watched(key, watched)
            .await
            .map_err(media_error)
    }

    pub async fn prepare_playback(
        &self,
        key: TitleKey,
        options: PlayOptions,
    ) -> Result<Arc<PlaybackSession>, MediaError> {
        self.app
            .prepare_playback(key, options)
            .await
            .map(|session| Arc::new(PlaybackSession(session)))
            .map_err(media_error)
    }

    pub async fn artwork(
        &self,
        server: ServerId,
        path: String,
        size: ImageSize,
    ) -> Result<ArtworkFile, MediaError> {
        let image = self
            .app
            .artwork(server, path, size)
            .await
            .map_err(media_error)?;

        Ok(ArtworkFile {
            path: image.file.clone(),
            width: image.width(),
            height: image.height(),
        })
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MediaError {
    #[error("media servers are unavailable in the synthetic app")]
    Synthetic,
    #[error("select a profile to access media servers")]
    ProfileRequired,
    #[error("the media profile has closed")]
    Closed,
    #[error("a media worker failed")]
    Worker,
    #[error("could not access saved server profiles")]
    Store,
    #[error("could not access the platform secret store")]
    Secret,
    #[error("could not load artwork")]
    Image { reason: ArtworkFailure },
    #[error("saved server endpoint is invalid")]
    InvalidEndpoint,
    #[error("saved server has no credentials")]
    MissingCredential { server: ServerId },
    #[error("saved server credential is invalid")]
    InvalidCredential { server: ServerId },
    #[error("server is unavailable")]
    ServerUnavailable { server: ServerId },
    #[error("server capability is unavailable")]
    Capability {
        server: ServerId,
        capability: String,
    },
    #[error("title was not found on a media server")]
    UnknownTitle { key: TitleKey },
    #[error("this episode's parent series is unavailable")]
    EpisodeSeriesUnavailable,
    #[error("the item is not playable")]
    NotPlayable,
    #[error("too many in-progress sign-ins")]
    TooManySignIns,
    #[error("sign-in is waiting for authorization")]
    AuthorizationRequired { id: SignInId },
    #[error("sign-in is no longer active")]
    SignInExpired { id: SignInId },
    #[error("server was not advertised for this sign-in")]
    ResourceUnavailable { server: ServerId },
    #[error("playback was already stopped")]
    PlaybackStopped,
    #[error("the connection changed during playback")]
    ConnectionChanged,
    #[error("media server request failed")]
    Server { reason: ServerFailure },
}

#[derive(Debug, uniffi::Enum)]
pub enum ArtworkFailure {
    Dimensions { width: u32, height: u32 },
    InputTooLarge,
    Status { code: u16 },
    Read,
    Decode,
    Encode,
    Cache,
    Worker,
}

#[derive(Debug, uniffi::Enum)]
pub enum ServerFailure {
    InvalidUrl,
    Cleartext,
    IdentityMismatch,
    WrongOrigin,
    WrongScope,
    UnsafeRedirect,
    InvalidLocation,
    RedirectLimit,
    Socket,
    ClientBuild,
    InvalidCertificate,
    Offline,
    Timeout,
    Connect,
    Transport,
    Closed,
    InvalidHeader,
    BodyTooLarge,
    Status { code: u16 },
    InvalidPayload { resource: String },
    MissingIdentity,
    NoEndpoint,
    MultipleIdentities,
    WrongDialect,
    InvalidResources,
    Unsupported { feature: String },
    InvalidInput { field: String },
    PlaybackTerminated { code: i32 },
    MissingVersion,
    NoPlayableStream,
    LiveTuneWorker,
    InvalidRecordingOption { id: String },
}

fn media_error(error: AppError) -> MediaError {
    (&error).into()
}

impl From<&AppError> for MediaError {
    fn from(error: &AppError) -> Self {
        match error {
            AppError::Synthetic => Self::Synthetic,
            AppError::ProfileRequired => Self::ProfileRequired,
            AppError::Closed(_) => Self::Closed,
            AppError::Worker(_) => Self::Worker,
            AppError::Store(_) => Self::Store,
            AppError::Secret(_) => Self::Secret,
            AppError::Image(error) => Self::Image {
                reason: error.into(),
            },
            AppError::Server(error) => Self::Server {
                reason: error.into(),
            },
            AppError::InvalidEndpoint(_) => Self::InvalidEndpoint,
            AppError::MissingCredential(server) => Self::MissingCredential {
                server: server.clone(),
            },
            AppError::InvalidCredential(server) => Self::InvalidCredential {
                server: server.clone(),
            },
            AppError::ServerUnavailable(server) => Self::ServerUnavailable {
                server: server.clone(),
            },
            AppError::Capability { server, capability } => Self::Capability {
                server: server.clone(),
                capability: (*capability).into(),
            },
            AppError::UnknownTitle(key) => Self::UnknownTitle { key: key.clone() },
            AppError::EpisodeSeriesUnavailable => Self::EpisodeSeriesUnavailable,
            AppError::NotPlayable => Self::NotPlayable,
            AppError::TooManySignIns => Self::TooManySignIns,
            AppError::AuthorizationRequired(id) => Self::AuthorizationRequired { id: id.clone() },
            AppError::SignInExpired(id) => Self::SignInExpired { id: id.clone() },
            AppError::ResourceUnavailable(server) => Self::ResourceUnavailable {
                server: server.clone(),
            },
            AppError::PlaybackStopped => Self::PlaybackStopped,
            AppError::ConnectionChanged => Self::ConnectionChanged,
        }
    }
}

impl From<&ImageError> for ArtworkFailure {
    fn from(error: &ImageError) -> Self {
        match error {
            ImageError::Dimensions { width, height } => Self::Dimensions {
                width: *width,
                height: *height,
            },
            ImageError::InputTooLarge => Self::InputTooLarge,
            ImageError::Status { code } => Self::Status { code: *code },
            ImageError::Read(_) => Self::Read,
            ImageError::Decode(_) => Self::Decode,
            ImageError::Encode(_) => Self::Encode,
            ImageError::Cache(_) => Self::Cache,
            ImageError::Worker(_) => Self::Worker,
        }
    }
}

impl From<&AppServerError> for ServerFailure {
    fn from(error: &AppServerError) -> Self {
        match error {
            AppServerError::Endpoint(error) => match error {
                EndpointError::InvalidUrl => Self::InvalidUrl,
                EndpointError::Cleartext => Self::Cleartext,
                EndpointError::IdentityMismatch => Self::IdentityMismatch,
                EndpointError::WrongOrigin => Self::WrongOrigin,
                EndpointError::WrongScope => Self::WrongScope,
                EndpointError::UnsafeRedirect => Self::UnsafeRedirect,
                EndpointError::InvalidLocation => Self::InvalidLocation,
                EndpointError::RedirectLimit => Self::RedirectLimit,
            },
            AppServerError::Socket(_) => Self::Socket,
            AppServerError::ClientBuild => Self::ClientBuild,
            AppServerError::InvalidCertificate => Self::InvalidCertificate,
            AppServerError::Offline => Self::Offline,
            AppServerError::Timeout => Self::Timeout,
            AppServerError::Connect => Self::Connect,
            AppServerError::Transport => Self::Transport,
            AppServerError::Closed => Self::Closed,
            AppServerError::InvalidHeader => Self::InvalidHeader,
            AppServerError::BodyTooLarge => Self::BodyTooLarge,
            AppServerError::Status { code } => Self::Status { code: *code },
            AppServerError::InvalidPayload { resource } => Self::InvalidPayload {
                resource: (*resource).into(),
            },
            AppServerError::MissingIdentity => Self::MissingIdentity,
            AppServerError::NoEndpoint => Self::NoEndpoint,
            AppServerError::MultipleIdentities => Self::MultipleIdentities,
            AppServerError::WrongDialect => Self::WrongDialect,
            AppServerError::InvalidResources => Self::InvalidResources,
            AppServerError::Unsupported { feature } => Self::Unsupported {
                feature: (*feature).into(),
            },
            AppServerError::InvalidInput { field } => Self::InvalidInput {
                field: (*field).into(),
            },
            AppServerError::PlaybackTerminated { code } => Self::PlaybackTerminated { code: *code },
            AppServerError::MissingVersion => Self::MissingVersion,
            AppServerError::NoPlayableStream => Self::NoPlayableStream,
            AppServerError::LiveTuneWorker(_) => Self::LiveTuneWorker,
            AppServerError::InvalidRecordingOption { id } => {
                Self::InvalidRecordingOption { id: id.clone() }
            }
        }
    }
}
