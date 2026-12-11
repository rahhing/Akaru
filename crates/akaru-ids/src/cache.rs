use std::time::{Duration, Instant};

use minisign::PublicKey;

use crate::{DatasetError, Index, open_signed};

pub const REFRESH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

pub struct DatasetCache {
    key: PublicKey,
    current: Index,
    etag: Option<String>,
    last_attempt: Option<Instant>,
}

impl DatasetCache {
    pub fn from_snapshot(
        payload: &[u8],
        signature: &str,
        key: PublicKey,
    ) -> Result<Self, DatasetError> {
        let current = open_signed(payload, signature, &key)?.index();

        Ok(Self {
            key,
            current,
            etag: None,
            last_attempt: None,
        })
    }

    pub fn index(&self) -> &Index {
        &self.current
    }

    pub fn begin_refresh(&mut self, now: Instant) -> Option<Refresh<'_>> {
        if self
            .last_attempt
            .is_some_and(|last| now.saturating_duration_since(last) < REFRESH_INTERVAL)
        {
            return None;
        }

        self.last_attempt = Some(now);

        Some(Refresh(self))
    }
}

pub struct Refresh<'a>(&'a mut DatasetCache);

impl Refresh<'_> {
    pub fn if_none_match(&self) -> Option<&str> {
        self.0.etag.as_deref()
    }

    pub fn install(
        self,
        payload: &[u8],
        signature: &str,
        etag: Option<String>,
    ) -> Result<(), DatasetError> {
        let current = open_signed(payload, signature, &self.0.key)?.index();

        self.0.current = current;
        self.0.etag = etag;

        Ok(())
    }
}
