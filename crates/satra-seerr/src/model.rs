use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum MediaKind {
    Movie,
    Show,
}

impl MediaKind {
    pub fn path(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "tv",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "movie" => Some(Self::Movie),
            "tv" => Some(Self::Show),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Product {
    Overseerr,
    Jellyseerr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MediaServerKind {
    Plex,
    Jellyfin,
    Emby,
}

impl MediaServerKind {
    pub fn code(self) -> u8 {
        match self {
            Self::Plex => 1,
            Self::Jellyfin => 2,
            Self::Emby => 3,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Plex),
            2 => Some(Self::Jellyfin),
            3 => Some(Self::Emby),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Unknown,
    Pending,
    Processing,
    Partial,
    Available,
    Blocklisted,
    Deleted,
}

impl Availability {
    pub fn from_code(code: u8, product: Option<Product>) -> Self {
        match (code, product) {
            (2, _) => Self::Pending,
            (3, _) => Self::Processing,
            (4, _) => Self::Partial,
            (5, _) => Self::Available,
            (6, Some(Product::Overseerr)) | (7, Some(Product::Jellyseerr)) => Self::Deleted,
            (6 | 7, _) => Self::Blocklisted,
            _ => Self::Unknown,
        }
    }

    pub fn is_on_server(self) -> bool {
        matches!(self, Self::Partial | Self::Available)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestStatus {
    Pending,
    Approved,
    Declined,
    Failed,
    Completed,
}

impl RequestStatus {
    fn from_code(code: u8) -> Self {
        match code {
            2 => Self::Approved,
            3 => Self::Declined,
            4 => Self::Failed,
            5 => Self::Completed,
            _ => Self::Pending,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Approved)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicSettings {
    pub product: Product,
    pub application_title: String,
    pub local_login: bool,
    pub media_server_login: bool,
    pub media_server: Option<MediaServerKind>,
    pub movie_4k: bool,
    pub series_4k: bool,
    pub partial_requests: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Permissions(pub u64);

impl Permissions {
    const ADMIN: u64 = 2;
    const REQUEST: u64 = 32;
    const REQUEST_4K: u64 = 1024;
    const REQUEST_4K_MOVIE: u64 = 2048;
    const REQUEST_4K_TV: u64 = 4096;
    const REQUEST_ADVANCED: u64 = 8192;
    const REQUEST_MOVIE: u64 = 262_144;
    const REQUEST_TV: u64 = 524_288;

    fn any(self, bits: &[u64]) -> bool {
        self.0 & Self::ADMIN != 0 || bits.iter().any(|bit| self.0 & bit != 0)
    }

    pub fn can_request(self, kind: MediaKind) -> bool {
        match kind {
            MediaKind::Movie => self.any(&[Self::REQUEST, Self::REQUEST_MOVIE]),
            MediaKind::Show => self.any(&[Self::REQUEST, Self::REQUEST_TV]),
        }
    }

    pub fn can_request_4k(self, kind: MediaKind, settings: &PublicSettings) -> bool {
        match kind {
            MediaKind::Movie => {
                settings.movie_4k && self.any(&[Self::REQUEST_4K, Self::REQUEST_4K_MOVIE])
            }
            MediaKind::Show => {
                settings.series_4k && self.any(&[Self::REQUEST_4K, Self::REQUEST_4K_TV])
            }
        }
    }

    pub fn advanced(self) -> bool {
        self.any(&[Self::REQUEST_ADVANCED])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeerrUser {
    pub id: u32,
    pub display_name: Option<String>,
    pub permissions: Permissions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeasonStatus {
    pub number: u32,
    pub status: Availability,
    pub status_4k: Availability,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestSummary {
    pub id: u32,
    pub status: RequestStatus,
    pub is_4k: bool,
    pub seasons: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaInfo {
    pub status: Availability,
    pub status_4k: Availability,
    pub seasons: Vec<SeasonStatus>,
    pub requests: Vec<RequestSummary>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaSummary {
    pub kind: MediaKind,
    pub tmdb_id: u32,
    pub title: String,
    pub year: Option<u16>,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub vote_average: f64,
    pub media: Option<MediaInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub page: u32,
    pub total_pages: u32,
    pub results: Vec<T>,
}

impl<T> Page<T> {
    pub fn has_more(&self) -> bool {
        self.page < self.total_pages
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeasonDetails {
    pub number: u32,
    pub name: String,
    pub episode_count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaDetails {
    pub summary: MediaSummary,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub seasons: Vec<SeasonDetails>,
    pub anime: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Service {
    pub id: u32,
    pub name: String,
    pub is_4k: bool,
    pub is_default: bool,
    pub active_directory: Option<String>,
    pub active_profile_id: Option<u32>,
    pub active_anime_directory: Option<String>,
    pub active_anime_profile_id: Option<u32>,
    pub active_tags: Vec<u32>,
    pub active_anime_tags: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct QualityProfile {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RootFolder {
    pub id: u32,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Tag {
    pub id: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetails {
    pub server: Service,
    #[serde(default)]
    pub profiles: Vec<QualityProfile>,
    #[serde(default)]
    pub root_folders: Vec<RootFolder>,
    #[serde(default)]
    pub tags: Vec<Tag>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeasonSelection {
    All,
    Only(Vec<u32>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub server_id: u32,
    pub profile_id: Option<u32>,
    pub root_folder: Option<String>,
    pub tags: Option<Vec<u32>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRequest {
    pub kind: MediaKind,
    pub tmdb_id: u32,
    pub seasons: SeasonSelection,
    pub is_4k: bool,
    pub destination: Option<Destination>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRequest {
    pub id: u32,
    pub kind: MediaKind,
    pub tmdb_id: u32,
    pub status: RequestStatus,
    pub is_4k: bool,
    pub seasons: Vec<u32>,
    pub media_status: Availability,
    pub created_at: Option<String>,
}

pub(crate) mod wire {
    use serde::Deserialize;

    use super::{
        Availability, MediaDetails, MediaInfo, MediaKind, MediaServerKind, MediaSummary, Page,
        Permissions, Product, PublicSettings, RequestStatus, RequestSummary, SeasonDetails,
        SeasonStatus, SeerrUser, UserRequest,
    };

    const ANIME_KEYWORD: u32 = 210_024;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub struct Settings {
        initialized: bool,
        application_title: String,
        local_login: bool,
        media_server_login: bool,
        media_server_type: Option<u8>,
        movie_4k_enabled: bool,
        series_4k_enabled: bool,
        partial_requests_enabled: bool,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self {
                initialized: false,
                application_title: String::new(),
                local_login: true,
                media_server_login: true,
                media_server_type: None,
                movie_4k_enabled: false,
                series_4k_enabled: false,
                partial_requests_enabled: true,
            }
        }
    }

    impl Settings {
        pub fn into_domain(self) -> Option<PublicSettings> {
            self.initialized.then(|| PublicSettings {
                product: if self.media_server_type.is_some() {
                    Product::Jellyseerr
                } else {
                    Product::Overseerr
                },
                application_title: self.application_title,
                local_login: self.local_login,
                media_server_login: self.media_server_login,
                media_server: match self.media_server_type {
                    None => Some(MediaServerKind::Plex),
                    Some(code) => MediaServerKind::from_code(code),
                },
                movie_4k: self.movie_4k_enabled,
                series_4k: self.series_4k_enabled,
                partial_requests: self.partial_requests_enabled,
            })
        }
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct User {
        id: u32,
        #[serde(default)]
        display_name: Option<String>,
        permissions: u64,
    }

    impl User {
        pub fn into_domain(self) -> SeerrUser {
            SeerrUser {
                id: self.id,
                display_name: self.display_name.filter(|name| !name.trim().is_empty()),
                permissions: Permissions(self.permissions),
            }
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Season {
        season_number: u32,
        status: u8,
        status_4k: u8,
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct RequestSeason {
        season_number: u32,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Request {
        id: u32,
        #[serde(default)]
        status: u8,
        #[serde(default)]
        is_4k: bool,
        #[serde(default)]
        seasons: Vec<RequestSeason>,
        #[serde(default, rename = "type")]
        kind: Option<String>,
        #[serde(default)]
        media: Option<Media>,
        #[serde(default)]
        created_at: Option<String>,
    }

    impl Request {
        fn summary(&self) -> RequestSummary {
            RequestSummary {
                id: self.id,
                status: RequestStatus::from_code(self.status),
                is_4k: self.is_4k,
                seasons: self
                    .seasons
                    .iter()
                    .map(|season| season.season_number)
                    .collect(),
            }
        }

        pub fn status(&self) -> RequestStatus {
            RequestStatus::from_code(self.status)
        }

        pub fn id(&self) -> u32 {
            self.id
        }

        pub fn into_user_request(self, product: Option<Product>) -> Option<UserRequest> {
            let media = self.media.as_ref()?;
            let kind = self
                .kind
                .as_deref()
                .or(media.media_type.as_deref())
                .and_then(MediaKind::parse)?;
            let status = if self.is_4k {
                media.status_4k
            } else {
                media.status
            };

            Some(UserRequest {
                id: self.id,
                kind,
                tmdb_id: media.tmdb_id?,
                status: RequestStatus::from_code(self.status),
                is_4k: self.is_4k,
                seasons: self.summary().seasons,
                media_status: Availability::from_code(status, product),
                created_at: self.created_at,
            })
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub struct Media {
        tmdb_id: Option<u32>,
        media_type: Option<String>,
        status: u8,
        status_4k: u8,
        seasons: Vec<Season>,
        requests: Vec<Request>,
    }

    impl Media {
        fn into_domain(self, product: Option<Product>) -> MediaInfo {
            MediaInfo {
                status: Availability::from_code(self.status, product),
                status_4k: Availability::from_code(self.status_4k, product),
                seasons: self
                    .seasons
                    .into_iter()
                    .map(|season| SeasonStatus {
                        number: season.season_number,
                        status: Availability::from_code(season.status, product),
                        status_4k: Availability::from_code(season.status_4k, product),
                    })
                    .collect(),
                requests: self.requests.iter().map(Request::summary).collect(),
            }
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub struct Item {
        id: u32,
        media_type: Option<String>,
        title: Option<String>,
        name: Option<String>,
        overview: Option<String>,
        poster_path: Option<String>,
        backdrop_path: Option<String>,
        release_date: Option<String>,
        first_air_date: Option<String>,
        vote_average: Option<f64>,
        media_info: Option<Media>,
    }

    impl Item {
        pub fn into_domain(
            self,
            route: Option<MediaKind>,
            product: Option<Product>,
        ) -> Option<MediaSummary> {
            let kind = match self.media_type.as_deref() {
                Some(text) => MediaKind::parse(text)?,
                None => route?,
            };
            let title = self.title.or(self.name).filter(|title| !title.is_empty())?;
            let year = self
                .release_date
                .or(self.first_air_date)
                .and_then(|date| date.get(..4)?.parse().ok());

            Some(MediaSummary {
                kind,
                tmdb_id: self.id,
                title,
                year,
                overview: self.overview.unwrap_or_default(),
                poster_path: self.poster_path.filter(|path| path.starts_with('/')),
                backdrop_path: self.backdrop_path.filter(|path| path.starts_with('/')),
                vote_average: self.vote_average.unwrap_or_default(),
                media: self.media_info.map(|media| media.into_domain(product)),
            })
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct PageInfo {
        page: u32,
        pages: u32,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", bound(deserialize = "T: Deserialize<'de>"))]
    pub struct ItemPage<T> {
        page: Option<u32>,
        total_pages: Option<u32>,
        page_info: Option<PageInfo>,
        #[serde(default)]
        results: Vec<T>,
    }

    impl<T> ItemPage<T> {
        pub fn map<U>(self, convert: impl FnMut(T) -> Option<U>) -> Page<U> {
            let (page, total_pages) = match &self.page_info {
                Some(info) => (info.page, info.pages),
                None => (self.page.unwrap_or(1), self.total_pages.unwrap_or_default()),
            };

            Page {
                page,
                total_pages,
                results: self.results.into_iter().filter_map(convert).collect(),
            }
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct DetailSeason {
        season_number: u32,
        name: String,
        episode_count: u32,
    }

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Named {
        id: u32,
        name: String,
    }

    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub struct Details {
        #[serde(flatten)]
        item: Item,
        tagline: Option<String>,
        genres: Vec<Named>,
        seasons: Vec<DetailSeason>,
        keywords: Vec<Named>,
    }

    impl Details {
        pub fn into_domain(
            self,
            kind: MediaKind,
            product: Option<Product>,
        ) -> Option<MediaDetails> {
            Some(MediaDetails {
                anime: self
                    .keywords
                    .iter()
                    .any(|keyword| keyword.id == ANIME_KEYWORD),
                tagline: self.tagline.filter(|tagline| !tagline.is_empty()),
                genres: self.genres.into_iter().map(|genre| genre.name).collect(),
                seasons: self
                    .seasons
                    .into_iter()
                    .filter(|season| season.season_number > 0 && season.episode_count > 0)
                    .map(|season| SeasonDetails {
                        number: season.season_number,
                        name: season.name,
                        episode_count: season.episode_count,
                    })
                    .collect(),
                summary: self.item.into_domain(Some(kind), product)?,
            })
        }
    }

    #[derive(Default, Deserialize)]
    #[serde(default)]
    pub struct Message {
        pub message: Option<String>,
        pub error: Option<String>,
        pub status: Option<u16>,
        pub errors: Option<serde_json::Value>,
    }
}
