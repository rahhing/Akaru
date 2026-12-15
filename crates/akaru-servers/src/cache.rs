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

        if generation != self.generation {
            return;
        }

        self.remove(&key);
        if size > MAX_BYTES {
            return;
        }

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_refresh_forgets_only_its_own_current_generation() {
        let response = |size| FetchResponse {
            status: 200,
            status_text: String::new(),
            url: String::new(),
            redirected: false,
            headers: Vec::new(),
            body: vec![1; size].into(),
        };
        let mut cache = Cache::default();
        cache.invalidate();
        cache.insert(1, "list".into(), response(1));
        cache.insert(1, "other".into(), response(1));
        let big = response(MAX_BYTES);
        cache.insert(0, "list".into(), big.clone());
        assert!(cache.get("list", RETENTION).is_some());
        cache.insert(1, "list".into(), big);
        assert!(cache.get("list", RETENTION).is_none());
        assert!(cache.get("other", RETENTION).is_some());
        assert_eq!(cache.size, 6);
    }
}
