use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

use akaru_types::Timestamp;
use tokio::fs;

use super::{
    ActiveWorker, EngineInner, QueueHalt,
    coverage::Attempt,
    files::{delete_job_files, map_io_error},
    http_transfer::{download_attachments, download_http_with_resume},
    now_timestamp,
    progress::{Pulse, SpeedMeter, maybe_emit_progress},
    update_job,
};
use crate::{
    error::{DownloadEngineError, DownloadErrorClass},
    hls::{download_hls_vod, hls_output_extension},
    model::{
        DownloadEvent, DownloadJob, DownloadProgress, DownloadState, EngineSettings,
        FileSetPayload, HlsVodPayload, HttpFilePayload, Payload, QueueHaltReason,
        TorrentFilePayload, WaitReason,
    },
    storage::{part_temp_path, resolve_relative},
};

pub(super) async fn run_worker(
    inner: Arc<EngineInner>,
    worker: Arc<ActiveWorker>,
    mut job: DownloadJob,
    root: PathBuf,
    settings: EngineSettings,
    previous_attempts: u32,
) {
    let global_key = job.global_key.clone();
    let had = job.progress.downloaded_bytes;
    let mut speed_meter = SpeedMeter::new();

    let result = tokio::select! {
        biased;
        _ = worker.token.cancelled() => Err(WorkerStop::Cancelled),
        outcome = execute_payload(&inner, &mut job, &root, &settings, &mut speed_meter) => outcome,
    };

    inner.active.lock().remove(&global_key);

    match result {
        Ok(()) => {
            let kept = update_job(&inner.store, &global_key, |entry| {
                entry.state = DownloadState::Completed;
                entry.progress = job.progress.clone();
                entry.progress.speed_bytes_per_sec = 0;
                entry.resolved_primary_path = job.resolved_primary_path.clone();
                entry.resolved_part_paths = job.resolved_part_paths.clone();
                entry.resolved_attachment_paths = job.resolved_attachment_paths.clone();
                entry.completed_at = Some(now_timestamp());
                entry.updated_at = now_timestamp();
            });

            match kept {
                Ok(updated) => {
                    let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
                }
                Err(DownloadEngineError::NotFound(_)) => delete_job_files(&inner, &root, &job),
                Err(_) => {}
            }
        }
        Err(WorkerStop::Cancelled) => keep_last_progress(&inner, &job),
        Err(WorkerStop::Failed { error, required }) => {
            if error == DownloadErrorClass::DiskFull {
                let available = inner.disk_probe.available_bytes(&root).unwrap_or(0);

                let halt = QueueHaltReason::DiskFull {
                    available_bytes: available,
                    required_bytes: required,
                };

                *inner.queue_halted.write() = Some(QueueHalt {
                    global_key: global_key.clone(),
                    reason: halt.clone(),
                });

                if let Ok(updated) = update_job(&inner.store, &global_key, |entry| {
                    entry.progress = job.progress.clone();
                    entry.state = DownloadState::Waiting {
                        reason: WaitReason::DiskFull {
                            available_bytes: available,
                            required_bytes: required,
                        },
                    };
                    entry.progress.speed_bytes_per_sec = 0;
                    entry.updated_at = now_timestamp();
                }) {
                    let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
                }

                let _ = inner.events.send(DownloadEvent::QueueHalted(halt));
            } else {
                let attempt = Attempt {
                    payload: &job.payload,
                    error: &error,
                    loaded: speed_meter.loaded(),
                    gained: job.progress.downloaded_bytes.saturating_sub(had),
                    earlier: previous_attempts,
                };
                let tally = inner.coverage.read().tally(&attempt, settings.max_retries);
                let attempts = tally.attempts;

                let next_retry_at = if tally.was_the_last {
                    None
                } else {
                    let shift = attempts.saturating_sub(1).min(10);
                    let exp = settings
                        .base_retry_delay_ms
                        .saturating_mul(1_u64 << shift)
                        .min(settings.max_retry_delay_ms);
                    let delay_ms = match &error {
                        DownloadErrorClass::RateLimited {
                            retry_after_ms: Some(retry),
                        } => exp.max(*retry),
                        _ => exp,
                    };

                    Some(Timestamp::from_unix_millis(
                        now_timestamp()
                            .unix_millis()
                            .saturating_add(i64::try_from(delay_ms).unwrap_or(30_000)),
                    ))
                };

                if let Ok(updated) = update_job(&inner.store, &global_key, |entry| {
                    entry.progress = job.progress.clone();
                    entry.state = DownloadState::Failed {
                        error,
                        attempts,
                        next_retry_at,
                    };
                    entry.progress.speed_bytes_per_sec = 0;
                    entry.updated_at = now_timestamp();
                }) {
                    let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
                }
            }
        }
    }

    inner.notify.notify_one();
}

