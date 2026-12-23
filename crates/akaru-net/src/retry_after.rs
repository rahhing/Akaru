use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryAfter {
    Delay(Duration),
    At(SystemTime),
}

impl RetryAfter {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();

        value
            .parse()
            .map(|seconds| Self::Delay(Duration::from_secs(seconds)))
            .ok()
            .or_else(|| httpdate::parse_http_date(value).ok().map(Self::At))
    }

    pub fn delay_from(self, now: SystemTime) -> Duration {
        match self {
            Self::Delay(delay) => delay,
            Self::At(date) => date.duration_since(now).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::RetryAfter;

    const DATE: Duration = Duration::from_secs(1_700_000_007);

    #[test]
    fn header_values_parse_as_seconds_or_a_date() {
        let delay = |seconds| Some(RetryAfter::Delay(Duration::from_secs(seconds)));
        let date = Some(RetryAfter::At(UNIX_EPOCH + DATE));

        let cases = [
            ("0", delay(0)),
            ("17", delay(17)),
            (" 17\t", delay(17)),
            ("18446744073709551615", delay(u64::MAX)),
            ("Tue, 14 Nov 2023 22:13:27 GMT", date),
            (" Tue, 14 Nov 2023 22:13:27 GMT ", date),
            ("Tuesday, 14-Nov-23 22:13:27 GMT", date),
            ("Tue Nov 14 22:13:27 2023", date),
            ("", None),
            ("-1", None),
            ("1.5", None),
            ("18446744073709551616", None),
            ("17 seconds", None),
            ("2023-11-14T22:13:27Z", None),
        ];

        for (value, expected) in cases {
            assert_eq!(RetryAfter::parse(value), expected, "{value:?}");
        }
    }

    #[test]
    fn a_date_counts_from_the_given_clock_and_never_goes_below_zero() {
        let at = RetryAfter::At(UNIX_EPOCH + DATE);
        let second = Duration::from_secs(1);
        let from = |now: SystemTime| at.delay_from(now);

        assert_eq!(from(UNIX_EPOCH + DATE - 7 * second), 7 * second);
        assert_eq!(from(UNIX_EPOCH + DATE), Duration::ZERO);
        assert_eq!(from(UNIX_EPOCH + DATE + second), Duration::ZERO);
        assert_eq!(
            RetryAfter::Delay(3 * second).delay_from(UNIX_EPOCH),
            3 * second
        );
    }
}
