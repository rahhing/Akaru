use std::{collections::BTreeSet, time::Duration};

use akaru_net::{server::EndpointError, websocket::SocketError};
use akaru_types::{
    ArtworkSet, HubId, IdLinks, LibraryId, ServerBackend, ServerItemId, TitleKey, VersionId,
};
use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[error(transparent)]
    Socket(#[from] SocketError),
    #[error("couldn’t connect to media servers. Restart Akaru")]
    ClientBuild,
    #[error("couldn’t load the security certificate for this server")]
    InvalidCertificate,
    #[error("offline mode is on. Turn it off in Downloads to use your media servers")]
    Offline,
    #[error("the media server took too long to answer. Try again")]
    Timeout,
    #[error("couldn’t reach the media server. Check that it is running")]
    Connect,
    #[error("the connection to the media server was lost. Try again")]
    Transport,
    #[error("the connection to the media server is closed. Try again")]
    Closed,
    #[error("the media server didn’t accept the request")]
    InvalidHeader,
    #[error("the media server sent too much at once")]
    BodyTooLarge,
    #[error("the media server had a problem. Try again later")]
    Status { code: u16 },
    #[error("couldn’t read the media server’s answer. Try again")]
    InvalidPayload { resource: &'static str },
    #[error("this address doesn’t answer like a media server")]
    MissingIdentity,
    #[error("couldn’t reach the media server at any of its addresses")]
    NoEndpoint,
    #[error("these addresses belong to different servers")]
    MultipleIdentities,
    #[error("this is a different kind of media server")]
    WrongDialect,
    #[error("this account has no servers Akaru can use")]
    InvalidResources,
    #[error("this server doesn’t support {feature}")]
    Unsupported { feature: &'static str },
    #[error("the {field} can’t be used. Check it and try again")]
    InvalidInput { field: &'static str },
    #[error("Plex stopped the playback")]
    PlaybackTerminated { code: i32 },
    #[error("this version is no longer on the server. Choose another")]
    MissingVersion,
    #[error("the server didn’t send anything Akaru can play. Try another version")]
    NoPlayableStream,
    #[error("couldn’t open this channel. Try again")]
    LiveTuneWorker(#[source] tokio::task::JoinError),
    #[error("invalid recording option {id}")]
    InvalidRecordingOption { id: String },
}

impl ServerError {
    pub fn is_transient_transport(&self) -> bool {
        matches!(self, Self::Timeout | Self::Connect | Self::Transport)
    }
}

pub type ServerResult<T> = Result<T, ServerError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerFeature {
    QuickConnect,
    Trickplay,
    MediaSegments,
    Lyrics,
    AggregateFilters,
    HideFromResume,
    GlobalNextUp,
    NextUpRewatching,
    ResumeIncludesNextUp,
    DeviceRegistrationForEvents,
    RequiredPlaySessionId,
    RememberedTrackSelections,
    ScopedUserRoutes,
    PeopleThroughItems,
    MovieScopeThroughMediaType,
    PlaylistMediaType,
    MetadataNamePairs,
    Av1Transcode,
    RotateDisabledTranscodeCodecs,
    MpegTsLiveTv,
    WatchMarkOnStop,
    ServerDecidesWatched,
    DiscoverSeasons,
    GlobalContinueWatching,
}

impl ServerFeature {
    pub fn baseline(backend: ServerBackend) -> &'static [Self] {
        match backend {
            ServerBackend::Plex => &[
                Self::ServerDecidesWatched,
                Self::DiscoverSeasons,
                Self::GlobalContinueWatching,
            ],
            ServerBackend::Jellyfin | ServerBackend::Emby => &[Self::WatchMarkOnStop],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProfile {
    pub backend: ServerBackend,
    pub version: Option<String>,
    pub features: BTreeSet<ServerFeature>,
}

impl ServerProfile {
    pub fn new(backend: ServerBackend, version: Option<String>) -> Self {
        Self {
            backend,
            version,
            features: ServerFeature::baseline(backend).iter().copied().collect(),
        }
    }

    pub fn supports(&self, feature: ServerFeature) -> bool {
        self.features.contains(&feature)
    }

    pub fn version_at_least(&self, major: u32, minor: u32) -> bool {
        self.version
            .as_deref()
            .and_then(|version| {
                let mut pieces = version.split('.');
                Some((
                    pieces.next()?.parse::<u32>().ok()?,
                    pieces.next()?.parse::<u32>().ok()?,
                ))
            })
            .is_some_and(|version| version >= (major, minor))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Connecting,
    Online,
    Offline,
    Unauthorized,
    Forbidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Movie,
    Series,
    Season,
    Episode,
    Folder,
    Person,
    Collection,
    Playlist,
    Artist,
    Album,
    Track,
    Unknown,
    Book,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub id: LibraryId,
    pub name: String,
    pub kind: MediaKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub key: TitleKey,
    pub id: ServerItemId,
    pub title: String,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub kind: MediaKind,
    pub library: Option<LibraryId>,
    pub parent: Option<ServerItemId>,
    pub series: Option<ServerItemId>,
    pub series_title: Option<String>,
    pub year: Option<u32>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub duration: Option<Duration>,
    pub progress: Duration,
    pub played: bool,
    pub last_played: Option<String>,
    pub date_added: Option<String>,
    pub album_title: Option<String>,
    pub ids: IdLinks,
    pub artwork: ArtworkSet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub offset: u32,
    pub limit: u32,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: 50,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Year,
    DateAdded,
    LastPlayed,
    Random,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowseQuery {
    pub page: PageRequest,
    pub kind: Option<MediaKind>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub watched: Option<bool>,
    pub sort: Option<SortBy>,
    pub descending: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub genres: Vec<FilterValue>,
    pub years: Vec<FilterValue>,
    pub ratings: Vec<FilterValue>,
    pub tags: Vec<FilterValue>,
    pub sorts: Vec<SortBy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterValue {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    pub term: String,
    pub library: Option<LibraryId>,
    pub kind: Option<MediaKind>,
    pub limit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExternalSeason {
    pub tvdb: Option<u32>,
    pub tmdb: Option<u32>,
}

impl ExternalSeason {
    pub fn agreed(self) -> Option<u32> {
        self.tvdb.filter(|season| self.tmdb == Some(*season))
    }

    pub fn is_sequel(self) -> bool {
        self.tvdb
            .into_iter()
            .chain(self.tmdb)
            .any(|season| season > 1)
    }
}

#[derive(Clone, Debug)]
pub struct ExternalLookup<'a> {
    pub ids: &'a IdLinks,
    pub kind: MediaKind,
    pub titles: &'a [&'a str],
    pub year: Option<u32>,
    pub plex_guid: Option<&'a str>,
    pub season: Option<ExternalSeason>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubKind {
    ContinueWatching,
    NextUp,
    Latest,
    Related,
    Recommendations,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub id: HubId,
    pub title: String,
    pub kind: HubKind,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackRequest {
    pub item: ServerItemId,
    pub kind: MediaKind,
    pub version: Option<VersionId>,
    pub max_bitrate: Option<u32>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub burn_subtitles: bool,
    pub start: Duration,
}

impl PlaybackRequest {
    pub fn new(item: ServerItemId) -> Self {
        Self {
            item,
            kind: MediaKind::Unknown,
            version: None,
            max_bitrate: None,
            audio_stream: None,
            subtitle_stream: None,
            burn_subtitles: false,
            start: Duration::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMethod {
    DirectPlay,
    DirectStream,
    Transcode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playback {
    pub versions: Vec<MediaVersion>,
    pub selected: Option<VersionId>,
    pub method: PlayMethod,
    pub play_session: Option<String>,
    pub live_stream: Option<String>,
    pub stream_offset: Option<Duration>,
    pub markers: Vec<PlaybackMarker>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackMarker {
    pub kind: String,
    pub start: Duration,
    pub end: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaVersion {
    pub id: VersionId,
    pub name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub parts: Vec<MediaPart>,
    pub audio_languages: Vec<String>,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPart {
    pub stream: Url,
    pub duration: Option<Duration>,
    pub offset: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtitle {
    pub index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub forced: bool,
    pub external_url: Option<Url>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Started,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackUpdate {
    pub item: ServerItemId,
    pub state: PlaybackState,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub play_session: Option<String>,
    pub live_stream: Option<String>,
    pub version: Option<VersionId>,
    pub method: PlayMethod,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

impl PlaybackUpdate {
    pub fn new(item: ServerItemId, state: PlaybackState) -> Self {
        Self {
            item,
            state,
            position: Duration::ZERO,
            duration: None,
            play_session: None,
            live_stream: None,
            version: None,
            method: PlayMethod::DirectPlay,
            audio_stream: None,
            subtitle_stream: None,
        }
    }

    pub fn position_millis(&self) -> u64 {
        let position = self
            .duration
            .map_or(self.position, |duration| self.position.min(duration));

        duration_millis(position)
    }
}

pub fn duration_millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryChange {
    pub libraries: Vec<LibraryId>,
    pub added: Vec<ServerItemId>,
    pub updated: Vec<ServerItemId>,
    pub removed: Vec<ServerItemId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackPreferences {
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub remember_audio: bool,
    pub remember_subtitles: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditableMetadata {
    pub title: String,
    pub sort_title: String,
    pub original_title: String,
    pub year: Option<u32>,
    pub summary: String,
    pub studio: String,
    pub content_rating: String,
    pub genres: Vec<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataImageKind {
    Poster,
    Backdrop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerArtworkOption {
    pub key: String,
    pub thumbnail: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchQuery {
    pub title: String,
    pub year: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMatch {
    pub guid: String,
    pub name: String,
    pub year: Option<u32>,
    pub score: Option<u32>,
    pub thumb: Option<String>,
    pub summary: Option<String>,
    pub matched: bool,
}
