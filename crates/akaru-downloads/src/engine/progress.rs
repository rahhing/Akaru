use std::time::{Duration, Instant};

use super::{EngineInner, now_timestamp, update_job};
use crate::model::{DownloadEvent, DownloadJob, DownloadProgress, Payload};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub tell: Duration,
    pub keep: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            tell: Duration::from_millis(120),
            keep: Duration::from_millis(120),
        }
    }
}

pub(super) struct Pulse {
    told_at: Instant,
    kept_at: Instant,
    told: Option<DownloadProgress>,
}

impl Pulse {
    pub(super) fn new() -> Self {
        let now = Instant::now();

        Self {
            told_at: now,
            kept_at: now,
            told: None,
        }
    }
}

pub(super) fn maybe_emit_progress(inner: &EngineInner, job: &DownloadJob, pulse: &mut Pulse) {
    let pace = *inner.pace.read();

    if pulse.told_at.elapsed() >= pace.tell && pulse.told.as_ref() != Some(&job.progress) {
        pulse.told_at = Instant::now();
        pulse.told = Some(job.progress.clone());

        tell_progress(inner, job);
    }
    if pulse.kept_at.elapsed() >= pace.keep {
        pulse.kept_at = Instant::now();

        keep_progress(inner, job);
    }
}

pub(super) fn emit_progress(inner: &EngineInner, job: &DownloadJob) {
    keep_progress(inner, job);
    tell_progress(inner, job);
}

fn keep_progress(inner: &EngineInner, job: &DownloadJob) {
    let _ = update_job(&inner.store, &job.global_key, |entry| {
        entry.progress = job.progress.clone();
        if let (Payload::WebVideo(current), Payload::WebVideo(next)) =
            (&mut entry.payload, &job.payload)
        {
            current.joining = next.joining;
        }
        entry.updated_at = now_timestamp();
    });
}

fn tell_progress(inner: &EngineInner, job: &DownloadJob) {
    if let Some(worker) = inner.active.lock().get(&job.global_key) {
        *worker.progress.lock() = Some(job.progress.clone());
    }

    let _ = inner
        .events
        .send(DownloadEvent::Updated(Box::new(job.clone())));
}

pub(super) struct SpeedMeter {
    loaded: u64,
    window_start: Instant,
    window_bytes: u64,
    last_rate: u64,
}

impl SpeedMeter {
    pub(super) fn new() -> Self {
        Self {
            loaded: 0,
            window_start: Instant::now(),
            window_bytes: 0,
            last_rate: 0,
        }
    }

    pub(super) fn loaded(&self) -> u64 {
        self.loaded
    }

    pub(super) fn record(&mut self, delta: u64) -> u64 {
        self.loaded = self.loaded.saturating_add(delta);
        self.window_bytes = self.window_bytes.saturating_add(delta);

        let elapsed = self.window_start.elapsed();

        if elapsed >= Duration::from_millis(500) {
            let secs = elapsed.as_secs_f64();

            if secs > 0.0 {
                self.last_rate = (self.window_bytes as f64 / secs) as u64;
            }

            self.window_start = Instant::now();
            self.window_bytes = 0;
        }

        self.last_rate
    }
}
