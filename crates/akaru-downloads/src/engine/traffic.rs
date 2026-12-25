use std::{collections::HashSet, sync::Arc};

use akaru_store::{Store, TableSpec};

use super::{ActiveWorker, DownloadEngine, EngineInner, JOBS, now_timestamp, update_job};
use crate::{
    error::DownloadEngineError,
    model::{
        AutomaticDownload, DownloadEvent, DownloadState, EnqueueOutcome, MobileData, Traffic,
        WaitReason,
    },
};

const MOBILE_DATA: TableSpec<&str, MobileData> = TableSpec::new("download_mobile_data_v1");
const MOBILE_DATA_KEY: &str = "engine";
pub(super) const AUTOMATIC: TableSpec<&str, AutomaticDownload> =
    TableSpec::new("download_automatic_v1");

#[derive(Debug, Default)]
pub(super) struct TrafficRules {
    traffic: Option<Traffic>,
    mobile_data: MobileData,
    automatic: HashSet<String>,
}

impl TrafficRules {
    pub(super) fn load(
        store: &Store,
        traffic: Option<Traffic>,
    ) -> Result<Self, DownloadEngineError> {
        let write = store.write()?;
        let jobs = write.open(&JOBS)?;
        let mobile_data = write.open(&MOBILE_DATA)?.get(MOBILE_DATA_KEY)?;
        let mut marks = write.open(&AUTOMATIC)?;
        let mut automatic = HashSet::new();
        let mut gone = Vec::new();

        for row in marks.range(..)? {
            let key = row?.0.value().to_owned();

            if jobs.get(key.as_str())?.is_some() {
                automatic.insert(key);
            } else {
                gone.push(key);
            }
        }

        for key in gone {
            marks.remove(key.as_str())?;
        }

        drop(marks);
        drop(jobs);
        write.commit()?;

        Ok(Self {
            traffic,
            mobile_data: mobile_data.unwrap_or_default(),
            automatic,
        })
    }

    pub(super) fn are_known(&self) -> bool {
        self.traffic.is_some()
    }

    pub(super) fn forget_automatic(&mut self, global_key: &str) {
        self.automatic.remove(global_key);
    }

    pub(super) fn held_back(&self, global_key: &str) -> Option<WaitReason> {
        let automatic = self.automatic.contains(global_key);

        match self.traffic? {
            Traffic::Free => None,
            Traffic::LowData => automatic.then_some(WaitReason::LowData),
            Traffic::Metered if automatic => Some(WaitReason::NoWifi),
            Traffic::Metered => {
                (self.mobile_data != MobileData::Allowed).then_some(WaitReason::NoWifi)
            }
            Traffic::CutOff => Some(WaitReason::Offline),
        }
    }
}

impl DownloadEngine {
    pub fn traffic(&self) -> Traffic {
        self.inner.rules.read().traffic.unwrap_or_default()
    }

    pub fn set_traffic(&self, traffic: Traffic) {
        let before = self.inner.rules.write().traffic.replace(traffic);

        if before != Some(traffic) {
            self.follow_rules();
        }
    }

    pub fn mobile_data(&self) -> MobileData {
        self.inner.rules.read().mobile_data
    }

    pub fn set_mobile_data(&self, mobile_data: MobileData) -> Result<(), DownloadEngineError> {
        self.inner
            .store
            .save(&MOBILE_DATA, MOBILE_DATA_KEY, &mobile_data)?;
        self.inner.rules.write().mobile_data = mobile_data;
        self.follow_rules();

        Ok(())
    }

    pub fn is_automatic(&self, global_key: &str) -> bool {
        self.inner.rules.read().automatic.contains(global_key)
    }

    pub fn mark_new_as_automatic(
        &self,
        outcome: &EnqueueOutcome,
    ) -> Result<(), DownloadEngineError> {
        let EnqueueOutcome::Enqueued(job) = outcome else {
            return Ok(());
        };
        let global_key = job.global_key.as_str();

        self.inner
            .rules
            .write()
            .automatic
            .insert(global_key.to_owned());
        self.follow_rules();
        self.inner
            .store
            .save(&AUTOMATIC, global_key, &AutomaticDownload)?;

        Ok(())
    }

    fn follow_rules(&self) {
        hold_running(&self.inner);
        self.inner.notify.notify_one();
    }
}

fn hold_running(inner: &EngineInner) {
    let held: Vec<(String, Arc<ActiveWorker>, WaitReason)> = {
        let rules = inner.rules.read();

        inner
            .active
            .lock()
            .iter()
            .filter_map(|(key, worker)| {
                rules
                    .held_back(key)
                    .map(|reason| (key.clone(), Arc::clone(worker), reason))
            })
            .collect()
    };

    for (key, worker, reason) in held {
        worker.token.cancel();

        let waiting = update_job(&inner.store, &key, |job| {
            if job.state == DownloadState::Running {
                job.state = DownloadState::Waiting { reason };
                job.progress.speed_bytes_per_sec = 0;
                job.updated_at = now_timestamp();
            }
        });

        if let Ok(job) = waiting {
            let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
        }
    }
}
