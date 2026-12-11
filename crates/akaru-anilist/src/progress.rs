use akaru_types::{EpisodeRef, MediaDuration};
use serde::{Deserialize, Serialize};

use crate::{EntryPatch, ListDate, ListEntry, ListKey, ListStatus};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RewatchMode {
    #[default]
    Ask,
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProgressTarget {
    pub key: ListKey,
    pub number: u32,
    pub total: Option<u32>,
}

impl ProgressTarget {
    pub fn from_episode(
        key: ListKey,
        episode: &EpisodeRef,
        episode_total: Option<u32>,
    ) -> Option<Self> {
        match episode {
            EpisodeRef::Main { number } if *number > 0 => Some(Self {
                key,
                number: *number,
                total: episode_total,
            }),
            EpisodeRef::Movie => Some(Self {
                key,
                number: 1,
                total: Some(1),
            }),
            _ => None,
        }
    }

    pub fn watched(
        self,
        entry: Option<&ListEntry>,
        date: Option<ListDate>,
        rewatch: RewatchMode,
    ) -> ProgressDecision {
        let total = self
            .total
            .or_else(|| {
                let media = entry?.media.as_ref()?;

                match self.key.kind {
                    crate::MediaKind::Anime => media.episodes,
                    crate::MediaKind::Manga => media.chapters,
                }
            })
            .filter(|total| *total > 0);

        let progress = total.map_or(self.number, |total| self.number.min(total));

        if progress == 0 {
            return ProgressDecision::Unchanged;
        }

        let status = entry.map(|entry| entry.status).unwrap_or_default();
        let previous = entry.map(|entry| entry.progress).unwrap_or_default();

        if status != ListStatus::Completed && progress <= previous {
            return ProgressDecision::Unchanged;
        }

        if status == ListStatus::Completed && rewatch == RewatchMode::Ask {
            return ProgressDecision::AskRewatch;
        }

        let rewatching = matches!(status, ListStatus::Completed | ListStatus::Repeating);
        let complete = total == Some(progress);

        let next_status = match (complete, rewatching) {
            (true, _) => ListStatus::Completed,
            (false, true) => ListStatus::Repeating,
            (false, false) => ListStatus::Current,
        };

        ProgressDecision::Write(Box::new(EntryPatch {
            status: Some(next_status),
            progress: Some(progress),
            repeat: (rewatching && complete).then(|| {
                entry.map_or(1, |entry| {
                    entry.repeat.saturating_add(1).min(i32::MAX as u32)
                })
            }),
            started_at: date.filter(|_| entry.and_then(|entry| entry.started_at).is_none()),
            completed_at: date
                .filter(|_| complete && entry.and_then(|entry| entry.completed_at).is_none()),
            ..EntryPatch::default()
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ReadingUnit {
    Chapter,
    Volume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReadingProgress {
    pub unit: ReadingUnit,
    pub number: u32,
    pub total: Option<u32>,
}

impl ReadingProgress {
    pub(crate) fn advance(
        self,
        entry: Option<&ListEntry>,
        date: Option<ListDate>,
    ) -> ProgressDecision {
        let media = entry.and_then(|entry| entry.media.as_ref());
        let (previous, known_total) = match self.unit {
            ReadingUnit::Chapter => (
                entry.map(|entry| entry.progress),
                media.and_then(|media| media.chapters),
            ),
            ReadingUnit::Volume => (
                entry.map(|entry| entry.progress_volumes),
                media.and_then(|media| media.volumes),
            ),
        };
        let total = self.total.or(known_total).filter(|total| *total > 0);
        let number = self.number.min(total.unwrap_or(i32::MAX as u32));
        let status = entry.map(|entry| entry.status).unwrap_or_default();

        if number <= previous.unwrap_or_default() {
            return ProgressDecision::Unchanged;
        }

        let complete = total == Some(number);
        let status = match status {
            ListStatus::Completed => ListStatus::Completed,
            _ if complete => ListStatus::Completed,
            ListStatus::Repeating => ListStatus::Repeating,
            _ => ListStatus::Current,
        };

        ProgressDecision::Write(Box::new(EntryPatch {
            status: Some(status),
            progress: (self.unit == ReadingUnit::Chapter).then_some(number),
            progress_volumes: (self.unit == ReadingUnit::Volume).then_some(number),
            started_at: date.filter(|_| entry.and_then(|entry| entry.started_at).is_none()),
            completed_at: date
                .filter(|_| complete && entry.and_then(|entry| entry.completed_at).is_none()),
            ..EntryPatch::default()
        }))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressDecision {
    Unchanged,
    AskRewatch,
    Write(Box<EntryPatch>),
}

pub fn unwatched(entry: Option<&ListEntry>, remaining: u32) -> ProgressDecision {
    let Some(entry) = entry else {
        return ProgressDecision::Unchanged;
    };

    if entry.status == ListStatus::Completed || remaining >= entry.progress {
        return ProgressDecision::Unchanged;
    }

    ProgressDecision::Write(Box::new(EntryPatch {
        progress: Some(remaining),
        ..EntryPatch::default()
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatchThreshold(u8);

impl Default for WatchThreshold {
    fn default() -> Self {
        Self(80)
    }
}

impl WatchThreshold {
    pub const fn new(percent: u8) -> Option<Self> {
        if percent > 0 && percent <= 100 {
            Some(Self(percent))
        } else {
            None
        }
    }

    pub const fn percent(self) -> u8 {
        self.0
    }

    fn reached(self, position: MediaDuration, duration: MediaDuration) -> bool {
        duration.as_millis() > 0
            && u128::from(position.as_millis()) * 100
                >= u128::from(duration.as_millis()) * u128::from(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackSample {
    pub position: MediaDuration,
    pub duration: MediaDuration,
}

pub struct PlaybackSession {
    pub(crate) target: ProgressTarget,
    threshold: WatchThreshold,
    reached: bool,
    recorded: bool,
}

impl PlaybackSession {
    pub fn new(target: ProgressTarget, threshold: WatchThreshold) -> Self {
        Self {
            target,
            threshold,
            reached: false,
            recorded: false,
        }
    }

    pub fn observe(&mut self, sample: PlaybackSample) -> bool {
        self.reached |= self.threshold.reached(sample.position, sample.duration);

        self.reached && !self.recorded
    }

    pub fn stop(&mut self, final_sample: PlaybackSample) -> bool {
        self.observe(final_sample)
    }

    pub(crate) fn is_recorded(&self) -> bool {
        self.recorded
    }

    pub fn mark_recorded(&mut self) {
        self.recorded = true;
    }
}
