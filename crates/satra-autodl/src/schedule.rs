use std::time::Duration;

use satra_types::Timestamp;

pub const DENSE_INTERVAL: Duration = Duration::from_secs(5 * 60);
pub const SPARSE_INTERVAL: Duration = Duration::from_secs(60 * 60);
const DENSE_WINDOW_MS: i64 = 4 * 60 * 60 * 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Airing {
    pub time: Timestamp,
    pub episode: u32,
}

pub fn poll_at(now: Timestamp, previous: Option<Timestamp>, airings: &[Airing]) -> Timestamp {
    let Some(previous) = previous.filter(|previous| *previous <= now) else {
        return now;
    };
    let dense = airings.iter().any(|airing| {
        let since = now.unix_millis().saturating_sub(airing.time.unix_millis());

        (0..DENSE_WINDOW_MS).contains(&since)
    });
    let interval = if dense {
        DENSE_INTERVAL
    } else {
        SPARSE_INTERVAL
    };

    let next = Timestamp::from_unix_millis(
        previous
            .unix_millis()
            .saturating_add(interval.as_millis() as i64),
    );

    airings
        .iter()
        .map(|airing| airing.time)
        .filter(|airing| *airing > previous && *airing <= next)
        .min()
        .unwrap_or(next)
}
