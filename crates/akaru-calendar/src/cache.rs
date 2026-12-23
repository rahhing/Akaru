use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
    time::Duration,
};

use akaru_net::{FetchRequest, ScopedClient};
use akaru_store::{Record, Store, TableSpec};
use akaru_types::{AniListId, Timestamp};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::Semaphore;

use crate::{CalendarEntry, CalendarError, TimeRange};

pub const DEFAULT_FEED_TTL: Duration = Duration::from_secs(3 * 60 * 60);

const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

const FEED_TABLE: TableSpec<&str, CachedFeed> = TableSpec::new("calendar_feed_cache");
const FEED_FAILURES: TableSpec<&str, FeedFailure> = TableSpec::new("calendar_feed_failures");
const ENTRIES_TABLE: TableSpec<&str, CachedWindows> = TableSpec::new("calendar_entries_cache");

type FeedRequests = BTreeMap<(usize, String), Weak<Semaphore>>;

static FEED_REQUESTS: Mutex<FeedRequests> = Mutex::new(BTreeMap::new());

#[derive(Deserialize, Serialize)]
struct FeedFailure(Timestamp);

impl Record for FeedFailure {}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CachedFeed {
    pub fetched_at: Timestamp,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: Vec<u8>,
}

impl Record for CachedFeed {}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct CachedEntries {
    pub fetched_at: Timestamp,
    pub range: Option<TimeRange>,
    pub tracked: Vec<AniListId>,
    pub entries: Vec<CalendarEntry>,
}

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct CachedWindows(pub Vec<CachedEntries>);

impl Record for CachedWindows {}

fn within(window: Duration, from: Timestamp, now: Timestamp) -> bool {
    let elapsed = now.unix_millis().saturating_sub(from.unix_millis());

    u64::try_from(elapsed).is_ok_and(|elapsed| elapsed < window.as_millis() as u64)
}

#[derive(Clone)]
pub struct FeedCache {
    store: Arc<Store>,
    client: ScopedClient,
    ttl: Duration,
}

impl FeedCache {
    pub fn new(store: Arc<Store>, client: ScopedClient, ttl: Duration) -> Self {
        Self { store, client, ttl }
    }

    pub(crate) fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn read_feed(&self, key: &str) -> Result<Option<CachedFeed>, CalendarError> {
        let transaction = self.store.read()?;

        Ok(transaction
            .open_if_exists(&FEED_TABLE)?
            .map(|table| table.get(key))
            .transpose()?
            .flatten())
    }

    pub fn write_feed(&self, key: &str, feed: &CachedFeed) -> Result<(), CalendarError> {
        let transaction = self.store.write()?;

        {
            let mut table = transaction.open(&FEED_TABLE)?;

            table.insert(key, feed)?;
        }

        transaction.commit()?;

        Ok(())
    }

    pub(crate) fn read_entries(&self, key: &str) -> Result<CachedWindows, CalendarError> {
        let transaction = self.store.read()?;

        Ok(transaction
            .open_if_exists(&ENTRIES_TABLE)?
            .map(|table| table.get(key))
            .transpose()?
            .flatten()
            .unwrap_or_default())
    }

    pub(crate) fn write_entries(
        &self,
        key: &str,
        entries: CachedEntries,
    ) -> Result<(), CalendarError> {
        let transaction = self.store.write()?;

        {
            let mut table = transaction.open(&ENTRIES_TABLE)?;

            let mut cached = table.get(key)?.unwrap_or_default();
            let start = entries.range.map(|range| range.start);

            cached
                .0
                .retain(|stored| stored.range.map(|range| range.start) != start);
            cached.0.insert(0, entries);
            cached.0.truncate(12);
            table.insert(key, &cached)?;
        }

        transaction.commit()?;

        Ok(())
    }

    pub fn is_fresh(&self, fetched_at: Timestamp, now: Timestamp) -> bool {
        within(self.ttl, fetched_at, now)
    }

    fn rests(&self, failed_at: Timestamp, now: Timestamp) -> bool {
        within(self.ttl.min(RETRY_AFTER), failed_at, now)
    }

