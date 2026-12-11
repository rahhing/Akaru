//! Bounded, opportunistic provider cache. Cached data is disposable; a cache
//! read or write failure must not make an otherwise working provider fail.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{Record, Store, StoreError, TableSpec};

const MEMORY_BYTES: usize = 4 * 1024 * 1024;
const MEMORY_ENTRIES: usize = 256;
const DISK_ENTRIES: usize = 4096;

#[derive(Deserialize, Serialize)]
struct Row {
    stored: u64,
    body: Vec<u8>,
}

impl Record for Row {}

#[derive(Default, Deserialize, Serialize)]
struct Index(BTreeMap<String, (u64, usize)>);

impl Record for Index {}

type HotRows = BTreeMap<String, (u64, Arc<[u8]>)>;

pub struct ReadCache {
    store: Arc<Store>,
    rows: TableSpec<&'static str, Row>,
    index: TableSpec<u8, Index>,
    hot: Mutex<HotRows>,
    retention: Duration,
    disk_bytes: usize,
}

impl ReadCache {
    pub fn new(
        store: Arc<Store>,
        rows_table: &'static str,
        index_table: &'static str,
        retention: Duration,
        disk_bytes: usize,
    ) -> Self {
        Self {
            store,
            rows: TableSpec::new(rows_table),
            index: TableSpec::new(index_table),
            hot: Mutex::default(),
            retention,
            disk_bytes,
        }
    }

    pub fn get(&self, key: &str, max_age: Duration) -> Option<Arc<[u8]>> {
        let now = now();
        let fresh = |stored| within(now, stored, max_age.min(self.retention));
        if let Some((_, body)) = self.hot.lock().ok()?.get(key).filter(|(at, _)| fresh(*at)) {
            return Some(body.clone());
        }
        let read = self.store.read().ok()?;
        let row = read.open_if_exists(&self.rows).ok()??.get(key).ok()??;
        if !fresh(row.stored) {
            return None;
        }
        let body = Arc::from(row.body);
        self.remember(key, row.stored, &body);
        Some(body)
    }

    pub fn put(&self, key: &str, body: Vec<u8>) {
        if key.len().saturating_add(body.len()) > self.disk_bytes {
            return;
        }
        let stored = now();
        let bytes = Arc::from(body.as_slice());
        let _ = self.persist(key, stored, body);
        self.remember(key, stored, &bytes);
    }

    fn remember(&self, key: &str, stored: u64, body: &Arc<[u8]>) {
        let size = key.len() + body.len();
        if size > MEMORY_BYTES {
            return;
        }
        let Ok(mut hot) = self.hot.lock() else { return };
        hot.remove(key);
        let mut total: usize = hot
            .iter()
            .map(|(key, (_, body))| key.len() + body.len())
            .sum();
        while total + size > MEMORY_BYTES || hot.len() >= MEMORY_ENTRIES {
            let Some(oldest) = hot
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some((_, data)) = hot.remove(&oldest) {
                total -= oldest.len() + data.len();
            }
        }
        hot.insert(key.to_owned(), (stored, body.clone()));
    }

    fn persist(&self, key: &str, stored: u64, body: Vec<u8>) -> Result<(), StoreError> {
        let write = self.store.write()?;
        {
            let mut rows = write.open(&self.rows)?;
            let mut index = write.open(&self.index)?;
            let mut entries = index.get(0)?.unwrap_or_default().0;
            let size = body.len() + key.len();
            entries.remove(key);

            let mut total = 0usize;
            let mut ordered = Vec::new();
            for (key, (at, size)) in &entries {
                total += size;
                ordered.push((*at, key.clone(), *size));
            }
            ordered.sort_unstable();
            for (at, old, bytes) in ordered {
                if !within(stored, at, self.retention)
                    || total + size > self.disk_bytes
                    || entries.len() >= DISK_ENTRIES
                {
                    entries.remove(&old);
                    rows.remove(old.as_str())?;
                    total -= bytes;
                }
            }
            rows.insert(key, &Row { stored, body })?;
            entries.insert(key.to_owned(), (stored, size));
            index.insert(0, &Index(entries))?;
        }
        write.commit()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn within(now: u64, stored: u64, max_age: Duration) -> bool {
    now.checked_sub(stored)
        .is_some_and(|age| u128::from(age) <= max_age.as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_new_front_cache_and_evicts_to_its_disk_budget() {
        let directory = tempfile::tempdir().unwrap();
        let db_path = directory.path().join("cache.redb");
        let cache = || {
            ReadCache::new(
                Arc::new(Store::open(&db_path).unwrap()),
                "cache_rows_test",
                "cache_index_test",
                Duration::from_secs(60),
                10,
            )
        };
        let first = cache();
        first.put("k1", vec![1; 8]);
        drop(first);
        assert_eq!(
            &*cache().get("k1", Duration::from_secs(60)).unwrap(),
            &[1; 8]
        );
        cache().put("k2", vec![2; 8]);
        assert!(cache().get("k1", Duration::from_secs(60)).is_none());
        assert_eq!(
            &*cache().get("k2", Duration::from_secs(60)).unwrap(),
            &[2; 8]
        );
    }

    #[test]
    fn expiry_and_clock_rollback_do_not_make_entries_fresh() {
        assert!(within(2000, 1000, Duration::from_secs(1)));
        assert!(!within(2001, 1000, Duration::from_secs(1)));
        assert!(!within(1000, 2000, Duration::from_secs(1)));
    }
}
