use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use akaru_store::{Record, Store, TableSpec, WriteTransaction};
use akaru_types::{ProfileId, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    EntryPatch, Error, ListDate, ListEntry, ListKey, MediaKind, ProgressDecision, ProgressTarget,
    ReadingProgress, RewatchMode, unwatched,
};

const ENTRIES: TableSpec<(&str, u64), Row> = TableSpec::new("anilist_entries");
const COLLECTIONS: TableSpec<(&str, u8), CollectionRecord> = TableSpec::new("anilist_collections");
const OPERATIONS: TableSpec<(&str, u64), Queued> = TableSpec::new("anilist_operations");
const SEQUENCE: TableSpec<&str, Sequence> = TableSpec::new("anilist_operation_sequence");
const REFRESH_INTERVAL: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListScope {
    Local,
    Account,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshReason {
    Launch,
    Periodic,
    Foreground,
    Mutation,
}

#[derive(Clone, Debug)]
pub struct CollectionSnapshot {
    pub entries: Vec<ListEntry>,
    pub refreshed_at: Option<Timestamp>,
    pub pending_operations: usize,
    pub needs_reconciliation: bool,
}

impl CollectionSnapshot {
    pub fn should_refresh(&self, reason: RefreshReason, now: Timestamp) -> bool {
        match reason {
            RefreshReason::Launch | RefreshReason::Foreground => true,
            RefreshReason::Mutation => self.needs_reconciliation,
            RefreshReason::Periodic => {
                self.needs_reconciliation
                    || self.refreshed_at.is_none_or(|fetched| {
                        now.unix_millis().saturating_sub(fetched.unix_millis())
                            >= REFRESH_INTERVAL.as_millis() as i64
                    })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(transparent)]
pub struct OperationId(u64);

impl OperationId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum Mutation {
    Edit(Box<EntryPatch>),
    Delete,
    Push(Box<EntryPatch>),
    Watch {
        target: ProgressTarget,
        date: Option<ListDate>,
        rewatch: RewatchMode,
    },
    Unwatch {
        remaining: u32,
    },
    Read {
        progress: ReadingProgress,
        date: Option<ListDate>,
    },
}

impl Mutation {
    fn apply(&self, key: ListKey, entry: Option<ListEntry>) -> Option<ListEntry> {
        match self {
            Self::Edit(patch) => Some(patch.apply(entry.unwrap_or_else(|| ListEntry::new(key)))),
            Self::Push(patch) => entry.or_else(|| Some(patch.apply(ListEntry::new(key)))),
            Self::Delete => None,
            Self::Watch { .. } | Self::Unwatch { .. } | Self::Read { .. } => {
                match self.progress(entry.as_ref()) {
                    ProgressDecision::Write(patch) => {
                        Some(patch.apply(entry.unwrap_or_else(|| ListEntry::new(key))))
                    }
                    _ => entry,
                }
            }
        }
    }
    pub fn progress(&self, entry: Option<&ListEntry>) -> ProgressDecision {
        match self {
            Self::Watch {
                target,
                date,
                rewatch,
            } => target.watched(entry, *date, *rewatch),
            Self::Unwatch { remaining } => unwatched(entry, *remaining),
            Self::Read { progress, date } => progress.advance(entry, *date),
            _ => ProgressDecision::Unchanged,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Queued {
    pub id: OperationId,
    pub key: ListKey,
    pub occurred_at: Timestamp,
    pub observed_remote_id: Option<i32>,
    pub mutation: Mutation,
}

impl Queued {
    pub fn order(&self) -> (Timestamp, OperationId) {
        (self.occurred_at, self.id)
    }
}

impl Record for Queued {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Receipt {
    pub order: (Timestamp, OperationId),
    pub value: ReceiptValue,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) enum ReceiptValue {
    Saved(Box<ListEntry>),
    Deleted { remote_id: i32 },
}

#[derive(Default, Deserialize, Serialize)]
struct Row {
    entry: Option<ListEntry>,
    receipt: Option<Receipt>,
}

impl Record for Row {}

#[derive(Default, Deserialize, Serialize)]
struct CollectionRecord {
    refreshed_at: Option<Timestamp>,
    dirty: bool,
}

impl Record for CollectionRecord {}

#[derive(Deserialize, Serialize)]
struct Sequence(u64);

impl Record for Sequence {}

pub(crate) struct Lists {
    prefix: String,
    store: Arc<Store>,
}

impl Lists {
    pub fn new(profile: ProfileId, store: Arc<Store>) -> Self {
        Self {
            prefix: format!("{}:{}", profile.as_str().len(), profile.as_str()),
            store,
        }
    }

    pub fn scope(&self, account: Option<i32>) -> String {
        match account {
            Some(account) => format!("{}/account/{account}", self.prefix),
            None => format!("{}/local", self.prefix),
        }
    }

    pub fn snapshot(&self, scope: &str, kind: MediaKind) -> Result<CollectionSnapshot, Error> {
        let read = self.store.read()?;

        let collection = read
            .open_if_exists(&COLLECTIONS)?
            .map(|table| table.get((scope, kind_index(kind))))
            .transpose()?
            .flatten()
            .unwrap_or_default();
        let mut entries = BTreeMap::new();

        if let Some(table) = read.open_if_exists(&ENTRIES)? {
            for row in table.range(entry_range(scope, kind))? {
                let (id, row) = row?;

                if let Some(entry) = row.entry {
                    entries.insert(id.value().1, entry);
                }
            }
        }

        let mut operations = Vec::new();

        if let Some(table) = read.open_if_exists(&OPERATIONS)? {
            for item in table.range((scope, 0)..=(scope, u64::MAX))? {
                let (_, operation) = item?;

                if operation.key.kind == kind {
                    operations.push(operation);
                }
            }
        }

        operations.sort_by_key(Queued::order);

        let pending_operations = operations.len();

        for op in operations {
            let id = op.key.storage_id();
            let entry = entries.remove(&id);

            if let Some(entry) = op.mutation.apply(op.key, entry) {
                entries.insert(id, entry);
            }
        }

        Ok(CollectionSnapshot {
            entries: entries.into_values().collect(),
            refreshed_at: collection.refreshed_at,
            pending_operations,
            needs_reconciliation: collection.dirty,
        })
    }

    pub fn modify<T>(
        &self,
        scope: &str,
        key: ListKey,
        remote: bool,
        occurred_at: Timestamp,
        decide: impl FnOnce(Option<&ListEntry>) -> (Option<Mutation>, T),
    ) -> Result<(Option<OperationId>, T), Error> {
        let write = self.store.write()?;
        let row = write
            .open(&ENTRIES)?
            .get((scope, key.storage_id()))?
            .unwrap_or_default();
        let observed_remote_id = row.entry.as_ref().and_then(|entry| entry.remote_id);
        let mut current = row.entry;

        if remote {
            for op in Self::pending_for_key(&write, scope, key)? {
                current = op.mutation.apply(key, current);
            }
        }

        let (mutation, result) = decide(current.as_ref());
        let Some(mutation) = mutation else {
            return Ok((None, result));
        };

        match &mutation {
            Mutation::Edit(patch) | Mutation::Push(patch) => patch.validate()?,
            Mutation::Watch { .. } | Mutation::Unwatch { .. } | Mutation::Read { .. } => {
                if let ProgressDecision::Write(patch) = mutation.progress(current.as_ref()) {
                    patch.validate()?;
                }
            }
            Mutation::Delete => {}
        }

        let id = if remote {
            Some(Self::append(
                &write,
                scope,
                key,
                occurred_at,
                observed_remote_id,
                mutation,
            )?)
        } else {
            let mut table = write.open(&ENTRIES)?;

            if let Some(mut entry) = mutation.apply(key, current) {
                entry.created_at.get_or_insert(occurred_at);
                entry.updated_at = Some(occurred_at);

                table.insert(
                    (scope, key.storage_id()),
                    &Row {
                        entry: Some(entry),
                        receipt: None,
                    },
                )?;
            } else {
                table.remove((scope, key.storage_id()))?;
            }

            None
        };

        write.commit()?;

        Ok((id, result))
    }

    pub fn push_local(
        &self,
        scope: &str,
        entries: Vec<ListEntry>,
        occurred_at: Timestamp,
    ) -> Result<Vec<OperationId>, Error> {
        let write = self.store.write()?;
        let mut pending = BTreeSet::new();

        {
            let operations = write.open(&OPERATIONS)?;

            for row in operations.range((scope, 0)..=(scope, u64::MAX))? {
                let (_, op) = row?;

                if matches!(op.mutation, Mutation::Push(_)) {
                    pending.insert(op.key.storage_id());
                }
            }
        }

        let mut ids = Vec::new();

        for entry in entries {
            if pending.insert(entry.key.storage_id()) {
                let patch = EntryPatch::from_local(&entry);

                patch.validate()?;

                let timestamp = entry.updated_at.unwrap_or(occurred_at);
                let id = Self::append(
                    &write,
                    scope,
                    entry.key,
                    timestamp,
                    None,
                    Mutation::Push(Box::new(patch)),
                )?;

                ids.push(id);
            }
        }

        write.commit()?;

        Ok(ids)
    }

    pub fn pending(&self, scope: &str) -> Result<Vec<Queued>, Error> {
        let read = self.store.read()?;
        let mut queued = Vec::new();

        if let Some(table) = read.open_if_exists(&OPERATIONS)? {
            for row in table.range((scope, 0)..=(scope, u64::MAX))? {
                queued.push(row?.1);
            }
        }

        queued.sort_by_key(Queued::order);

        Ok(queued)
    }

    pub fn receipt(&self, scope: &str, key: ListKey) -> Result<Option<Receipt>, Error> {
        let read = self.store.read()?;

        if let Some(table) = read.open_if_exists(&ENTRIES)? {
            return Ok(table
                .get((scope, key.storage_id()))?
                .and_then(|row| row.receipt));
        }

        Ok(None)
    }

    pub fn resolve(
        &self,
        scope: &str,
        op: &Queued,
        entry: Option<ListEntry>,
        receipt: Option<ReceiptValue>,
    ) -> Result<(), Error> {
        let write = self.store.write()?;

        {
            let id = (scope, op.key.storage_id());
            let mut entries = write.open(&ENTRIES)?;

            let previous = entries.get(id)?.and_then(|row| row.receipt);
            let mutated = receipt.is_some();
            let receipt = receipt
                .map(|value| Receipt {
                    order: op.order(),
                    value,
                })
                .or(previous);

            entries.insert(id, &Row { entry, receipt })?;
            write.open(&OPERATIONS)?.remove((scope, op.id.get()))?;

            if mutated {
                let mut collections = write.open(&COLLECTIONS)?;
                let key = (scope, kind_index(op.key.kind));

                let mut collection = collections.get(key)?.unwrap_or_default();

                collection.dirty = true;
                collections.insert(key, &collection)?;
            }
        }

        write.commit()?;

        Ok(())
    }

    pub fn replace_collection(
        &self,
        scope: &str,
        kind: MediaKind,
        entries: BTreeMap<u64, ListEntry>,
        fetched: Timestamp,
    ) -> Result<(), Error> {
        let write = self.store.write()?;

        {
            let mut table = write.open(&ENTRIES)?;
            let mut removed = Vec::new();

            for row in table.range(entry_range(scope, kind))? {
                let (key, row) = row?;
                let id = key.value().1;

                if !entries.contains_key(&id)
                    && !matches!(
                        row.receipt,
                        Some(Receipt {
                            value: ReceiptValue::Deleted { .. },
                            ..
                        })
                    )
                {
                    removed.push(id);
                }
            }

            for id in removed {
                table.remove((scope, id))?;
            }

            for (id, entry) in entries {
                let key = (scope, id);
                let receipt = table.get(key)?.and_then(|row| row.receipt).filter(|receipt| {
                    matches!(&receipt.value, ReceiptValue::Saved(saved) if saved.version_matches(&entry))
                });

                table.insert(
                    key,
                    &Row {
                        entry: Some(entry),
                        receipt,
                    },
                )?;
            }

            write.open(&COLLECTIONS)?.insert(
                (scope, kind_index(kind)),
                &CollectionRecord {
                    refreshed_at: Some(fetched),
                    dirty: false,
                },
            )?;
        }

        write.commit()?;

        Ok(())
    }

    fn pending_for_key(
        write: &WriteTransaction,
        scope: &str,
        key: ListKey,
    ) -> Result<Vec<Queued>, Error> {
        let table = write.open(&OPERATIONS)?;
        let mut queued = Vec::new();

        for row in table.range((scope, 0)..=(scope, u64::MAX))? {
            let (_, operation) = row?;

            if operation.key == key {
                queued.push(operation);
            }
        }

        queued.sort_by_key(Queued::order);

        Ok(queued)
    }

    fn append(
        write: &WriteTransaction,
        scope: &str,
        key: ListKey,
        occurred_at: Timestamp,
        observed_remote_id: Option<i32>,
        mutation: Mutation,
    ) -> Result<OperationId, Error> {
        let mut sequence = write.open(&SEQUENCE)?;

        let next = sequence
            .get(scope)?
            .map_or(0, |value| value.0)
            .checked_add(1)
            .ok_or(Error::OperationSequenceExhausted)?;

        sequence.insert(scope, &Sequence(next))?;

        let id = OperationId(next);

        write.open(&OPERATIONS)?.insert(
            (scope, next),
            &Queued {
                id,
                key,
                occurred_at,
                observed_remote_id,
                mutation,
            },
        )?;

        Ok(id)
    }
}

fn kind_index(kind: MediaKind) -> u8 {
    match kind {
        MediaKind::Anime => 0,
        MediaKind::Manga => 1,
    }
}

fn entry_range(scope: &str, kind: MediaKind) -> std::ops::RangeInclusive<(&str, u64)> {
    let base = u64::from(kind_index(kind)) << 32;

    (scope, base)..=(scope, base | u64::from(u32::MAX))
}
