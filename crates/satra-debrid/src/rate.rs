use std::{collections::VecDeque, time::Duration};

use parking_lot::Mutex;
use tokio::time::{Instant, sleep_until};

use crate::ProviderKind;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Schedule {
    requests: VecDeque<Instant>,
    resume: Option<Instant>,
    resume_creating: Option<Instant>,
}

pub(crate) struct RateLimit {
    windows: &'static [(usize, Duration)],
    schedule: Mutex<Schedule>,
}

impl RateLimit {
    pub(crate) fn new(provider: ProviderKind) -> Self {
        let windows: &[_] = match provider {
            ProviderKind::TorBox => &[(300, MINUTE)],
            ProviderKind::RealDebrid => &[(250, MINUTE)],
            ProviderKind::AllDebrid => &[(12, SECOND), (600, MINUTE)],
            ProviderKind::Premiumize => &[],
        };

        Self {
            windows,
            schedule: Mutex::default(),
        }
    }

    pub(crate) async fn acquire(&self, creating: bool) {
        while let Some(until) = self.try_acquire(Instant::now(), creating) {
            sleep_until(until).await;
        }
    }

    fn try_acquire(&self, now: Instant, creating: bool) -> Option<Instant> {
        let mut schedule = self.schedule.lock();

        let mut resume = schedule.resume;

        if creating {
            resume = resume.max(schedule.resume_creating);
        }

        for &(count, period) in self.windows {
            if let Some(index) = schedule.requests.len().checked_sub(count) {
                resume = resume.max(Some(schedule.requests[index] + period));
            }
        }

        if resume.is_some_and(|until| until > now) {
            return resume;
        }

        if let Some((_, longest)) = self.windows.last() {
            while schedule
                .requests
                .front()
                .is_some_and(|time| now.duration_since(*time) >= *longest)
            {
                schedule.requests.pop_front();
            }

            schedule.requests.push_back(now);
        }

        None
    }

    pub(crate) fn defer(&self, duration: Duration, creating: bool) {
        let mut schedule = self.schedule.lock();

        let resume = if creating {
            &mut schedule.resume_creating
        } else {
            &mut schedule.resume
        };

        *resume = (*resume).max(Instant::now().checked_add(duration));
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::{MINUTE, RateLimit, SECOND};
    use crate::ProviderKind;

    #[test]
    fn published_windows_bound_bursts_and_sustained_requests() {
        let start = Instant::now();

        for (provider, count) in [(ProviderKind::TorBox, 300), (ProviderKind::RealDebrid, 250)] {
            let limit = RateLimit::new(provider);

            for _ in 0..count {
                assert_eq!(limit.try_acquire(start, false), None);
            }

            assert_eq!(limit.try_acquire(start, false), Some(start + MINUTE));
            assert_eq!(limit.try_acquire(start + MINUTE, false), None);
        }

        let limit = RateLimit::new(ProviderKind::AllDebrid);

        for second in 0..50 {
            let now = start + second * SECOND;

            for _ in 0..12 {
                assert_eq!(limit.try_acquire(now, false), None);
            }

            let next = if second == 49 {
                start + MINUTE
            } else {
                now + SECOND
            };

            assert_eq!(limit.try_acquire(now, false), Some(next));
        }

        assert_eq!(limit.try_acquire(start + MINUTE, false), None);
    }
}
