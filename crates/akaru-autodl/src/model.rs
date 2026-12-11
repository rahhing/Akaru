use akaru_ext_seanime::types::AnimeTorrent;
use akaru_parse::habari;
use akaru_types::{EpisodeRef, Timestamp, TitleKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TitleComparison {
    Contains,
    #[default]
    Likely,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum EpisodeSelection {
    #[default]
    Any,
    Next,
    Exact(u32),
    Range {
        first: u32,
        last: u32,
    },
    Batches,
    Movie,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Filters {
    pub groups: Vec<String>,
    pub resolutions: Vec<u16>,
    pub terms: Vec<String>,
    pub excluded_terms: Vec<String>,
    pub min_seeders: Option<u32>,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Rule {
    pub id: u64,
    pub title: TitleKey,
    pub name: String,
    pub cover: Option<String>,
    pub aliases: Vec<String>,
    pub comparison: TitleComparison,
    pub episodes: EpisodeSelection,
    pub offset: i32,
    pub filters: Filters,
    pub providers: Vec<String>,
    pub profile: Option<u64>,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Condition {
    Group(String),
    Resolution(u16),
    Term(String),
    Seeders(u32),
    MinBytes(u64),
    MaxBytes(u64),
    Provider(String),
    Batch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ConditionMode {
    Score,
    Required,
    Blocking,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileCondition {
    pub condition: Condition,
    pub mode: ConditionMode,
    pub points: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScoringProfile {
    pub id: u64,
    pub name: String,
    pub conditions: Vec<ProfileCondition>,
    pub minimum_score: i32,
    pub delay_minutes: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Target {
    #[default]
    BuiltIn,
    QBittorrent,
    Transmission,
    Debrid,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Settings {
    pub enabled: bool,
    pub target: Target,
    pub feeds: Vec<Feed>,
    pub library_root: Option<String>,
    pub client_directory: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Feed {
    pub id: u64,
    pub name: String,
}

impl Feed {
    pub fn provider(&self) -> String {
        format!("rss:{}", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub provider: String,
    pub name: String,
    pub title: String,
    pub group: String,
    pub resolution: Option<u16>,
    pub seeders: Option<u32>,
    pub bytes: Option<u64>,
    pub episodes: Vec<u32>,
    pub batch: bool,
}

impl Release {
    pub fn parse(provider: impl Into<String>, name: impl Into<String>) -> Self {
        let name = name.into();
        let parsed = habari::parse(&name);
        let episodes: Vec<_> = parsed
            .episode_number
            .iter()
            .filter_map(|number| number.parse().ok())
            .collect();

        let batch = episodes.len() > 1 || name.to_ascii_lowercase().contains("batch");

        Self {
            provider: provider.into(),
            name,
            title: parsed.title,
            group: parsed.release_group,
            resolution: parse_resolution(&parsed.video_resolution),
            seeders: None,
            bytes: None,
            episodes,
            batch,
        }
    }

    pub fn from_provider(provider: impl Into<String>, torrent: &AnimeTorrent) -> Self {
        let mut release = Self::parse(provider, &torrent.name);

        release.batch |= torrent.is_batch;
        release.resolution = parse_resolution(&torrent.resolution).or(release.resolution);
        release.seeders = u32::try_from(torrent.seeders).ok();
        release.bytes = u64::try_from(torrent.size).ok().filter(|size| *size > 0);

        if !torrent.release_group.is_empty() {
            release.group.clone_from(&torrent.release_group);
        }
        if release.episodes.is_empty()
            && let Ok(number @ 1..) = u32::try_from(torrent.episode_number)
        {
            release.episodes.push(number);
        }

        release
    }
}

pub(crate) fn parse_resolution(value: &str) -> Option<u16> {
    let value = value.trim().to_ascii_lowercase();
    let height = value
        .rsplit_once('x')
        .map_or(value.as_str(), |(_, height)| height);

    height.trim_end_matches('p').parse().ok()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MatchedEpisodes {
    Single {
        episode: EpisodeRef,
        release_number: Option<u32>,
    },
    Batch {
        offset: i32,
        first: Option<u32>,
        last: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MatchHint {
    pub title: TitleKey,
    pub episodes: MatchedEpisodes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvaluationContext {
    pub now: Timestamp,
    pub next_episode: Option<u32>,
    pub aired_at: Option<Timestamp>,
    pub episode_count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub release: Release,
    pub hint: MatchHint,
    pub score: i32,
    pub ready_at: Timestamp,
}
