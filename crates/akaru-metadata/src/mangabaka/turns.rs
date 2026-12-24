use std::time::Duration;

use parking_lot::Mutex;
use tokio::time::{Instant, sleep_until};

const BURST: u32 = 5;
const KEPT_FOR_THE_READER: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Urgency {
    Reader,
    Background,
}

impl Urgency {
    fn burst(self) -> u32 {
        match self {
            Self::Reader => BURST,
            Self::Background => BURST - KEPT_FOR_THE_READER,
        }
    }
}

pub(super) struct Turns {
    spacing: Duration,
    booked_until: Mutex<Option<Instant>>,
}

impl Turns {
    pub(super) const fn every(spacing: Duration) -> Self {
        Self {
            spacing,
            booked_until: Mutex::new(None),
        }
    }

    pub(super) async fn take(&self, urgency: Urgency) {
        while let Some(at) = self.book(Instant::now(), urgency) {
            sleep_until(at).await;
        }
    }

    pub(super) fn pause(&self, delay: Duration) {
        let resumed = Instant::now() + delay + self.spacing * (BURST - 1);
        let mut booked = self.booked_until.lock();

        *booked = (*booked).max(Some(resumed));
    }

    fn book(&self, now: Instant, urgency: Urgency) -> Option<Instant> {
        let mut booked = self.booked_until.lock();

        let next = booked.map_or(now, |at| at.max(now));
        let ahead = self.spacing * (urgency.burst() - 1);

        if next > now + ahead {
            return Some(next - ahead);
        }

        *booked = Some(next + self.spacing);
        None
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;

    use super::{BURST, Turns, Urgency};

    const SPACING: Duration = Duration::from_secs(2);

    #[test]
    fn a_burst_is_followed_by_evenly_spaced_turns() {
        let turns = Turns::every(SPACING);
        let start = Instant::now();

        for _ in 0..BURST {
            assert_eq!(turns.book(start, Urgency::Reader), None);
        }

        assert_eq!(turns.book(start, Urgency::Reader), Some(start + SPACING));
        assert_eq!(turns.book(start + SPACING, Urgency::Reader), None);
        assert_eq!(
            turns.book(start + SPACING, Urgency::Reader),
            Some(start + 2 * SPACING)
        );
    }

    #[test]
    fn a_refresh_leaves_turns_for_the_reader() {
        let turns = Turns::every(SPACING);
        let start = Instant::now();

        assert_eq!(turns.book(start, Urgency::Background), None);
        assert_eq!(turns.book(start, Urgency::Background), None);
        assert_eq!(
            turns.book(start, Urgency::Background),
            Some(start + SPACING)
        );

        for _ in 0..3 {
            assert_eq!(turns.book(start, Urgency::Reader), None);
        }

        assert_eq!(turns.book(start, Urgency::Reader), Some(start + SPACING));
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_asks_during_a_pause() {
        let turns = Turns::every(SPACING);
        let pause = Duration::from_secs(10);
        let start = Instant::now();

        turns.pause(pause);
        turns.take(Urgency::Reader).await;

        assert_eq!(start.elapsed(), pause);

        turns.take(Urgency::Reader).await;

        assert_eq!(start.elapsed(), pause + SPACING);
    }
}
