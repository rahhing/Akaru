use std::{future::Future, pin::Pin};

use satra_types::{AniListId, ArtworkSet, MalId, Timestamp, TitleKey};
use serde::{Deserialize, Serialize};

use crate::CalendarError;

#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize,
)]
pub enum ReleaseKind {
    #[default]
    Sub,
    Dub,
    Recording,
}

impl ReleaseKind {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Sub => "SUB",
            Self::Dub => "DUB",
            Self::Recording => "REC",
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize,
)]
pub struct ReleaseFlags {
    pub premiere: bool,
    pub finale: bool,
}

#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize,
)]
pub enum ReleaseFilter {
    #[default]
    Both,
    PreferSub,
    PreferDub,
    SubOnly,
    DubOnly,
}

impl ReleaseFilter {
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Both),
            1 => Some(Self::PreferSub),
            2 => Some(Self::PreferDub),
            3 => Some(Self::SubOnly),
            4 => Some(Self::DubOnly),
            _ => None,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Both => 0,
            Self::PreferSub => 1,
            Self::PreferDub => 2,
            Self::SubOnly => 3,
            Self::DubOnly => 4,
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum CalendarSourceKind {
    AniListAiring,
    RockinChaosDub,
    TmdbTv,
    LiveTv,
    Custom(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TimeRange {
    pub start: Timestamp,
    pub end: Timestamp,
}

impl TimeRange {
    pub const fn new(start: Timestamp, end: Timestamp) -> Self {
        Self { start, end }
    }

    pub fn contains(self, time: Timestamp) -> bool {
        time >= self.start && time < self.end
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedTitle {
    pub title_key: TitleKey,
    pub anilist_id: Option<AniListId>,
    pub mal_id: Option<MalId>,
    pub title: Option<String>,
    pub artwork: ArtworkSet,
    pub episode_count: Option<u32>,
    pub is_movie: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CalendarEntry {
    pub title_key: Option<TitleKey>,
    pub anilist_id: Option<AniListId>,
    pub mal_id: Option<MalId>,
    pub title: String,
    pub episode_number: u32,
    pub total_episodes: Option<u32>,
    pub air_time: Timestamp,
    pub release_kind: ReleaseKind,
    pub flags: ReleaseFlags,
    pub delayed: bool,
    pub artwork: ArtworkSet,
    pub source: CalendarSourceKind,
    pub is_movie: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CalendarQuery {
    pub ranges: Vec<TimeRange>,
    pub tracked: Vec<TrackedTitle>,
    pub force_refresh: bool,
}

impl CalendarQuery {
    pub fn contains(&self, time: Timestamp) -> bool {
        self.ranges.is_empty() || self.ranges.iter().any(|range| range.contains(time))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceOutcome {
    pub entries: Vec<CalendarEntry>,
    pub last_updated: Option<Timestamp>,
    pub delayed_indefinitely: usize,
    pub from_cache: bool,
}

pub trait CalendarSource: Send + Sync {
    fn kind(&self) -> CalendarSourceKind;

    fn cached(&self, query: &CalendarQuery) -> Result<Option<SourceOutcome>, CalendarError>;

    fn fetch<'a>(
        &'a self,
        query: &'a CalendarQuery,
    ) -> Pin<Box<dyn Future<Output = Result<SourceOutcome, CalendarError>> + Send + 'a>>;
}
