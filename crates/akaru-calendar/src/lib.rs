mod anilist;
mod cache;
mod dub;
mod filter;
mod model;
mod popular;

pub use anilist::AniListAiringSource;
pub use cache::{CachedFeed, DEFAULT_FEED_TTL, FeedCache};
pub use dub::{
    DUB_FEED_URL, DUB_SCHEDULE_URL, DubEndpoints, RockinChaosDubSource, parse_dub_feeds,
};
pub use filter::merge_and_filter;
pub use model::{
    CalendarEntry, CalendarQuery, CalendarSource, CalendarSourceKind, ReleaseFilter, ReleaseFlags,
    ReleaseKind, SourceOutcome, TimeRange, TrackedTitle,
};
pub use popular::{PopularEndpoints, PopularKind, PopularRelease, PopularSchedule, PopularSource};

#[derive(Debug, thiserror::Error)]
pub enum CalendarError {
    #[error(transparent)]
    AniList(#[from] akaru_anilist::Error),
    #[error(transparent)]
    Fetch(#[from] akaru_net::FetchError),
    #[error(transparent)]
    Store(#[from] akaru_store::StoreError),
    #[error("calendar feed {url} returned HTTP {status}")]
    FeedStatus { url: String, status: u16 },
    #[error("invalid JSON in calendar feed {url}")]
    FeedJson {
        url: String,
        source: serde_json::Error,
    },
    #[error("invalid cached popular releases")]
    PopularCache(#[source] serde_json::Error),
    #[error("invalid dub schedule JSON")]
    DubScheduleJson(#[source] serde_json::Error),
    #[error("invalid released dub episode JSON")]
    DubEpisodesJson(#[source] serde_json::Error),
    #[error("calendar feed request queue is closed")]
    FeedQueue(#[source] tokio::sync::AcquireError),
    #[error("calendar feed {url} is waiting to retry")]
    FeedBackoff { url: String },
}