fn keep_last_progress(inner: &EngineInner, job: &DownloadJob) {
    let stopped = DownloadProgress {
        speed_bytes_per_sec: 0,
        ..job.progress.clone()
    };
    let mut moved = false;

    let kept = update_job(&inner.store, &job.global_key, |entry| {
        moved = entry.progress != stopped;
        entry.progress = stopped;
    });

    if moved && let Ok(updated) = kept {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
    }
}

pub(super) enum WorkerStop {
    Cancelled,
    Failed {
        error: DownloadErrorClass,
        required: Option<u64>,
    },
}

impl From<DownloadErrorClass> for WorkerStop {
    fn from(error: DownloadErrorClass) -> Self {
        Self::Failed {
            error,
            required: None,
        }
    }
}

impl WorkerStop {
    pub(super) fn disk_full(bytes: u64) -> Self {
        Self::Failed {
            error: DownloadErrorClass::DiskFull,
            required: Some(bytes),
        }
    }
}

async fn execute_payload(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    root: &Path,
    settings: &EngineSettings,
    speed_meter: &mut SpeedMeter,
) -> Result<(), WorkerStop> {
    let mut pulse = Pulse::new();

    match job.payload.clone() {
        Payload::WebVideo(web) => {
            return super::web_video::execute(inner, job, web, root, settings, &mut pulse).await;
        }
        Payload::HttpFile(http) => {
            execute_http_file(inner, job, &http, root, settings, speed_meter, &mut pulse).await?;
        }
        Payload::HlsVod(hls) => {
            execute_hls_vod(inner, job, &hls, root, speed_meter, &mut pulse).await?;
        }
        Payload::FileSet(set) => {
            execute_file_set(inner, job, &set, root, settings, speed_meter, &mut pulse).await?;
        }
        Payload::TorrentFile(torrent) => {
            execute_torrent(
                inner,
                job,
                &torrent,
                root,
                settings,
                speed_meter,
                &mut pulse,
            )
            .await?;
        }
        Payload::InlineFile {
            bytes,
            relative_path,
        } => {
            let target = resolve_relative(root, &relative_path)
                .map_err(|_| DownloadErrorClass::InvalidPath)?;
            let temp = part_temp_path(&target);

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|error| map_io_error(&error))?;
            }

            fs::write(&temp, &bytes)
                .await
                .map_err(|error| map_io_error(&error))?;

            if fs::metadata(&target).await.is_ok() {
                fs::remove_file(&target)
                    .await
                    .map_err(|error| map_io_error(&error))?;
            }

            fs::rename(&temp, &target)
                .await
                .map_err(|error| map_io_error(&error))?;

            job.progress.downloaded_bytes = bytes.len() as u64;
            job.resolved_primary_path = Some(relative_path);
        }
    }

    let attachment_paths = download_attachments(inner, &inner.client, &job.attachments, root).await;

    job.resolved_attachment_paths = attachment_paths;

    Ok(())
}

