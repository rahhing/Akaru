use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use satra_store::{Record, Store, TableSpec, WriteTable};
use satra_types::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::{
    EpisodeHistoryTracker, HistoryEntry, HistoryTracker, MalProgress, MalTracker,
    SeriesProgressTracker, TrackerAccount, TrackerError, TrackerService, history::history_identity,
};

const HISTORY_BATCH: usize = 100;
const ROWS: TableSpec<(&str, u64), QueuedWrite> = TableSpec::new("tracker_queue");
const SERVICES: TableSpec<&str, ServiceState> = TableSpec::new("tracker_queue_service");

pub struct TrackerQueue {
    store: Arc<Store>,
    replays: [Mutex<()>; 32],
}

#[derive(Clone, Debug)]
pub struct PendingWrite {
    pub sequence: u64,
    pub intent: WriteIntent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteIntent {
    History {
        entry: HistoryEntry,
        watched: bool,
    },
    MalProgress {
        target: MalProgress,
        watched: bool,
        watched_at: Option<Timestamp>,
    },
}

satra_types::tagged_serde! {
    WriteIntent,
    "history" => History { entry, watched },
    "mal_progress" => MalProgress { target, watched, watched_at },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct QueuedWrite {
    identity: String,
    intent: WriteIntent,
}

impl Record for QueuedWrite {}

#[derive(Default, Deserialize, Serialize)]
struct ServiceState {
    sequence: u64,
    failures: u32,
    next_attempt_at: Option<Timestamp>,
}

impl Record for ServiceState {}

#[derive(Debug, Default)]
pub struct ReplayReport {
    pub sent: usize,
    pub remaining: usize,
    pub retry_at: Option<Timestamp>,
    pub failure: Option<TrackerError>,
}

enum ReplayTarget<'a> {
    History(&'a HistoryTracker),
    Mal(&'a MalTracker),
}

impl TrackerQueue {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            replays: std::array::from_fn(|_| Mutex::new(())),
        }
    }

    pub fn enqueue_history(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
        entries: impl IntoIterator<Item = HistoryEntry>,
        watched: bool,
    ) -> Result<usize, TrackerError> {
        if service == TrackerService::Mal {
            return Err(TrackerError::Unsupported(service));
        }

        let entries = entries.into_iter().filter_map(|mut entry| {
            let identity = history_identity(service, &entry.target)?;

            if watched {
                entry.watched_at.get_or_insert_with(Timestamp::now);
            } else {
                entry.watched_at = None;
            }

            Some(QueuedWrite {
                identity,
                intent: WriteIntent::History { entry, watched },
            })
        });

        self.enqueue(account, service, entries)
    }

    pub fn enqueue_progress(
        &self,
        account: &TrackerAccount,
        target: MalProgress,
        watched: bool,
        watched_at: Option<Timestamp>,
    ) -> Result<bool, TrackerError> {
        if watched && target.claimed().is_none() {
            return Ok(false);
        }

        let watched_at = watched.then(|| watched_at.unwrap_or_else(Timestamp::now));
        let next = QueuedWrite {
            identity: target.id.to_string(),
            intent: WriteIntent::MalProgress {
                target,
                watched,
                watched_at,
            },
        };

        Ok(self.enqueue(account, TrackerService::Mal, [next])? != 0)
    }

    fn enqueue(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
        writes: impl IntoIterator<Item = QueuedWrite>,
    ) -> Result<usize, TrackerError> {
        let key = account.storage_key(service);
        let mut writes = writes.into_iter().peekable();

        if writes.peek().is_none() {
            return Ok(0);
        }

        let transaction = self.store.write()?;
        let mut rows = transaction.open(&ROWS)?;
        let mut services = transaction.open(&SERVICES)?;

        let mut servicing = services.get(key.as_str())?.unwrap_or_default();
        let mut count = 0;
        let mut latest = rows
            .range((key.as_str(), 0)..=(key.as_str(), u64::MAX))?
            .map(|row| {
                let (key, write) = row?;

                Ok((write.identity, (key.value().1, write.intent)))
            })
            .collect::<Result<HashMap<_, _>, TrackerError>>()?;

        for write in writes {
            if insert(&mut rows, key.as_str(), &mut servicing, &mut latest, write)? {
                count += 1;
            }
        }

        services.insert(key.as_str(), &servicing)?;
        drop(rows);
        drop(services);
        transaction.commit()?;

        Ok(count)
    }

    pub fn pending(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
    ) -> Result<Vec<PendingWrite>, TrackerError> {
        self.pending_for_key(&account.storage_key(service))
    }

    fn pending_for_key(&self, key: &str) -> Result<Vec<PendingWrite>, TrackerError> {
        let transaction = self.store.read()?;
        let Some(rows) = transaction.open_if_exists(&ROWS)? else {
            return Ok(Vec::new());
        };

        rows.range((key, 0)..=(key, u64::MAX))?
            .map(|row| {
                let (key, row) = row?;
                let (_, sequence) = key.value();

                Ok(PendingWrite {
                    sequence,
                    intent: row.intent,
                })
            })
            .collect()
    }

    pub fn next_attempt_at(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
    ) -> Result<Option<Timestamp>, TrackerError> {
        self.retry_at(&account.storage_key(service))
    }

    fn retry_at(&self, key: &str) -> Result<Option<Timestamp>, TrackerError> {
        let transaction = self.store.read()?;
        let services = transaction.open_if_exists(&SERVICES)?;
        let state = services.map(|table| table.get(key)).transpose()?.flatten();

        Ok(state.and_then(|state| state.next_attempt_at))
    }

    pub async fn discard(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
        sequence: u64,
    ) -> Result<bool, TrackerError> {
        let key = account.storage_key(service);
        let _guard = self.lock_for(&key).lock().await;
        let transaction = self.store.write()?;
        let mut rows = transaction.open(&ROWS)?;

        let removed = rows.remove((key.as_str(), sequence))?;

        drop(rows);
        transaction.commit()?;

        Ok(removed)
    }

    pub async fn purge(
        &self,
        account: &TrackerAccount,
        service: TrackerService,
    ) -> Result<usize, TrackerError> {
        let key = account.storage_key(service);
        let _guard = self.lock_for(&key).lock().await;
        let transaction = self.store.write()?;
        let mut rows = transaction.open(&ROWS)?;
        let mut services = transaction.open(&SERVICES)?;
        let sequences = rows
            .range((key.as_str(), 0)..=(key.as_str(), u64::MAX))?
            .map(|row| row.map(|(key, _)| key.value().1))
            .collect::<Result<Vec<_>, _>>()?;

        for sequence in &sequences {
            rows.remove((key.as_str(), *sequence))?;
        }
        services.remove(key.as_str())?;
        drop(rows);
        drop(services);
        transaction.commit()?;

        Ok(sequences.len())
    }

    pub async fn replay_history(
        &self,
        tracker: &HistoryTracker,
        limit: usize,
    ) -> Result<ReplayReport, TrackerError> {
        self.replay(ReplayTarget::History(tracker), limit).await
    }

    pub async fn replay_progress(
        &self,
        tracker: &MalTracker,
        limit: usize,
    ) -> Result<ReplayReport, TrackerError> {
        self.replay(ReplayTarget::Mal(tracker), limit).await
    }

    async fn replay(
        &self,
        target: ReplayTarget<'_>,
        limit: usize,
    ) -> Result<ReplayReport, TrackerError> {
        let client = match target {
            ReplayTarget::History(tracker) => tracker.client(),
            ReplayTarget::Mal(tracker) => tracker.client(),
        };
        let key = client.account().storage_key(client.service());
        let epoch = client.auth_epoch();
        let _guard = self.lock_for(&key).lock().await;
        let rows = self.pending_for_key(&key)?;
        let mut report = ReplayReport {
            remaining: rows.len(),
            ..ReplayReport::default()
        };

        if report.remaining == 0 || limit == 0 {
            return Ok(report);
        }

        let now = Timestamp::now();

        if let Some(retry_at) = self.retry_at(&key)?.filter(|retry_at| *retry_at > now) {
            report.retry_at = Some(retry_at);

            return Ok(report);
        }

        let rows = &rows[..rows.len().min(limit)];

        let mut examined = 0;

        while examined < rows.len() {
            let selection = batch(&rows[examined..]);

            examined += selection.len();

            let batch = self.still_pending(&key, selection)?;

            if batch.is_empty() {
                continue;
            }

            let result = match client.ensure_epoch(epoch) {
                Ok(()) => target.send(&batch).await,
                Err(error) => Err(error),
            };

            match result {
                Ok(()) => {
                    self.acknowledge(&key, &batch)?;
                    report.sent += batch.len();
                }
                Err(error) => {
                    if error.retry_is_possible() {
                        report.retry_at = Some(self.defer(&key, &error)?);
                    }
                    report.failure = Some(error);
                    break;
                }
            }
        }

        report.remaining = self.pending_for_key(&key)?.len();

        Ok(report)
    }

    fn still_pending(
        &self,
        key: &str,
        selection: &[PendingWrite],
    ) -> Result<Vec<PendingWrite>, TrackerError> {
        let transaction = self.store.read()?;
        let rows = transaction.open(&ROWS)?;
        let mut batch = Vec::new();

        for row in selection {
            if rows.get((key, row.sequence))?.is_some() {
                batch.push(row.clone());
            }
        }

        Ok(batch)
    }

    fn acknowledge(&self, key: &str, batch: &[PendingWrite]) -> Result<(), TrackerError> {
        let transaction = self.store.write()?;
        let mut rows = transaction.open(&ROWS)?;
        let mut services = transaction.open(&SERVICES)?;

        let mut service = services.get(key)?.unwrap_or_default();

        for row in batch {
            rows.remove((key, row.sequence))?;
        }

        service.failures = 0;
        service.next_attempt_at = None;
        services.insert(key, &service)?;
        drop(rows);
        drop(services);
        transaction.commit()?;

        Ok(())
    }

    fn defer(&self, key: &str, error: &TrackerError) -> Result<Timestamp, TrackerError> {
        let transaction = self.store.write()?;
        let mut services = transaction.open(&SERVICES)?;

        let mut service = services.get(key)?.unwrap_or_default();

        service.failures = service.failures.saturating_add(1);

        let default = Duration::from_secs((1u64 << service.failures.min(12)).min(3600));
        let duration = match error {
            TrackerError::RateLimited {
                retry_after: Some(delay),
            } => *delay,
            _ => default,
        };
        let delay = duration.as_millis().min(i64::MAX as u128) as i64;
        let retry_at =
            Timestamp::from_unix_millis(Timestamp::now().unix_millis().saturating_add(delay));

        service.next_attempt_at = Some(retry_at);

        services.insert(key, &service)?;
        drop(services);
        transaction.commit()?;

        Ok(retry_at)
    }

    fn lock_for(&self, key: &str) -> &Mutex<()> {
        let mut hasher = DefaultHasher::new();

        key.hash(&mut hasher);

        &self.replays[hasher.finish() as usize % self.replays.len()]
    }
}

fn insert(
    rows: &mut WriteTable<'_, (&str, u64), QueuedWrite>,
    key: &str,
    service: &mut ServiceState,
    latest: &mut HashMap<String, (u64, WriteIntent)>,
    write: QueuedWrite,
) -> Result<bool, TrackerError> {
    if let Some((sequence, pending)) = latest.get(&write.identity) {
        match (pending, &write.intent) {
            (
                WriteIntent::MalProgress {
                    target: pending,
                    watched: true,
                    ..
                },
                WriteIntent::MalProgress {
                    target: next,
                    watched: true,
                    ..
                },
            ) if pending.claimed() >= next.claimed() => {
                return Ok(false);
            }
            (
                WriteIntent::MalProgress { watched: false, .. },
                WriteIntent::MalProgress { watched: true, .. },
            ) => {}
            _ => {
                rows.remove((key, *sequence))?;
            }
        }
    }

    service.sequence = service
        .sequence
        .checked_add(1)
        .ok_or(TrackerError::QueueSequence)?;
    rows.insert((key, service.sequence), &write)?;
    latest.insert(write.identity, (service.sequence, write.intent));

    Ok(true)
}

fn batch(rows: &[PendingWrite]) -> &[PendingWrite] {
    let size = match &rows[0].intent {
        WriteIntent::History { watched, .. } => rows.iter().take(HISTORY_BATCH)
            .take_while(|row| matches!(&row.intent, WriteIntent::History { watched: next, .. } if next == watched))
            .count(),
        WriteIntent::MalProgress { .. } => 1,
    };

    &rows[..size]
}

impl ReplayTarget<'_> {
    async fn send(&self, rows: &[PendingWrite]) -> Result<(), TrackerError> {
        match (self, &rows[0].intent) {
            (Self::History(tracker), WriteIntent::History { watched, .. }) => {
                let entries = rows
                    .iter()
                    .filter_map(|row| match &row.intent {
                        WriteIntent::History { entry, .. } => Some(entry.clone()),
                        WriteIntent::MalProgress { .. } => None,
                    })
                    .collect::<Vec<_>>();

                tracker.write_history(&entries, *watched).await
            }
            (
                Self::Mal(tracker),
                WriteIntent::MalProgress {
                    target, watched, ..
                },
            ) => tracker.mark_progress(*target, *watched).await,
            _ => Err(TrackerError::AccountMismatch),
        }
    }
}
