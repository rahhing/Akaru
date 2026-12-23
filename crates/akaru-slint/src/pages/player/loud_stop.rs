use std::time::{Duration, Instant};

use akaru_player::loudness::FULL_VOLUME;

pub(super) const PAUSE_AT_FULL: Duration = Duration::from_millis(400);

#[derive(Debug, Default)]
pub(super) struct LoudStop {
    held_since: Option<Instant>,
}

impl LoudStop {
    pub(super) fn raise(
        &mut self,
        now: Instant,
        volume: f64,
        step: f64,
        repeated: bool,
    ) -> Option<f64> {
        let target = volume + step;

        if volume > FULL_VOLUME {
            return Some(target);
        }

        if volume < FULL_VOLUME {
            if target < FULL_VOLUME {
                self.held_since = None;
                return Some(target);
            }

            self.held_since = Some(now);
            return Some(FULL_VOLUME);
        }

        let paused = self
            .held_since
            .is_none_or(|held| now.saturating_duration_since(held) >= PAUSE_AT_FULL);

        if repeated || !paused {
            self.held_since = Some(now);
            return None;
        }

        self.held_since = None;
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_a_key_stops_at_full_volume_until_it_is_pressed_again() {
        let start = Instant::now();
        let mut stop = LoudStop::default();

        assert_eq!(stop.raise(start, 90.0, 5.0, false), Some(95.0));
        assert_eq!(stop.raise(start, 98.0, 5.0, true), Some(100.0));

        for beat in 1..40 {
            let now = start + Duration::from_millis(30 * beat);

            assert_eq!(stop.raise(now, 100.0, 5.0, true), None);
        }

        let released = start + Duration::from_millis(30 * 39) + PAUSE_AT_FULL;

        assert_eq!(stop.raise(released, 100.0, 5.0, false), Some(105.0));
        assert_eq!(stop.raise(released, 105.0, 5.0, true), Some(110.0));
    }

    #[test]
    fn a_turning_wheel_needs_a_short_rest_at_full_volume() {
        let start = Instant::now();
        let mut stop = LoudStop::default();

        assert_eq!(stop.raise(start, 97.0, 5.0, false), Some(100.0));
        assert_eq!(
            stop.raise(start + Duration::from_millis(80), 100.0, 5.0, false),
            None
        );
        assert_eq!(
            stop.raise(start + Duration::from_millis(500), 100.0, 5.0, false),
            Some(105.0)
        );
    }

    #[test]
    fn a_press_at_full_volume_that_did_not_just_arrive_there_goes_on() {
        let mut stop = LoudStop::default();

        assert_eq!(stop.raise(Instant::now(), 100.0, 5.0, false), Some(105.0));
    }
}
