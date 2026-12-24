use std::time::{Duration, Instant};

const REST_BETWEEN_BURSTS: Duration = Duration::from_secs(10);
const STILL_LOADING: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct StreamLoading {
    buffered_until: Option<Duration>,
    grew: Option<Instant>,
}

impl StreamLoading {
    pub fn begins_again(&mut self, now: Instant, buffered_until: Option<Duration>) -> bool {
        let grows = buffered_until > self.buffered_until;

        self.buffered_until = buffered_until;
        if !grows {
            return false;
        }

        self.grew
            .replace(now)
            .is_some_and(|before| now.saturating_duration_since(before) >= REST_BETWEEN_BURSTS)
    }

    pub fn goes_on(&self, now: Instant) -> bool {
        self.grew
            .is_some_and(|grew| now.saturating_duration_since(grew) < STILL_LOADING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stream {
        begun: Instant,
        loading: StreamLoading,
    }

    impl Stream {
        fn new() -> Self {
            Self {
                begun: Instant::now(),
                loading: StreamLoading::default(),
            }
        }

        fn begins_again(&mut self, second: u64, buffered_until: u64) -> bool {
            self.loading.begins_again(
                self.begun + Duration::from_secs(second),
                Some(Duration::from_secs(buffered_until)),
            )
        }

        fn goes_on(&self, second: u64) -> bool {
            self.loading
                .goes_on(self.begun + Duration::from_secs(second))
        }
    }

    #[test]
    fn a_burst_begins_when_the_buffer_grows_after_a_rest() {
        let mut stream = Stream::new();

        assert!(!stream.begins_again(0, 40));
        assert!(!stream.begins_again(3, 120));
        assert!(!stream.begins_again(50, 120));
        assert!(stream.begins_again(54, 121));
        assert!(!stream.begins_again(55, 150));
    }

    #[test]
    fn a_buffer_that_is_topped_up_all_the_time_never_begins_again() {
        let mut stream = Stream::new();

        assert!(!(0..300).any(|second| stream.begins_again(second, 60 + second)));
    }

    #[test]
    fn a_jump_back_is_not_a_burst_but_what_is_loaded_after_it_is() {
        let mut stream = Stream::new();

        assert!(!stream.begins_again(0, 120));
        assert!(!stream.begins_again(30, 10));
        assert!(stream.begins_again(31, 20));
    }

    #[test]
    fn loading_goes_on_for_a_moment_after_the_last_growth() {
        let mut stream = Stream::new();

        assert!(!stream.goes_on(0));

        stream.begins_again(0, 120);

        assert!(stream.goes_on(4));
        assert!(!stream.goes_on(5));
    }
}
