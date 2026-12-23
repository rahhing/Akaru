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
    #[error("{input} isn’t a server address")]
    InvalidAddress { input: String },
    #[error("the address must start with http:// or https://")]
    UnsupportedScheme { scheme: String },
    #[error("{host} is on the internet, so its address must start with https://")]
    CleartextToPublicHost { host: String },
    #[error("couldn’t reach the server. Check the address and try again")]
    Unreachable {
        url: String,
        #[source]
        source: FetchError,
    },
    #[error("the server took too long to answer. Try again")]
    TimedOut { path: String },
    #[error("there is no Overseerr or Jellyseerr at this address")]
    NotSeerr { status: Option<u16> },
    #[error("this Seerr server isn’t set up yet")]
    NotInitialized,
    #[error("the server is behind another sign-in page, which Akaru can’t use")]
    AuthProxy { status: u16 },
    #[error("wrong username or password. Try again")]
    CredentialsRejected,
    #[error("the server didn’t finish the sign-in. Try again")]
    NoSessionCookie,
    #[error("your Seerr sign-in has expired. Connect it again")]
    SessionExpired,
    #[error("your Seerr account isn’t allowed to do that")]
    PermissionDenied,
    #[error("{message}")]
    Refused { message: String },
    #[error("the server had a problem. Try again later")]
    Status {
        status: u16,
        message: Option<String>,
    },
    #[error("couldn’t read the server’s answer. Try again")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("Seerr doesn’t know this title")]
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
