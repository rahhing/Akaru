use std::collections::BTreeMap;

use akaru_app::{DownloadEvent, DownloadJob, DownloadState};

use super::goes_on;

#[derive(Debug, Default)]
pub struct Batch {
    shares: BTreeMap<String, f32>,
}

impl Batch {
    pub fn look_at(&mut self, jobs: &[DownloadJob]) {
        self.shares
            .retain(|key, _| jobs.iter().any(|job| job.global_key == *key));

        for job in jobs {
            self.follow(job);
        }
    }

    pub fn hear(&mut self, event: &DownloadEvent) {
        match event {
            DownloadEvent::Updated(job) => self.follow(job),
            DownloadEvent::Removed { global_key } => {
                self.shares.remove(global_key);
            }
            _ => {}
        }
    }

    pub fn progress(&self) -> f32 {
        if self.shares.is_empty() {
            return 0.0;
        }

        self.shares.values().sum::<f32>() / self.shares.len() as f32
    }

    fn follow(&mut self, job: &DownloadJob) {
        if goes_on(&job.state) {
            self.shares
                .insert(job.global_key.clone(), job.progress.fraction());
        } else if job.state != DownloadState::Completed {
            self.shares.remove(&job.global_key);
        } else if let Some(share) = self.shares.get_mut(&job.global_key) {
            *share = 1.0;
        }
    }
}
