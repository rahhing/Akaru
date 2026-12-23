use std::time::{Duration, Instant};

pub(super) const REST_AFTER: Duration = Duration::from_millis(1500);

#[derive(Debug, Default)]
pub(super) struct Rest {
    still_since: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Stillness {
    pub enabled: bool,
    pub paused: bool,
    pub plain_video: bool,
    pub covered: bool,
    pub pointer_on_controls: bool,
}

impl Stillness {
    fn holds(self) -> bool {
        self.enabled
            && self.paused
            && self.plain_video
            && !self.covered
            && !self.pointer_on_controls
    }
}

impl Rest {
    pub(super) fn disturb(&mut self) {
        self.still_since = None;
    }

    pub(super) fn observe(&mut self, now: Instant, stillness: Stillness) -> bool {
        if !stillness.holds() {
            self.disturb();
            return false;
        }

        let since = *self.still_since.get_or_insert(now);

        now.saturating_duration_since(since) >= REST_AFTER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSED: Stillness = Stillness {
        enabled: true,
        paused: true,
        plain_video: true,
        covered: false,
        pointer_on_controls: false,
    };

    fn rested() -> (Rest, Instant) {
        let start = Instant::now();
        let mut rest = Rest::default();

        rest.observe(start, PAUSED);
        (rest, start + REST_AFTER)
    }

    #[test]
    fn the_pause_screen_waits_for_a_second_and_a_half_of_stillness() {
        let (mut rest, ready) = rested();

        assert!(!rest.observe(ready - Duration::from_millis(1), PAUSED));
        assert!(rest.observe(ready, PAUSED));
        assert!(rest.observe(ready + Duration::from_secs(60), PAUSED));
    }

    #[test]
    fn anything_that_needs_the_controls_ends_it_and_starts_the_wait_again() {
        for busy in [
            Stillness {
                paused: false,
                ..PAUSED
            },
            Stillness {
                covered: true,
                ..PAUSED
            },
            Stillness {
                pointer_on_controls: true,
                ..PAUSED
            },
            Stillness {
                enabled: false,
                ..PAUSED
            },
            Stillness {
                plain_video: false,
                ..PAUSED
            },
        ] {
            let (mut rest, ready) = rested();

            assert!(rest.observe(ready, PAUSED));
            assert!(!rest.observe(ready, busy));
            assert!(!rest.observe(ready, PAUSED));
            assert!(rest.observe(ready + REST_AFTER, PAUSED));
        }
    }

    #[test]
    fn a_key_press_starts_the_wait_again() {
        let (mut rest, ready) = rested();

        assert!(rest.observe(ready, PAUSED));

        rest.disturb();

        assert!(!rest.observe(ready, PAUSED));
    }
}