    pub(crate) async fn fetch_feed<T: DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<(CachedFeed, bool), CalendarError> {
        self.fetch_reduced(url, |body| {
            serde_json::from_slice::<T>(body)?;
            Ok(body.to_vec())
        })
        .await
    }

    pub(crate) async fn fetch_reduced(
        &self,
        url: &str,
        reduce: impl FnOnce(&[u8]) -> serde_json::Result<Vec<u8>>,
    ) -> Result<(CachedFeed, bool), CalendarError> {
        let key = (Arc::as_ptr(&self.store) as usize, url.to_owned());
        let gate = {
            let mut requests = FEED_REQUESTS.lock();

            requests.retain(|_, gate| gate.strong_count() > 0);

            let slot = requests.entry(key).or_default();

            if let Some(gate) = slot.upgrade() {
                gate
            } else {
                let gate = Arc::new(Semaphore::new(1));

                *slot = Arc::downgrade(&gate);
                gate
            }
        };
        let _permit = gate.acquire().await.map_err(CalendarError::FeedQueue)?;
        let now = Timestamp::now();
        let cached = self.read_feed(url)?;
        let last_failure = self
            .store
            .read()?
            .open_if_exists(&FEED_FAILURES)?
            .map(|table| table.get(url))
            .transpose()?
            .flatten();

        if cached
            .as_ref()
            .is_some_and(|feed| self.is_fresh(feed.fetched_at, now))
            || last_failure.is_some_and(|failure| self.rests(failure.0, now))
        {
            return cached
                .map(|feed| (feed, true))
                .ok_or_else(|| CalendarError::FeedBackoff {
                    url: url.to_owned(),
                });
        }

        match self.refresh_feed(url, now, cached.as_ref(), reduce).await {
            Ok(feed) => Ok((feed, false)),
            Err(error) => {
                let transaction = self.store.write()?;

                transaction
                    .open(&FEED_FAILURES)?
                    .insert(url, &FeedFailure(now))?;
                transaction.commit()?;

                cached.map(|feed| (feed, true)).ok_or(error)
            }
        }
    }

    async fn refresh_feed(
        &self,
        url: &str,
        now: Timestamp,
        cached: Option<&CachedFeed>,
        reduce: impl FnOnce(&[u8]) -> serde_json::Result<Vec<u8>>,
    ) -> Result<CachedFeed, CalendarError> {
        let mut request = FetchRequest::get(url);

        if let Some(existing) = cached {
            if let Some(etag) = &existing.etag {
                request
                    .headers
                    .push(("If-None-Match".to_owned(), etag.clone()));
            }
            if let Some(last_modified) = &existing.last_modified {
                request
                    .headers
                    .push(("If-Modified-Since".to_owned(), last_modified.clone()));
            }
        }

        let response = self.client.fetch(request).await?;
        let etag = response.header("etag").map(str::to_owned);
        let last_modified = response.header("last-modified").map(str::to_owned);

        let feed = if response.status == 304
            && let Some(existing) = cached
        {
            CachedFeed {
                fetched_at: now,
                etag: etag.or_else(|| existing.etag.clone()),
                last_modified: last_modified.or_else(|| existing.last_modified.clone()),
                body: existing.body.clone(),
            }
        } else if response.is_success() {
            let body = reduce(&response.body).map_err(|source| CalendarError::FeedJson {
                url: url.to_owned(),
                source,
            })?;

            CachedFeed {
                fetched_at: now,
                etag,
                last_modified,
                body,
            }
        } else {
            return Err(CalendarError::FeedStatus {
                url: url.to_owned(),
                status: response.status,
            });
        };

        self.write_feed(url, &feed)?;

        Ok(feed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_feed_rests_for_minutes_while_a_good_one_stays_for_hours() {
        let start = Timestamp::from_unix_millis(1_000_000);
        let after = |minutes: i64| Timestamp::from_unix_millis(1_000_000 + minutes * 60_000);

        assert!(within(RETRY_AFTER, start, after(9)));
        assert!(!within(RETRY_AFTER, start, after(10)));

        assert!(within(DEFAULT_FEED_TTL, start, after(179)));
        assert!(!within(DEFAULT_FEED_TTL, start, after(180)));
        assert!(!within(DEFAULT_FEED_TTL, after(1), start));
    }
}