async fn execute_torrent(
    inner: &EngineInner,
    job: &mut DownloadJob,
    torrent: &TorrentFilePayload,
    root: &Path,
    settings: &EngineSettings,
    speed: &mut SpeedMeter,
    pulse: &mut Pulse,
) -> Result<(), WorkerStop> {
    let target = resolve_relative(root, &torrent.relative_path)
        .map_err(|_| DownloadErrorClass::InvalidPath)?;
    let mut staging = target.as_os_str().to_owned();

    staging.push(".torrent");

    let staging = PathBuf::from(staging);
    let bytes = match fs::metadata(&target).await {
        Ok(metadata) if metadata.len() == torrent.bytes => metadata.len(),
        _ => {
            let magnet = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.torrent_magnet(&torrent.secret))
                .ok_or(DownloadErrorClass::MissingSource)?;

            if !staging.exists()
                && inner
                    .disk_probe
                    .available_bytes(root)
                    .is_ok_and(|available| {
                        available < torrent.bytes.saturating_add(settings.min_free_bytes)
                    })
            {
                return Err(WorkerStop::disk_full(torrent.bytes));
            }

            let mut last = 0;

            let bytes = akaru_torrent::download_file(
                &magnet,
                torrent.index,
                &staging,
                &target,
                || inner.shares_torrents.load(Ordering::Relaxed),
                |current| {
                    let current = current.min(torrent.bytes);
                    let rate = speed.record(current.saturating_sub(last));

                    last = current;
                    job.progress.downloaded_bytes = current;
                    job.progress.speed_bytes_per_sec = rate;

                    maybe_emit_progress(inner, job, pulse);
                },
            )
            .await
            .map_err(|error| match error {
                akaru_torrent::TorrentError::StartupTimeout(_) => DownloadErrorClass::Timeout,
                akaru_torrent::TorrentError::FileMissing { .. } => {
                    DownloadErrorClass::MissingSource
                }
                akaru_torrent::TorrentError::Staging(error)
                | akaru_torrent::TorrentError::Move(error)
                | akaru_torrent::TorrentError::Unavailable(error) => map_io_error(&error),
                _ => DownloadErrorClass::Transport,
            })?;

            if bytes != torrent.bytes {
                return Err(DownloadErrorClass::ChecksumMismatch.into());
            }

            bytes
        }
    };

    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);
    job.resolved_primary_path = Some(torrent.relative_path.clone());
    job.resolved_part_paths.clear();

    Ok(())
}

async fn execute_http_file(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    http: &HttpFilePayload,
    root: &Path,
    settings: &EngineSettings,
    speed_meter: &mut SpeedMeter,
    pulse: &mut Pulse,
) -> Result<(), WorkerStop> {
    let parts: Vec<_> = http.parts().collect();
    let total_parts = u32::try_from(parts.len()).unwrap_or(u32::MAX);
    let mut completed_bytes_base = 0_u64;
    let mut resolved_parts = Vec::new();

    for (index, part) in parts.iter().enumerate() {
        let target = resolve_relative(root, &part.relative_path)
            .map_err(|_| DownloadErrorClass::InvalidPath)?;
        let part_bytes = download_http_with_resume(
            inner,
            &part.source,
            &target,
            root,
            settings.min_free_bytes,
            |current_bytes, total_part_bytes, delta| {
                let speed = speed_meter.record(delta);

                job.progress.downloaded_bytes = completed_bytes_base.saturating_add(current_bytes);

                if parts.len() == 1 && total_part_bytes.is_some() {
                    job.progress.total_bytes = total_part_bytes;
                }

                job.progress.speed_bytes_per_sec = speed;
                maybe_emit_progress(inner, job, pulse);
            },
        )
        .await?;

        completed_bytes_base = completed_bytes_base.saturating_add(part_bytes);
        job.progress.downloaded_bytes = completed_bytes_base;
        job.progress.completed_units = u32::try_from(index + 1).unwrap_or(u32::MAX);
        job.progress.total_units = Some(total_parts);

        if index == 0 {
            job.resolved_primary_path = Some(part.relative_path.clone());
        } else {
            resolved_parts.push(part.relative_path.clone());
        }
    }

    job.resolved_part_paths = resolved_parts;

    if parts.len() > 1 || job.progress.total_bytes.is_none() {
        job.progress.total_bytes = Some(completed_bytes_base);
    }

    Ok(())
}

