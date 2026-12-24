use std::time::{Duration, Instant};

use super::{EngineInner, now_timestamp, update_job};
use crate::model::{DownloadEvent, DownloadJob};

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

pub(super) fn maybe_emit_progress(inner: &EngineInner, job: &DownloadJob, last_emit: &mut Instant) {
    if last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
        *last_emit = Instant::now();

        emit_progress(inner, job);
    }
}

pub(super) fn emit_progress(inner: &EngineInner, job: &DownloadJob) {
    let _ = update_job(&inner.store, &job.global_key, |entry| {
        entry.progress = job.progress.clone();
        if let (crate::Payload::WebVideo(current), crate::Payload::WebVideo(next)) =
            (&mut entry.payload, &job.payload)
        {
            current.joining = next.joining;
        }
        entry.updated_at = now_timestamp();
    });
    let _ = inner
        .events
        .send(DownloadEvent::Updated(Box::new(job.clone())));
}

pub(super) struct SpeedMeter {
    window_start: Instant,
    window_bytes: u64,
    last_rate: u64,
}

impl SpeedMeter {
    pub(super) fn new() -> Self {
        Self {
            window_start: Instant::now(),
            window_bytes: 0,
            last_rate: 0,
        }
    }

    pub(super) fn record(&mut self, delta: u64) -> u64 {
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
