use std::time::{Duration, Instant};

pub(super) const REST_AFTER: Duration = Duration::from_millis(1500);

#[derive(Debug, Default)]
pub(super) struct Rest {
    still_since: Option<Instant>,
    pointer_was_on_controls: bool,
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
        self.enabled && self.paused && self.plain_video && !self.covered
    }
}

impl Rest {
    pub(super) fn disturb(&mut self) {
        self.still_since = None;
    }

    pub(super) fn observe(&mut self, now: Instant, stillness: Stillness) -> bool {
        let pointer_was_there = std::mem::replace(
            &mut self.pointer_was_on_controls,
            stillness.pointer_on_controls,
        );
        let pointer_arrives = stillness.pointer_on_controls && !pointer_was_there;

        if pointer_arrives || !stillness.holds() {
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
    fn a_pointer_that_arrives_on_a_control_ends_it_but_one_that_lies_there_does_not() {
        let (mut rest, ready) = rested();
        let on_controls = Stillness {
            pointer_on_controls: true,
            ..PAUSED
        };

        assert!(rest.observe(ready, PAUSED));
        assert!(!rest.observe(ready, on_controls));
        assert!(!rest.observe(ready, on_controls));
        assert!(rest.observe(ready + REST_AFTER, on_controls));
        assert!(rest.observe(ready + REST_AFTER, PAUSED));
    }

    #[test]
    fn a_key_press_starts_the_wait_again() {
        let (mut rest, ready) = rested();

        assert!(rest.observe(ready, PAUSED));

        rest.disturb();

        assert!(!rest.observe(ready, PAUSED));
    }
}