async fn execute_hls_vod(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    hls: &HlsVodPayload,
    root: &Path,
    speed_meter: &mut SpeedMeter,
    pulse: &mut Pulse,
) -> Result<(), DownloadErrorClass> {
    let initial_target =
        resolve_relative(root, &hls.relative_path).map_err(|_| DownloadErrorClass::InvalidPath)?;
    let (bytes, total_segments, is_fmp4) = download_hls_vod(
        &inner.client,
        &hls.playlist_url,
        &hls.headers,
        &initial_target,
        hls.variant_policy,
        |downloaded, completed_segs, total_segs, delta| {
            let speed = speed_meter.record(delta);

            job.progress.downloaded_bytes = downloaded;
            job.progress.completed_units = completed_segs;
            job.progress.total_units = Some(total_segs);
            job.progress.speed_bytes_per_sec = speed;
            maybe_emit_progress(inner, job, pulse);
        },
    )
    .await?;

    let expected_ext = hls_output_extension(is_fmp4);
    let final_relative = adjust_hls_extension(&hls.relative_path, expected_ext);
    let final_target =
        resolve_relative(root, &final_relative).map_err(|_| DownloadErrorClass::InvalidPath)?;

    if final_target != initial_target {
        if let Some(parent) = final_target.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|err| map_io_error(&err))?;
        }

        fs::rename(&initial_target, &final_target)
            .await
            .map_err(|err| map_io_error(&err))?;
    }

    job.resolved_primary_path = Some(final_relative);
    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);
    job.progress.completed_units = total_segments;
    job.progress.total_units = Some(total_segments);

    Ok(())
}

async fn execute_file_set(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    set: &FileSetPayload,
    root: &Path,
    settings: &EngineSettings,
    speed_meter: &mut SpeedMeter,
    pulse: &mut Pulse,
) -> Result<(), WorkerStop> {
    let dir_rel = set.directory.trim_end_matches('/');
    let _ = resolve_relative(root, dir_rel).map_err(|_| DownloadErrorClass::InvalidPath)?;
    let total_files = u32::try_from(set.files.len()).unwrap_or(u32::MAX);
    let mut accumulated_bytes = 0_u64;
    let mut resolved = Vec::with_capacity(set.files.len());

    for (index, entry) in set.files.iter().enumerate() {
        let rel = if dir_rel.is_empty() {
            entry.relative_path.clone()
        } else {
            format!("{dir_rel}/{}", entry.relative_path.trim_start_matches('/'))
        };
        let target = resolve_relative(root, &rel).map_err(|_| DownloadErrorClass::InvalidPath)?;
        let file_bytes = download_http_with_resume(
            inner,
            &entry.source,
            &target,
            root,
            settings.min_free_bytes,
            |current_bytes, _, delta| {
                let speed = speed_meter.record(delta);

                job.progress.downloaded_bytes = accumulated_bytes.saturating_add(current_bytes);
                job.progress.speed_bytes_per_sec = speed;
                maybe_emit_progress(inner, job, pulse);
            },
        )
        .await?;

        accumulated_bytes = accumulated_bytes.saturating_add(file_bytes);
        job.progress.downloaded_bytes = accumulated_bytes;
        job.progress.completed_units = u32::try_from(index + 1).unwrap_or(u32::MAX);
        job.progress.total_units = Some(total_files);
        resolved.push(rel);
        maybe_emit_progress(inner, job, pulse);
    }

    job.resolved_primary_path = Some(dir_rel.to_owned());
    job.resolved_part_paths = resolved;
    job.progress.total_bytes = Some(accumulated_bytes);

    Ok(())
}

fn adjust_hls_extension(relative_path: &str, ext: &str) -> String {
    match relative_path.rsplit_once('.') {
        Some((stem, current)) if current.eq_ignore_ascii_case("m3u8") => {
            format!("{stem}.{ext}")
        }
        Some((stem, _)) => format!("{stem}.{ext}"),
        None => format!("{relative_path}.{ext}"),
    }
}
