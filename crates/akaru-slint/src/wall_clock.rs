use std::time::Duration;

use jiff::ZonedDateTime;
use slint::ComponentHandle;

use crate::{AppWindow, WallClock};

const MINUTE: i64 = 60_000;
const PAST_THE_MINUTE: u64 = 5;

pub fn connect(ui: &AppWindow) {
    let weak = ui.as_weak();

    ui.global::<WallClock>().on_read(move || {
        if let Some(ui) = weak.upgrade() {
            show(&ui, &ZonedDateTime::now());
        }
    });
}

fn show(ui: &AppWindow, now: &ZonedDateTime) {
    let clock = ui.global::<WallClock>();
    let (date, time) = words(now);
    let wait = until_next_minute(now).as_millis();

    clock.set_date(date.into());
    clock.set_time(time.into());
    clock.set_wait(i64::try_from(wait).unwrap_or(MINUTE));
}

fn words(now: &ZonedDateTime) -> (String, String) {
    (
        now.strftime("%a %-d %B").to_string(),
        now.strftime("%H:%M").to_string(),
    )
}

pub fn until_next_minute(now: &ZonedDateTime) -> Duration {
    let passed = now.timestamp().as_millisecond().rem_euclid(MINUTE);

    Duration::from_millis((MINUTE - passed) as u64 + PAST_THE_MINUTE)
}

#[cfg(test)]
mod tests {
    use jiff::{ToSpan, civil::date, tz::TimeZone};

    use super::*;

    fn at(hour: i8, minute: i8) -> ZonedDateTime {
        TimeZone::UTC
            .to_zoned_datetime(date(2026, 12, 23).at(hour, minute, 0, 0))
            .unwrap()
    }

    #[test]
    fn the_clock_reads_like_a_wall_clock() {
        assert_eq!(
            words(&at(9, 5)),
            ("Wed 23 December".to_owned(), "09:05".to_owned())
        );
    }

    #[test]
    fn the_clock_waits_for_the_next_whole_minute() {
        let now = at(10, 0).checked_add(12.seconds()).unwrap();

        assert_eq!(until_next_minute(&now), Duration::from_millis(48_005));
        assert_eq!(until_next_minute(&at(10, 0)), Duration::from_millis(60_005));
    }
}
