use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use akaru_store::Store;
use akaru_types::Timestamp;
use parking_lot::Mutex;
use tokio::time::sleep;
use url::Url;

use super::{
    ActiveWorker, EngineInner, JOBS, QueueHalt, expected_payload_bytes, load_job, now_timestamp,
    worker::run_worker,
};
use crate::{
    error::DownloadEngineError,
    model::{DownloadEvent, DownloadJob, DownloadState, Payload, QueueHaltReason, WaitReason},
};

pub(super) async fn scheduler_loop(inner: Arc<EngineInner>) {
    loop {
        if inner.shutdown.load(Ordering::SeqCst) {
            break;
        }

        let next_wakeup = schedule_pass(&inner);

        tokio::select! {
            _ = inner.notify.notified() => {}
            _ = inner.worker_token.cancelled() => break,
            _ = async {
                match next_wakeup {
                    Some(delay) => sleep(delay).await,
                    None => std::future::pending::<()>().await,
                }
            } => {}
        }
    }
}

fn schedule_pass(inner: &Arc<EngineInner>) -> Option<Duration> {
    if inner.shutdown.load(Ordering::SeqCst) {
        return None;
    }

    if !inner.rules.read().are_known() {
        return None;
    }

    let meta = inner.meta.read().clone();

    if meta.offline_mode {
        return None;
    }

    let root = meta
        .settings
        .custom_root
        .clone()
        .unwrap_or_else(|| inner.default_root.clone());
    let now = now_timestamp();
    let mut earliest_retry: Option<i64> = None;

    let halt = inner.queue_halted.read().clone();

    if let Some(QueueHalt {
        global_key,
        reason:
            QueueHaltReason::DiskFull {
                required_bytes,
                available_bytes,
            },
    }) = halt
    {
        let Ok(available) = inner.disk_probe.available_bytes(&root) else {
            return Some(Duration::from_secs(5));
        };
        let fits = match required_bytes {
            Some(bytes) => available >= bytes.saturating_add(meta.settings.min_free_bytes),
            None => available > available_bytes && available >= meta.settings.min_free_bytes,
        };
        let recovered = fits || !needs_room(&inner.store, &global_key);

        if !recovered || transition_disk_full_to_queued(inner).is_err() {
            return Some(Duration::from_secs(5));
        }
        *inner.queue_halted.write() = None;

        let _ = inner.events.send(DownloadEvent::QueueResumed);
    }

    let Ok(jobs) = load_all_jobs(&inner.store) else {
        return None;
    };

    let mut runnable = Vec::new();

    for job in jobs {
        match &job.state {
            DownloadState::Queued
            | DownloadState::Waiting {
                reason:
                    WaitReason::ServerLimit { .. }
                    | WaitReason::HostLimit { .. }
                    | WaitReason::GlobalLimit
                    | WaitReason::Offline
                    | WaitReason::NoWifi
                    | WaitReason::LowData,
            } => runnable.push(job),
            DownloadState::Failed {
                next_retry_at: Some(at),
                ..
            } => {
                if at.unix_millis() <= now.unix_millis() {
                    runnable.push(job);
                } else {
                    let wait = at.unix_millis().saturating_sub(now.unix_millis());

                    earliest_retry = Some(earliest_retry.map_or(wait, |prev| prev.min(wait)));
                }
            }
            _ => {}
        }
    }

    runnable.sort_by_key(|job| job.created_at);

    let active_snapshot = {
        let active = inner.active.lock();
        let mut by_source: HashMap<String, usize> = HashMap::new();
        let mut by_host: HashMap<String, usize> = HashMap::new();

        for worker in active.values() {
            *by_source.entry(worker.source_key.clone()).or_insert(0) += 1;
            *by_host.entry(worker.host.clone()).or_insert(0) += 1;
        }

        (active.len(), by_source, by_host)
    };
    let (mut active_total, mut by_source, mut by_host) = active_snapshot;

    for job in runnable {
        if inner.active.lock().contains_key(&job.global_key) {
            continue;
        }

        let source_key = job.source.concurrency_key();
        let host = primary_host(&job.payload);
        let source_limit = job.source.per_source_limit(&meta.settings);

        let rules_until_it_runs = inner.rules.read();
        let held_back = rules_until_it_runs.held_back(&job.global_key);
        let is_held_back = held_back.is_some();

        let wait_reason = if is_held_back {
            held_back
        } else if active_total >= meta.settings.global_concurrency {
            Some(WaitReason::GlobalLimit)
        } else if by_source.get(&source_key).copied().unwrap_or(0) >= source_limit {
            Some(WaitReason::ServerLimit {
                server_name: job.source.display_name(),
            })
        } else if !host.is_empty()
            && by_host.get(&host).copied().unwrap_or(0) >= meta.settings.host_concurrency
        {
            Some(WaitReason::HostLimit { host: host.clone() })
        } else {
            None
        };

        let previous_attempts = match &job.state {
            DownloadState::Failed { attempts, .. } => *attempts,
            _ => 0,
        };

        if let Some(reason) = wait_reason {
            let waiting = DownloadState::Waiting { reason };

            if (is_held_back || previous_attempts == 0)
                && job.state != waiting
                && let Ok(Some(updated)) = schedule_transition(&inner.store, &job, waiting, now)
            {
                let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
            }

            continue;
        }

        let remaining_required = expected_payload_bytes(&job.payload)
            .map(|total| total.saturating_sub(job.progress.downloaded_bytes));

        if let Some(required) = remaining_required
            && let Ok(available) = inner.disk_probe.available_bytes(&root)
            && available < required.saturating_add(meta.settings.min_free_bytes)
        {
            let reason = WaitReason::DiskFull {
                available_bytes: available,
                required_bytes: Some(required),
            };
            let halt = QueueHaltReason::DiskFull {
                available_bytes: available,
                required_bytes: Some(required),
            };

            let mut queue_halted = inner.queue_halted.write();
            let updated = if previous_attempts == 0 {
                let Ok(Some(updated)) =
                    schedule_transition(&inner.store, &job, DownloadState::Waiting { reason }, now)
                else {
                    continue;
                };
                Some(updated)
            } else {
                None
            };

            *queue_halted = Some(QueueHalt {
                global_key: job.global_key.clone(),
                reason: halt.clone(),
            });
            drop(queue_halted);

            if let Some(updated) = updated {
                let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
            }

            let _ = inner.events.send(DownloadEvent::QueueHalted(halt));

            return Some(Duration::from_secs(5));
        }

        if let Ok(Some(running)) =
            schedule_transition(&inner.store, &job, DownloadState::Running, now)
        {
            let token = inner.worker_token.child_token();
            let worker = Arc::new(ActiveWorker {
                token: token.clone(),
                source_key: source_key.clone(),
                host: host.clone(),
                progress: Mutex::default(),
            });

            inner
                .active
                .lock()
                .insert(job.global_key.clone(), Arc::clone(&worker));
            drop(rules_until_it_runs);

            active_total += 1;
            *by_source.entry(source_key).or_insert(0) += 1;
            *by_host.entry(host).or_insert(0) += 1;

            let _ = inner
                .events
                .send(DownloadEvent::Updated(Box::new(running.clone())));

            let job_inner = Arc::clone(inner);
            let job_root = root.clone();
            let settings = meta.settings.clone();

            let handle = inner.runtime.spawn(async move {
                run_worker(
                    job_inner,
                    worker,
                    running,
                    job_root,
                    settings,
                    previous_attempts,
                )
                .await;
            });
            let mut workers = inner.workers.lock();

            workers.retain(|existing| !existing.is_finished());
            workers.push(handle);
        }
    }

    earliest_retry.map(|ms| Duration::from_millis(u64::try_from(ms.max(10)).unwrap_or(1000)))
}

