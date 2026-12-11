mod address;
mod client;
mod model;
mod plan;

use akaru_net::FetchError;
pub use client::{Credentials, Feed, Instance, SeerrClient, Session, SessionCookie};
pub use model::{
    Availability, Destination, MediaDetails, MediaInfo, MediaKind, MediaServerKind, MediaSummary,
    NewRequest, Page, Permissions, Product, PublicSettings, QualityProfile, RequestStatus,
    RequestSummary, RootFolder, SeasonDetails, SeasonSelection, SeasonStatus, SeerrUser, Service,
    ServiceDetails, Tag, UserRequest,
};
pub use plan::{Badge, Coverage, SeasonChoice, badge, movie_coverage, season_choices};

const TMDB_IMAGES: &str = "https://image.tmdb.org/t/p";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSize {
    Poster,
    Backdrop,
}

pub fn tmdb_image(path: &str, size: ImageSize) -> Option<String> {
    let size = match size {
        ImageSize::Poster => "w342",
        ImageSize::Backdrop => "w1280",
    };

    (path.starts_with('/') && !path.contains("..")).then(|| format!("{TMDB_IMAGES}/{size}{path}"))
}

#[derive(Debug, thiserror::Error)]
pub enum SeerrError {
    #[error("{input:?} is not a server address")]
    InvalidAddress { input: String },
    #[error("{scheme} addresses are not supported")]
    UnsupportedScheme { scheme: String },
    #[error("{host} is on the internet, so Akaru only connects to it over HTTPS")]
    CleartextToPublicHost { host: String },
    #[error("could not reach {url}")]
    Unreachable {
        url: String,
        #[source]
        source: FetchError,
    },
    #[error("the server did not answer {path} in time")]
    TimedOut { path: String },
    #[error("this address does not answer like Overseerr or Jellyseerr")]
    NotSeerr { status: Option<u16> },
    #[error("this Seerr server has not finished its setup")]
    NotInitialized,
    #[error("a sign-in page in front of the server answered with HTTP {status}")]
    AuthProxy { status: u16 },
    #[error("the server rejected these credentials")]
    CredentialsRejected,
    #[error("the server signed in without starting a session")]
    NoSessionCookie,
    #[error("the Seerr session has ended")]
    SessionExpired,
    #[error("this Seerr account may not do that")]
    PermissionDenied,
    #[error("{message}")]
    Refused { message: String },
    #[error("the server answered HTTP {status}")]
    Status {
        status: u16,
        message: Option<String>,
    },
    #[error("the server sent an unreadable answer for {path}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("Seerr has no {kind:?} with TMDB id {tmdb_id}")]
    MissingTitle { kind: MediaKind, tmdb_id: u32 },
}

impl SeerrError {
    fn probe_rank(&self) -> u8 {
        match self {
            Self::NotInitialized => 0,
            Self::AuthProxy { .. } => 1,
            Self::NotSeerr { .. } => 2,
            Self::TimedOut { .. } => 3,
            _ => 4,
        }
    }
}
