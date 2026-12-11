use std::{collections::BTreeMap, time::Duration};

use akaru_net::FetchResponse;
use tokio::time::Instant;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;
const RETENTION: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(crate) struct Cache {
    entries: BTreeMap<String, Row>,
    size: usize,
    generation: u64,
}

struct Row {
    response: FetchResponse,
    last_used: Instant,
    stored: Instant,
    size: usize,
}

impl Cache {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn get(&mut self, key: &str, max_age: Duration) -> Option<FetchResponse> {
        let row = self.entries.get_mut(key)?;

        if row.stored.elapsed() > max_age.min(RETENTION) {
            return None;
        }

        row.last_used = Instant::now();

        Some(row.response.clone())
    }

    pub fn insert(&mut self, generation: u64, key: String, response: FetchResponse) {
        let size = response.body.len()
            + key.len()
            + response.url.len()
            + response
                .headers
                .iter()
                .map(|(key, value)| key.len() + value.len())
                .sum::<usize>();

        if generation != self.generation || size > MAX_BYTES {
            return;
        }

        self.remove(&key);

        while self.size + size > MAX_BYTES || self.entries.len() >= MAX_ENTRIES {
            let Some(key) = self
                .entries
                .iter()
                .min_by_key(|(_, row)| row.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };

            self.remove(&key);
        }

        let now = Instant::now();

        self.entries.insert(
            key,
            Row {
                response,
                last_used: now,
                stored: now,
                size,
            },
        );
        self.size += size;
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(row) = self.entries.remove(key) {
            self.size -= row.size;
        }
    }

    pub fn invalidate(&mut self) {
        self.entries.clear();
        self.size = 0;
        self.generation = self.generation.wrapping_add(1);
    }
}
