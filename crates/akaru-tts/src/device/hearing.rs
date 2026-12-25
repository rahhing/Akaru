use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use super::{DeviceError, DeviceMark, DeviceSpeech};

const PATIENCE: Duration = Duration::from_secs(12);
const PATIENCE_AT_FIRST: Duration = Duration::from_secs(25);
const GLANCE: Duration = Duration::from_millis(100);
const QUIET: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Heard {
    speech: DeviceSpeech,
    news: u64,
    ends_when_quiet: bool,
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

    pub fn end_when_quiet(&self) {
        self.tell(|heard| heard.ends_when_quiet = true);
    }

    pub fn has_sound(&self) -> bool {
        !self.heard.lock().speech.samples.is_empty()
    }

    pub fn wait(&self, cancelled: &AtomicBool) -> Result<DeviceSpeech, DeviceError> {
        self.wait_for(cancelled, PATIENCE)
    }

    pub fn wait_for_the_first_line(
        &self,
        cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        self.wait_for(cancelled, PATIENCE_AT_FIRST)
    }

    pub(super) fn wait_for(
        &self,
        cancelled: &AtomicBool,
        patience: Duration,
    ) -> Result<DeviceSpeech, DeviceError> {
        let mut heard = self.heard.lock();

        let mut news = heard.news;
        let mut told_at = Instant::now();

        loop {
            if let Some(ended) = heard.ended {
                return ended.map(|()| std::mem::take(&mut heard.speech));
            }
            if cancelled.load(Ordering::Relaxed) {
                return Ok(DeviceSpeech::default());
            }
            if heard.news != news {
                news = heard.news;
                told_at = Instant::now();
            }

            let silence = told_at.elapsed();
            let is_over = heard.ends_when_quiet && silence >= QUIET;
            let gave_up = silence >= patience;

            if is_over || gave_up && !heard.speech.samples.is_empty() {
                return Ok(std::mem::take(&mut heard.speech));
            }
            if gave_up {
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