fn needs_room(store: &Store, global_key: &str) -> bool {
    load_job(store, global_key).is_ok_and(|job| {
        job.is_some_and(|job| {
            matches!(
                job.state,
                DownloadState::Running
                    | DownloadState::Failed { .. }
                    | DownloadState::Waiting {
                        reason: WaitReason::DiskFull { .. }
                    }
            )
        })
    })
}

fn load_all_jobs(store: &Store) -> Result<Vec<DownloadJob>, DownloadEngineError> {
    let read = store.read()?;
    let Some(table) = read.open_if_exists(&JOBS)? else {
        return Ok(Vec::new());
    };

    Ok(table
        .range(..)?
        .map(|row| row.map(|(_, job)| job))
        .collect::<Result<Vec<_>, _>>()?)
}

fn schedule_transition(
    store: &Store,
    snapshot: &DownloadJob,
    state: DownloadState,
    now: Timestamp,
) -> Result<Option<DownloadJob>, DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&JOBS)?;
    let key = snapshot.global_key.as_str();

    let Some(mut job) = table.get(key)? else {
        return Ok(None);
    };

    if job.state != snapshot.state || job.created_at != snapshot.created_at {
        return Ok(None);
    }
    if let Payload::WebVideo(web) = &mut job.payload {
        web.joining = false;
    }
    job.state = state;
    job.updated_at = now;
    table.insert(key, &job)?;
    drop(table);
    write.commit()?;

    Ok(Some(job))
}

pub(super) fn transition_queued_to_offline(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Queued
                | DownloadState::Running
                | DownloadState::Waiting {
                    reason: WaitReason::ServerLimit { .. }
                        | WaitReason::HostLimit { .. }
                        | WaitReason::GlobalLimit
                        | WaitReason::NoWifi
                        | WaitReason::LowData
                }
        ) {
            job.state = DownloadState::Waiting {
                reason: WaitReason::Offline,
            };
            job.progress.speed_bytes_per_sec = 0;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

pub(super) fn transition_offline_to_queued(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Waiting {
                reason: WaitReason::Offline
            }
        ) {
            job.state = DownloadState::Queued;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

fn transition_disk_full_to_queued(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull { .. }
            }
        ) {
            job.state = DownloadState::Queued;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

fn primary_host(payload: &Payload) -> String {
    let url = match payload {
        Payload::HttpFile(http) => Some(http.primary.source.url.as_str()),
        Payload::WebVideo(web) => Some(web.url.as_str()),
        Payload::HlsVod(hls) => Some(hls.playlist_url.as_str()),
        Payload::FileSet(set) => set.files.first().map(|entry| entry.source.url.as_str()),
        Payload::TorrentFile(_) | Payload::InlineFile { .. } => None,
    };

    url.and_then(|value| Url::parse(value).ok())
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
        .unwrap_or_default()
}
