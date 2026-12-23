use std::time::Duration;

use akaru_player::PlayerSnapshot;
use jiff::ZonedDateTime;
use slint::SharedString;

use crate::VideoData;

const STEADY: Duration = Duration::from_secs(2);
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

#[derive(Debug, Default, PartialEq, Eq)]
struct Times {
    elapsed: String,
    total: String,
    left: String,
    remaining: String,
}

pub(super) fn short_time(time: Duration) -> String {
    let total = time.as_secs();
    let (hours, minutes, seconds) = (total / HOUR, total / MINUTE % 60, total % MINUTE);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn spoken(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(MINUTE);
    let (hours, rest) = (minutes / 60, minutes % 60);

    match (hours, rest) {
        (0, minutes) => format!("{minutes} min left"),
        (hours, 0) => format!("{hours} h left"),
        (hours, minutes) => format!("{hours} h {minutes} min left"),
    }
}

fn times(position: Duration, duration: Option<Duration>) -> Times {
    let Some(duration) = duration.filter(|duration| !duration.is_zero()) else {
        return Times::default();
    };
    let position = position.min(duration);

    let left = Duration::from_secs(duration.as_secs().saturating_sub(position.as_secs()));

    Times {
        elapsed: short_time(position),
        total: short_time(duration),
        left: format!("−{}", short_time(left)),
        remaining: spoken(left),
    }
}

fn wall_time(now: &ZonedDateTime, left: Duration, speed: f64, shown: &str) -> Option<String> {
    let real = Duration::try_from_secs_f64(left.as_secs_f64() / speed).ok()?;
    let end = now.checked_add(real).ok()?;
    let near = [end.checked_sub(STEADY), end.checked_add(STEADY)];
    let label = |time: &ZonedDateTime| format!("{:02}:{:02}", time.hour(), time.minute());

    near.iter()
        .flatten()
        .map(label)
        .find(|near| near == shown)
        .or_else(|| Some(label(&end)))
}

fn put(current: SharedString, next: &str, set: impl FnOnce(SharedString)) {
    if current != next {
        set(next.into());
    }
}

pub(super) fn publish(data: &VideoData<'_>, snapshot: &PlayerSnapshot, live: bool) {
    let duration = snapshot.duration.filter(|_| !live);
    let times = times(snapshot.position, duration);
    let ends = duration
        .filter(|duration| !duration.is_zero())
        .and_then(|duration| {
            wall_time(
                &ZonedDateTime::now(),
                duration.saturating_sub(snapshot.position),
                snapshot.speed,
                &data.get_ends_at(),
            )
        })
        .unwrap_or_default();

    put(data.get_time_elapsed(), &times.elapsed, |text| {
        data.set_time_elapsed(text);
    });
    put(data.get_time_total(), &times.total, |text| {
        data.set_time_total(text);
    });
    put(data.get_time_left(), &times.left, |text| {
        data.set_time_left(text);
    });
    put(data.get_remaining(), &times.remaining, |text| {
        data.set_remaining(text);
    });
    put(data.get_ends_at(), &ends, |text| data.set_ends_at(text));
}

#[cfg(test)]
mod tests {
    use jiff::{civil, tz::TimeZone};

    use super::*;

    #[test]
    fn times_read_the_way_the_drawings_write_them() {
        let shown = times(
            Duration::from_millis(547_400),
            Some(Duration::from_secs(1440)),
        );

        assert_eq!(shown.elapsed, "9:07");
        assert_eq!(shown.total, "24:00");
        assert_eq!(shown.left, "−14:53");
        assert_eq!(shown.remaining, "15 min left");
        assert_eq!(short_time(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn an_unknown_length_says_nothing() {
        assert_eq!(times(Duration::from_secs(5), None), Times::default());
        assert_eq!(
            times(Duration::from_secs(5), Some(Duration::ZERO)),
            Times::default()
        );
    }

    #[test]
    fn long_films_say_hours() {
        assert_eq!(spoken(Duration::from_secs(2 * HOUR)), "2 h left");
        assert_eq!(spoken(Duration::from_secs(HOUR + 61)), "1 h 2 min left");
        assert_eq!(spoken(Duration::ZERO), "0 min left");
    }

    #[test]
    fn the_end_follows_the_clock_and_the_speed() {
        let now = civil::date(2026, 12, 23)
            .at(22, 26, 30, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let left = Duration::from_secs(1800);

        assert_eq!(wall_time(&now, left, 1.0, "").as_deref(), Some("22:56"));
        assert_eq!(wall_time(&now, left, 2.0, "").as_deref(), Some("22:41"));
        assert_eq!(wall_time(&now, left, 0.0, ""), None);
    }

    #[test]
    fn an_end_on_the_edge_of_a_minute_does_not_flicker() {
        let now = civil::date(2026, 12, 23)
            .at(20, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap();
        let before = Duration::from_millis(599_900);
        let after = Duration::from_millis(600_100);

        assert_eq!(
            wall_time(&now, after, 1.0, "20:09").as_deref(),
            Some("20:09")
        );
        assert_eq!(
            wall_time(&now, before, 1.0, "20:10").as_deref(),
            Some("20:10")
        );
    }
}
