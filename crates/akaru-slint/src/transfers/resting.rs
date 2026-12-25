use std::collections::BTreeMap;

use akaru_app::{DownloadJob, DownloadState, MobileData, Timestamp, WaitReason};

use crate::pages::downloads;

const SOON: i64 = 60 * 1000;
const AN_HOUR: i64 = 60 * SOON;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    UntilOnline,
    UntilWifi,
    Until(Timestamp),
}

impl Rest {
    fn of(state: &DownloadState, now: Timestamp) -> Option<Self> {
        match state {
            DownloadState::Waiting {
                reason: WaitReason::Offline,
            } => Some(Self::UntilOnline),
            DownloadState::Waiting {
                reason: WaitReason::NoWifi,
            } => Some(Self::UntilWifi),
            DownloadState::Failed {
                next_retry_at: Some(at),
                ..
            } if at.unix_millis().saturating_sub(now.unix_millis()) > SOON => {
                Some(Self::Until(*at))
            }
            _ => None,
        }
    }

    pub fn is_over(self, now: Timestamp) -> bool {
        match self {
            Self::UntilOnline | Self::UntilWifi => false,
            Self::Until(at) => at.unix_millis() <= now.unix_millis(),
        }
    }

    fn order(self, mobile_data: MobileData, now: Timestamp) -> i64 {
        match self {
            Self::UntilOnline => i64::MIN,
            Self::UntilWifi if mobile_data == MobileData::Allowed => {
                now.unix_millis().saturating_add(AN_HOUR)
            }
            Self::UntilWifi => 0,
            Self::Until(at) => at.unix_millis(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Resting(BTreeMap<String, (String, Rest)>);

impl Resting {
    pub fn follow(&mut self, job: &DownloadJob) -> bool {
        let Some(rest) = Rest::of(&job.state, Timestamp::now()) else {
            self.remove(&job.global_key);
            return false;
        };

        self.0
            .insert(job.global_key.clone(), (downloads::title(job), rest));
        true
    }

    pub fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    pub fn next(&self, mobile_data: MobileData) -> Option<(&str, Rest)> {
        let now = Timestamp::now();

        self.0
            .values()
            .min_by_key(|(_, rest)| rest.order(mobile_data, now))
            .map(|(title, rest)| (title.as_str(), *rest))
    }
}
