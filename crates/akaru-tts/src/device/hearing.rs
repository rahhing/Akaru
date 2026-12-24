use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use super::{DeviceError, DeviceMark, DeviceSpeech};

const PATIENCE: Duration = Duration::from_secs(12);
const GLANCE: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Heard {
    speech: DeviceSpeech,
    news: u64,
    ended: Option<Result<(), DeviceError>>,
}

#[derive(Default)]
pub struct Hearing {
    heard: Mutex<Heard>,
    told: Condvar,
}

impl Hearing {
    pub fn sound(&self, rate: u32, samples: impl IntoIterator<Item = f32>) {
        self.tell(|heard| {
            heard.speech.sample_rate = rate;
            heard.speech.samples.extend(samples);
        });
    }

    pub fn marks(&self, marks: impl IntoIterator<Item = DeviceMark>) {
        self.tell(|heard| heard.speech.marks.extend(marks));
    }

    pub fn end(&self, how: Result<(), DeviceError>) {
        self.tell(|heard| {
            heard.ended.get_or_insert(how);
        });
    }

    pub fn has_sound(&self) -> bool {
        !self.heard.lock().speech.samples.is_empty()
    }

    pub fn wait(&self, cancelled: &AtomicBool) -> Result<DeviceSpeech, DeviceError> {
        self.wait_for(cancelled, PATIENCE)
    }

    pub(super) fn wait_for(
        &self,
        cancelled: &AtomicBool,
        patience: Duration,
    ) -> Result<DeviceSpeech, DeviceError> {
        let mut heard = self.heard.lock();

        let mut news = heard.news;
        let mut limit = Instant::now() + patience;

        loop {
            if let Some(ended) = heard.ended {
                return ended.map(|()| std::mem::take(&mut heard.speech));
            }
            if cancelled.load(Ordering::Relaxed) {
                return Ok(DeviceSpeech::default());
            }
            if heard.news != news {
                news = heard.news;
                limit = Instant::now() + patience;
            }
            if Instant::now() >= limit {
                return Err(DeviceError::NoAnswer);
            }
            self.told.wait_for(&mut heard, GLANCE.min(patience));
        }
    }

    fn tell(&self, change: impl FnOnce(&mut Heard)) {
        let mut heard = self.heard.lock();

        change(&mut heard);
        heard.news += 1;
        if heard.ended.is_some() {
            self.told.notify_all();
        }
    }
}
