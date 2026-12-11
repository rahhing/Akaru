use std::{
    io::SeekFrom,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use librqbit::{Api, api::TorrentIdOrHash};
use satra_player::snapshot::{PlaybackStatistics, SnapshotCell};
use tokio::{
    io::AsyncSeekExt,
    runtime::Handle,
    sync::Semaphore,
    task::JoinHandle,
    time::{self, MissedTickBehavior},
};
use tokio_util::sync::CancellationToken;

use crate::{IMMEDIATE_BYTES, READ_AHEAD_BYTES, ReadyFile, open_file};

const CURSOR_BYTES: u64 = IMMEDIATE_BYTES + READ_AHEAD_BYTES;
const MAX_WINDOW_BYTES: u64 = 128 * 1024 * 1024;
const LOOKAHEAD_SECONDS: f64 = 30.0;
const PREFETCH_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Clone, Copy)]
pub(crate) struct FileGeometry {
    pub(crate) len: u64,
    pub(crate) offset: u64,
    pub(crate) piece_len: u64,
}

impl FileGeometry {
    pub(crate) fn pieces(self, start: u64, end: u64) -> Range<u64> {
        (self.offset + start) / self.piece_len..(self.offset + end).div_ceil(self.piece_len)
    }

    fn prefetch_start(
        self,
        position: u64,
        window: u64,
        mut have: impl FnMut(u64) -> bool,
    ) -> Option<u64> {
        let native_end = position.saturating_add(CURSOR_BYTES).min(self.len);
        let desired_end = position.saturating_add(window).min(self.len);

        if desired_end <= native_end || !self.pieces(position, native_end).all(&mut have) {
            return None;
        }

        let first_missing = self
            .pieces(native_end, desired_end)
            .find(|piece| !have(*piece))?;
        let missing_offset = (first_missing * self.piece_len).saturating_sub(self.offset);

        Some(missing_offset.min(desired_end - CURSOR_BYTES))
    }
}

fn window_bytes(statistics: &PlaybackStatistics, duration: Option<Duration>, file_len: u64) -> u64 {
    let bitrate: f64 = [statistics.video_bitrate, statistics.audio_bitrate]
        .into_iter()
        .flatten()
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .sum();
    let bytes_per_second = if bitrate > 0.0 {
        bitrate / 8.0
    } else {
        duration
            .filter(|duration| !duration.is_zero())
            .map_or(0.0, |duration| file_len as f64 / duration.as_secs_f64())
    };

    ((bytes_per_second * LOOKAHEAD_SECONDS).ceil() as u64).clamp(CURSOR_BYTES, MAX_WINDOW_BYTES)
}

#[derive(Clone)]
struct PrefetchSource {
    api: Api,
    file: Arc<ReadyFile>,
    snapshots: Arc<SnapshotCell>,
    budget: Arc<Semaphore>,
    cancellation: CancellationToken,
}

impl PrefetchSource {
    fn next_position(&self, uri: &str, position: u64) -> Option<u64> {
        let snapshot = self.snapshots.load();

        if snapshot.path.as_deref() != Some(uri) {
            return None;
        }

        let geometry = self.file.geometry;
        let window = window_bytes(&snapshot.statistics, snapshot.duration, geometry.len);

        if window == CURSOR_BYTES || position.saturating_add(CURSOR_BYTES) >= geometry.len {
            return None;
        }

        let hash = self.file.torrent.info_hash();
        let (pieces, _) = self.api.api_dump_haves(TorrentIdOrHash::Hash(hash)).ok()?;

        geometry.prefetch_start(position, window, |piece| {
            pieces.get(piece as usize).is_some_and(|bit| *bit)
        })
    }

    async fn run(self, position: Arc<AtomicU64>) {
        let uri = self.file.uri();
        let mut interval = time::interval(PREFETCH_INTERVAL);
        let mut stream = None;
        let mut stream_position = None;

        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                biased;
                _ = self.cancellation.cancelled() => return,
                _ = interval.tick() => {}
            }

            let Some(next) = self
                .next_position(&uri, position.load(Ordering::Relaxed))
                .filter(|_| self.budget.available_permits() != 0)
            else {
                stream = None;
                stream_position = None;

                continue;
            };

            if Some(next) == stream_position {
                continue;
            }

            if stream.is_none() {
                let Ok(mut slots) = Arc::clone(&self.budget).try_acquire_many_owned(2) else {
                    continue;
                };
                let slot = slots.split(1).expect("two reserved cursor slots");

                drop(slots);

                let Ok(Ok(cursor)) = time::timeout(
                    PREFETCH_INTERVAL,
                    open_file(&self.file.torrent, self.file.file),
                )
                .await
                else {
                    continue;
                };

                stream = Some((cursor, slot));
            }

            if let Some((cursor, _)) = stream.as_mut() {
                if cursor.seek(SeekFrom::Start(next)).await.is_ok() {
                    stream_position = Some(next);
                } else {
                    stream = None;
                    stream_position = None;
                }
            }
        }
    }
}

pub(crate) struct Prefetch {
    source: PrefetchSource,
    runtime: Handle,
    position: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

impl Prefetch {
    pub(crate) fn new(
        runtime: Handle,
        api: Api,
        file: Arc<ReadyFile>,
        snapshots: Arc<SnapshotCell>,
        budget: Arc<Semaphore>,
        cancellation: CancellationToken,
    ) -> Self {
        let source = PrefetchSource {
            api,
            file,
            snapshots,
            budget,
            cancellation,
        };
        let position = Arc::new(AtomicU64::new(0));

        let task = runtime.spawn(source.clone().run(Arc::clone(&position)));

        Self {
            source,
            runtime,
            position,
            task,
        }
    }

    pub(crate) fn advance(&self, bytes: u64) {
        self.position.fetch_add(bytes, Ordering::Relaxed);
    }

    pub(crate) fn seek(&mut self, position: u64) {
        if self.position.load(Ordering::Relaxed) == position {
            return;
        }

        self.task.abort();
        self.position = Arc::new(AtomicU64::new(position));
        self.task = self
            .runtime
            .spawn(self.source.clone().run(Arc::clone(&self.position)));
    }
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
