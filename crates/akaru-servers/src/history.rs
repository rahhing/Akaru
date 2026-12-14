use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use akaru_types::ServerItemId;
use async_trait::async_trait;

use crate::{MediaKind, ServerResult};

pub const HISTORY_PAGE_SIZE: u32 = 200;
pub const HISTORY_PAGE_LIMIT: u32 = 150;

#[async_trait]
pub trait PlaybackHistory: Send + Sync {
    async fn played_history(&self) -> ServerResult<PlayedHistory>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayedHistory {
    /// Latest known view per item, not reconstructed sessions.
    pub recent: BTreeMap<(i64, ServerItemId), (String, u64)>,
    pub movies: u64,
    pub episodes: u64,
    pub tracks: u64,
    pub other: u64,
    pub unique_items: u64,
    pub video_runtime_ms: u64,
    pub video_plays_with_runtime: u64,
    pub partial: bool,
    /// Last watch timestamp from the current user's view state; not a session log.
    pub last_viewed_days: BTreeMap<u64, u64>,
    pub plays_by_series: BTreeMap<String, u64>,
    pub plays_by_movie: BTreeMap<String, u64>,
    pub plays_by_library: BTreeMap<String, u64>,
}

impl PlayedHistory {
    pub fn note_view(&mut self, at: i64, id: ServerItemId, title: &str, plays: u64) {
        if at <= 0 || title.trim().is_empty() || plays == 0 {
            return;
        }
        self.recent
            .insert((at, id), (title.trim().chars().take(180).collect(), plays));
        if self.recent.len() > 48 {
            self.recent.pop_first();
        }
    }
}

#[derive(Default)]
pub struct HistoryAccumulator {
    seen: BTreeSet<ServerItemId>,
    pub totals: PlayedHistory,
}

impl HistoryAccumulator {
    pub fn add(
        &mut self,
        id: ServerItemId,
        kind: MediaKind,
        plays: u64,
        runtime: Option<Duration>,
    ) -> bool {
        if plays == 0 || !self.seen.insert(id) {
            return false;
        }
        let count = match kind {
            MediaKind::Movie => &mut self.totals.movies,
            MediaKind::Episode => &mut self.totals.episodes,
            MediaKind::Track => &mut self.totals.tracks,
            _ => &mut self.totals.other,
        };
        *count = count.saturating_add(plays);
        self.totals.unique_items += 1;
        if kind != MediaKind::Track
            && let Some(runtime) = runtime.filter(|time| !time.is_zero())
        {
            let millis = u64::try_from(runtime.as_millis()).unwrap_or(u64::MAX);
            self.totals.video_runtime_ms = self
                .totals
                .video_runtime_ms
                .saturating_add(millis.saturating_mul(plays));
            self.totals.video_plays_with_runtime =
                self.totals.video_plays_with_runtime.saturating_add(plays);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_views_are_bounded_by_time_not_arrival_order() {
        let mut history = PlayedHistory::default();
        for n in (1..=60).rev() {
            history.note_view(n, ServerItemId::new(n.to_string()), "Title", 3);
        }
        history.note_view(60, ServerItemId::new("60"), "Updated", 4);
        assert_eq!(history.recent.len(), 48);
        assert_eq!(history.recent.first_key_value().unwrap().0.0, 13);
        assert_eq!(history.recent.last_key_value().unwrap().1.1, 4);
    }

    #[test]
    fn totals_retain_replays_without_double_counting_the_same_library_item() {
        let mut history = HistoryAccumulator::default();
        for _ in 0..2 {
            history.add(
                ServerItemId::new("one"),
                MediaKind::Movie,
                3,
                Some(Duration::from_secs(60)),
            );
        }
        history.add(
            ServerItemId::new("two"),
            MediaKind::Track,
            2,
            Some(Duration::from_secs(10)),
        );
        history.add(ServerItemId::new("three"), MediaKind::Episode, 1, None);
        assert_eq!(history.totals.unique_items, 3);
        assert_eq!(history.totals.movies, 3);
        assert_eq!(history.totals.tracks, 2);
        assert_eq!(history.totals.episodes, 1);
        assert_eq!(history.totals.video_runtime_ms, 180_000);
        assert_eq!(history.totals.video_plays_with_runtime, 3);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryInventory {
    pub movies: u64,
    pub episodes: u64,
    pub tracks: u64,
    pub other: u64,
    pub known_bytes: u64,
    pub sized_items: u64,
    pub partial: bool,
    pub file_count: u64,
    pub video_runtime_ms: u64,
    pub bytes_by_resolution: BTreeMap<String, u64>,
    pub bytes_by_codec: BTreeMap<String, u64>,
    pub bytes_by_title: BTreeMap<String, u64>,
}

impl LibraryInventory {
    pub fn items(&self) -> u64 {
        self.movies + self.episodes + self.tracks + self.other
    }
}

pub struct InventoryPart {
    pub key: String,
    pub bytes: u64,
    pub resolution: Option<String>,
    pub codec: Option<String>,
}

#[derive(Default)]
pub struct InventoryAccumulator {
    items: BTreeSet<String>,
    files: BTreeSet<String>,
    pub totals: LibraryInventory,
}

impl InventoryAccumulator {
    pub fn add(
        &mut self,
        id: String,
        kind: MediaKind,
        sources: impl IntoIterator<Item = (String, u64)>,
    ) {
        self.add_detailed(
            id,
            kind,
            sources.into_iter().map(|(key, bytes)| InventoryPart {
                key,
                bytes,
                resolution: None,
                codec: None,
            }),
            None,
            None,
        );
    }

    pub fn add_detailed(
        &mut self,
        id: String,
        kind: MediaKind,
        sources: impl IntoIterator<Item = InventoryPart>,
        title: Option<String>,
        runtime_ms: Option<u64>,
    ) {
        if !self.items.insert(id) {
            return;
        }
        let count = match kind {
            MediaKind::Movie => &mut self.totals.movies,
            MediaKind::Episode => &mut self.totals.episodes,
            MediaKind::Track => &mut self.totals.tracks,
            _ => &mut self.totals.other,
        };
        *count += 1;
        let video = matches!(kind, MediaKind::Episode | MediaKind::Movie);
        if video {
            self.totals.video_runtime_ms = self
                .totals
                .video_runtime_ms
                .saturating_add(runtime_ms.unwrap_or_default());
        }
        let mut sized = false;
        let mut item_bytes = 0u64;
        for part in sources {
            if part.bytes == 0 {
                continue;
            }
            sized = true;
            if !self.files.insert(part.key) {
                continue;
            }
            self.totals.file_count = self.totals.file_count.saturating_add(1);
            item_bytes = item_bytes.saturating_add(part.bytes);
            if video {
                if let Some(resolution) = part.resolution {
                    add_bytes(&mut self.totals.bytes_by_resolution, resolution, part.bytes);
                }
                if let Some(codec) = part.codec {
                    add_bytes(&mut self.totals.bytes_by_codec, codec, part.bytes);
                }
            }
        }
        self.totals.sized_items += u64::from(sized);
        self.totals.known_bytes = self.totals.known_bytes.saturating_add(item_bytes);
        if let Some(title) = title.filter(|_| item_bytes > 0) {
            add_bytes(&mut self.totals.bytes_by_title, title, item_bytes);
        }
    }
}

fn add_bytes(map: &mut BTreeMap<String, u64>, label: String, bytes: u64) {
    let count = map.entry(label).or_default();
    *count = count.saturating_add(bytes);
}
