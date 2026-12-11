use std::collections::BTreeMap;

use akaru_types::{AniListId, Timestamp};
use serde::{Deserialize, Serialize, Serializer};
use time::OffsetDateTime;

use crate::{
    Error, ListStatus, MediaKind, MediaSummary, MediaTitle, ReleaseDate,
    api::positive_id,
    graphql::{FuzzyDateInput, ListEntryFields, SaveVariables},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListKey {
    pub id: AniListId,
    #[serde(serialize_with = "serialize_media_kind")]
    pub kind: MediaKind,
}

impl ListKey {
    pub const fn anime(id: AniListId) -> Self {
        Self {
            id,
            kind: MediaKind::Anime,
        }
    }

    pub const fn manga(id: AniListId) -> Self {
        Self {
            id,
            kind: MediaKind::Manga,
        }
    }

    pub(crate) fn storage_id(self) -> u64 {
        let kind = match self.kind {
            MediaKind::Anime => 0,
            MediaKind::Manga => 1,
        };

        (kind << 32) | u64::from(self.id.get())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListDate {
    pub year: Option<i32>,
    pub month: Option<i32>,
    pub day: Option<i32>,
}

impl ListDate {
    pub fn from_utc(timestamp: Timestamp) -> Option<Self> {
        let epoch_nanos = i128::from(timestamp.unix_millis()) * 1_000_000;
        let date = OffsetDateTime::from_unix_timestamp_nanos(epoch_nanos)
            .ok()?
            .date();

        Some(Self {
            year: Some(date.year()),
            month: Some(i32::from(u8::from(date.month()))),
            day: Some(i32::from(date.day())),
        })
    }

    fn is_empty(self) -> bool {
        self == Self::default()
    }
}

impl From<ReleaseDate> for ListDate {
    fn from(date: ReleaseDate) -> Self {
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
        }
    }
}

impl From<ListDate> for FuzzyDateInput {
    fn from(date: ListDate) -> Self {
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListMedia {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub cover_url: Option<String>,
    pub episodes: Option<u32>,
    pub chapters: Option<u32>,
    pub volumes: Option<u32>,
}

impl ListMedia {
    pub fn from_summary(media: &MediaSummary) -> Self {
        Self {
            title: display_title(media.title.as_ref()),
            original_title: media.title.as_ref().and_then(|title| title.native.clone()),
            cover_url: media.cover_image.as_ref().and_then(|image| {
                image
                    .extra_large
                    .as_ref()
                    .or(image.large.as_ref())
                    .or(image.medium.as_ref())
                    .cloned()
            }),
            episodes: media.episodes.map(nonnegative),
            chapters: media.chapters.map(nonnegative),
            volumes: media.volumes.map(nonnegative),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ListEntry {
    pub key: ListKey,
    pub remote_id: Option<i32>,
    pub media: Option<ListMedia>,
    #[serde(serialize_with = "serialize_list_status")]
    pub status: ListStatus,
    pub progress: u32,
    pub progress_volumes: u32,
    pub repeat: u32,
    pub score_raw: u8,
    pub priority: i32,
    pub private: bool,
    pub notes: Option<String>,
    pub hidden_from_status_lists: bool,
    pub custom_lists: Vec<String>,
    pub advanced_scores: BTreeMap<String, f64>,
    pub started_at: Option<ListDate>,
    pub completed_at: Option<ListDate>,
    pub updated_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
}

impl ListEntry {
    pub fn new(key: ListKey) -> Self {
        Self {
            key,
            remote_id: None,
            media: None,
            status: ListStatus::Planning,
            progress: 0,
            progress_volumes: 0,
            repeat: 0,
            score_raw: 0,
            priority: 0,
            private: false,
            notes: None,
            hidden_from_status_lists: false,
            custom_lists: Vec::new(),
            advanced_scores: BTreeMap::new(),
            started_at: None,
            completed_at: None,
            updated_at: None,
            created_at: None,
        }
    }

    pub(crate) fn from_response(
        kind: MediaKind,
        user_id: i32,
        fields: ListEntryFields,
    ) -> Result<Self, Error> {
        let id = AniListId::new(positive_id(fields.media_id)? as u32);
        let remote_id = positive_id(fields.id)?;

        if fields.user_id != user_id {
            return Err(Error::UnexpectedEntryUser {
                expected: user_id,
                found: fields.user_id,
            });
        }

        if let Some(found) = fields.media.as_ref().and_then(|media| media.kind)
            && found != kind
        {
            return Err(Error::UnexpectedMediaKind {
                id,
                expected: kind,
                found,
            });
        }

        if let Some(media) = &fields.media
            && fields.media_id != media.id
        {
            return Err(Error::UnexpectedEntry {
                expected: ListKey { id, kind },
                found: ListKey {
                    id: AniListId::new(positive_id(media.id)? as u32),
                    kind,
                },
            });
        }

        let media = fields.media.map(|media| ListMedia {
            title: display_title(media.title.as_ref()),
            original_title: media.title.as_ref().and_then(|title| title.native.clone()),
            cover_url: media
                .cover_image
                .and_then(|image| image.extra_large.or(image.large).or(image.medium)),
            episodes: media.episodes.map(nonnegative),
            chapters: media.chapters.map(nonnegative),
            volumes: media.volumes.map(nonnegative),
        });

        let mut custom_lists: Vec<String> = match fields.custom_lists.map(|value| value.0) {
            Some(serde_json::Value::Object(lists)) => lists
                .into_iter()
                .filter_map(|(name, listed)| (listed.as_bool() == Some(true)).then_some(name))
                .collect(),
            Some(serde_json::Value::Array(lists)) => lists
                .into_iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };

        custom_lists.sort_unstable();
        custom_lists.dedup();

        let advanced_scores = match fields.advanced_scores.map(|value| value.0) {
            Some(serde_json::Value::Object(scores)) => scores
                .into_iter()
                .filter_map(|(name, score)| score.as_f64().map(|score| (name, score)))
                .collect(),
            _ => BTreeMap::new(),
        };

        Ok(Self {
            key: ListKey { id, kind },
            remote_id: Some(remote_id),
            media,
            status: fields.status.unwrap_or_default(),
            progress: nonnegative(fields.progress.unwrap_or_default()),
            progress_volumes: nonnegative(fields.progress_volumes.unwrap_or_default()),
            repeat: nonnegative(fields.repeat.unwrap_or_default()),
            score_raw: fields.score.unwrap_or_default().round().clamp(0.0, 100.0) as u8,
            priority: fields.priority.unwrap_or_default(),
            private: fields.private.unwrap_or_default(),
            notes: fields.notes.filter(|notes| !notes.is_empty()),
            hidden_from_status_lists: fields.hidden_from_status_lists.unwrap_or_default(),
            custom_lists,
            advanced_scores,
            started_at: fields
                .started_at
                .map(ListDate::from)
                .filter(|date| !date.is_empty()),
            completed_at: fields
                .completed_at
                .map(ListDate::from)
                .filter(|date| !date.is_empty()),
            updated_at: from_seconds(fields.updated_at),
            created_at: from_seconds(fields.created_at),
        })
    }

    pub(crate) fn version_matches(&self, other: &Self) -> bool {
        self.key == other.key
            && self.remote_id == other.remote_id
            && self.updated_at == other.updated_at
            && self.status == other.status
            && self.progress == other.progress
            && self.progress_volumes == other.progress_volumes
            && self.repeat == other.repeat
            && self.score_raw == other.score_raw
            && self.priority == other.priority
            && self.private == other.private
            && self.notes == other.notes
            && self.hidden_from_status_lists == other.hidden_from_status_lists
            && self.custom_lists == other.custom_lists
            && self.advanced_scores == other.advanced_scores
            && self.started_at == other.started_at
            && self.completed_at == other.completed_at
            && self.created_at == other.created_at
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct AdvancedScore {
    pub category: String,
    pub score: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct EntryPatch {
    pub media: Option<ListMedia>,
    #[serde(serialize_with = "serialize_optional_status")]
    pub status: Option<ListStatus>,
    pub progress: Option<u32>,
    pub progress_volumes: Option<u32>,
    pub repeat: Option<u32>,
    pub score_raw: Option<u8>,
    pub priority: Option<i32>,
    pub private: Option<bool>,
    pub notes: Option<String>,
    pub hidden_from_status_lists: Option<bool>,
    pub custom_lists: Option<Vec<String>>,
    pub advanced_scores: Option<Vec<AdvancedScore>>,
    pub started_at: Option<ListDate>,
    pub completed_at: Option<ListDate>,
}

impl EntryPatch {
    pub(crate) fn apply(&self, mut entry: ListEntry) -> ListEntry {
        macro_rules! copy_fields {
            ($($field:ident),+) => {
                $(if let Some(value) = self.$field {
                    entry.$field = value;
                })+
            };
        }

        copy_fields!(
            status,
            progress,
            progress_volumes,
            repeat,
            score_raw,
            priority,
            private,
            hidden_from_status_lists
        );

        if let Some(media) = &self.media {
            entry.media = Some(media.clone());
        }

        if let Some(notes) = &self.notes {
            entry.notes = (!notes.is_empty()).then(|| notes.clone());
        }

        if let Some(lists) = &self.custom_lists {
            entry.custom_lists = lists.clone();
            entry.custom_lists.sort_unstable();
            entry.custom_lists.dedup();
        }

        if let Some(scores) = &self.advanced_scores {
            entry.advanced_scores = scores
                .iter()
                .map(|score| (score.category.clone(), score.score))
                .collect();
        }

        if let Some(date) = self.started_at {
            entry.started_at = (!date.is_empty()).then_some(date);
        }

        if let Some(date) = self.completed_at {
            entry.completed_at = (!date.is_empty()).then_some(date);
        }

        entry
    }

    pub(crate) fn from_local(entry: &ListEntry) -> Self {
        Self {
            media: entry.media.clone(),
            status: Some(entry.status),
            progress: Some(entry.progress),
            progress_volumes: (entry.key.kind == MediaKind::Manga)
                .then_some(entry.progress_volumes),
            repeat: Some(entry.repeat),
            score_raw: Some(entry.score_raw),
            priority: Some(entry.priority),
            private: Some(entry.private),
            notes: entry.notes.clone(),
            hidden_from_status_lists: Some(entry.hidden_from_status_lists),
            custom_lists: (!entry.custom_lists.is_empty()).then(|| entry.custom_lists.clone()),
            advanced_scores: (!entry.advanced_scores.is_empty()).then(|| {
                entry
                    .advanced_scores
                    .iter()
                    .map(|(category, score)| AdvancedScore {
                        category: category.clone(),
                        score: *score,
                    })
                    .collect()
            }),
            started_at: entry.started_at,
            completed_at: entry.completed_at,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        if let Some(found) = self.score_raw.filter(|score| *score > 100) {
            return Err(Error::ScoreOutOfRange { found });
        }

        for (field, value) in [
            ("progress", self.progress),
            ("progressVolumes", self.progress_volumes),
            ("repeat", self.repeat),
        ] {
            if let Some(value) = value.filter(|value| i32::try_from(*value).is_err()) {
                return Err(Error::CounterOutOfRange { field, value });
            }
        }

        if let Some(score) = self
            .advanced_scores
            .iter()
            .flatten()
            .find(|score| !score.score.is_finite() || !(0.0..=100.0).contains(&score.score))
        {
            return Err(Error::AdvancedScoreOutOfRange {
                category: score.category.clone(),
                found: score.score,
            });
        }

        Ok(())
    }

    pub(crate) fn to_save_variables(&self, id: i32) -> SaveVariables {
        SaveVariables {
            media_id: id,
            status: self.status,
            progress: self.progress.map(|value| value as i32),
            progress_volumes: self.progress_volumes.map(|value| value as i32),
            repeat: self.repeat.map(|value| value as i32),
            score_raw: self.score_raw.map(i32::from),
            private: self.private,
            priority: self.priority,
            notes: self.notes.clone(),
            hidden_from_status_lists: self.hidden_from_status_lists,
            custom_lists: self.custom_lists.clone(),
            advanced_scores: self
                .advanced_scores
                .as_ref()
                .map(|scores| scores.iter().map(|score| score.score).collect()),
            started_at: self.started_at.map(Into::into),
            completed_at: self.completed_at.map(Into::into),
        }
    }
}

pub(crate) fn display_title(title: Option<&MediaTitle>) -> Option<String> {
    let title = title?;

    title
        .user_preferred
        .clone()
        .or_else(|| title.english.clone())
        .or_else(|| title.romaji.clone())
        .or_else(|| title.native.clone())
}

fn from_seconds(seconds: Option<i32>) -> Option<Timestamp> {
    seconds.map(|seconds| Timestamp::from_unix_millis(i64::from(seconds) * 1000))
}

fn nonnegative(number: i32) -> u32 {
    u32::try_from(number).unwrap_or_default()
}

fn serialize_media_kind<S: Serializer>(kind: &MediaKind, serializer: S) -> Result<S::Ok, S::Error> {
    let kind = match kind {
        MediaKind::Anime => "ANIME",
        MediaKind::Manga => "MANGA",
    };

    serializer.serialize_str(kind)
}

fn list_status_tag(status: ListStatus) -> &'static str {
    match status {
        ListStatus::Current => "CURRENT",
        ListStatus::Planning => "PLANNING",
        ListStatus::Completed => "COMPLETED",
        ListStatus::Dropped => "DROPPED",
        ListStatus::Paused => "PAUSED",
        ListStatus::Repeating => "REPEATING",
    }
}

fn serialize_list_status<S: Serializer>(
    status: &ListStatus,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(list_status_tag(*status))
}

fn serialize_optional_status<S: Serializer>(
    status: &Option<ListStatus>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    status.map(list_status_tag).serialize(serializer)
}
