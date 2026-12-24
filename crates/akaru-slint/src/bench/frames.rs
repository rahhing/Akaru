use std::{
    cell::RefCell,
    fmt,
    time::{Duration, Instant},
};

const LATE_FACTOR: f64 = 1.5;

#[derive(Clone, Copy)]
struct Reading {
    at: Instant,
    window: Duration,
    program: Duration,
}

#[derive(Default)]
pub struct Frames(RefCell<Option<Vec<Reading>>>);

pub struct Report {
    lasted: Duration,
    frames: usize,
    late: usize,
    intervals: Spread,
    window: Spread,
    program: Duration,
}

pub struct Spread {
    mean: Duration,
    median: Duration,
    p95: Duration,
    p99: Duration,
    max: Duration,
}

#[cfg(unix)]
mod processor {
    use std::time::Duration;

    use rustix::time::{ClockId, clock_gettime};

    fn used(clock: ClockId) -> Duration {
        clock_gettime(clock).try_into().unwrap_or_default()
    }

    pub fn of_this_thread() -> Duration {
        used(ClockId::ThreadCPUTime)
    }

    pub fn of_the_program() -> Duration {
        used(ClockId::ProcessCPUTime)
    }
}

#[cfg(not(unix))]
mod processor {
    use std::time::Duration;

    pub fn of_this_thread() -> Duration {
        Duration::ZERO
    }

    pub fn of_the_program() -> Duration {
        Duration::ZERO
    }
}

impl Reading {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            window: processor::of_this_thread(),
            program: processor::of_the_program(),
        }
    }
}

impl Frames {
    #[cfg_attr(target_os = "android", expect(dead_code))]
    pub fn next(&self) {
        if let Some(readings) = self.0.borrow_mut().as_mut() {
            readings.push(Reading::now());
        }
    }

    pub fn count(&self) {
        self.0.replace(Some(vec![Reading::now()]));
    }

    pub fn report(&self) -> Option<Report> {
        let mut readings = self.0.take()?;

        readings.push(Reading::now());
        Report::of(&readings)
    }
}

impl Report {
    fn of(readings: &[Reading]) -> Option<Self> {
        let (first, last) = (readings.first()?, readings.last()?);
        let drawn = readings.get(1..readings.len() - 1)?;

        let between = |spent: fn(&Reading, &Reading) -> Duration| {
            drawn
                .windows(2)
                .map(|pair| spent(&pair[0], &pair[1]))
                .collect::<Vec<_>>()
        };
        let intervals = between(|one, next| next.at - one.at);

        let interval_spread = Spread::of(intervals.clone())?;
        let late_after = interval_spread.median.mul_f64(LATE_FACTOR);

        Some(Self {
            lasted: last.at - first.at,
            frames: drawn.len(),
            late: intervals
                .iter()
                .filter(|interval| **interval > late_after)
                .count(),
            intervals: interval_spread,
            window: Spread::of(between(|one, next| next.window - one.window))?,
            program: last.program - first.program,
        })
    }

    fn a_second(&self) -> f64 {
        self.frames as f64 / self.lasted.as_secs_f64()
    }

    fn program_for_each_frame(&self) -> Duration {
        self.program.div_f64(self.frames as f64)
    }

    fn share_of_a_core(&self) -> f64 {
        100.0 * self.program.as_secs_f64() / self.lasted.as_secs_f64()
    }
}

impl Spread {
    pub fn of(mut values: Vec<Duration>) -> Option<Self> {
        values.sort_unstable();

        let at = |fraction: f64| {
            let index = ((values.len() - 1) as f64 * fraction).round() as usize;

            values[index]
        };

        Some(Self {
            median: *values.get(values.len() / 2)?,
            mean: values.iter().sum::<Duration>().div_f64(values.len() as f64),
            p95: at(0.95),
            p99: at(0.99),
            max: *values.last()?,
        })
    }
}

impl fmt::Display for Spread {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "mean {:.2} ms, median {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
            milliseconds(self.mean),
            milliseconds(self.median),
            milliseconds(self.p95),
            milliseconds(self.p99),
            milliseconds(self.max),
        )
    }
}

impl fmt::Display for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            formatter,
            "frames: {} in {:.2} s ({:.1} per second)",
            self.frames,
            self.lasted.as_secs_f64(),
            self.a_second()
        )?;
        writeln!(formatter, "frame interval: {}", self.intervals)?;
        writeln!(
            formatter,
            "late frames (over {LATE_FACTOR}x the median interval): {}",
            self.late
        )?;
        writeln!(
            formatter,
            "processor time of the window's thread for each frame: {}",
            self.window
        )?;
        write!(
            formatter,
            "processor time of the program: {:.2} ms for each frame, {:.1} % of a core",
            milliseconds(self.program_for_each_frame()),
            self.share_of_a_core()
        )
    }
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn milliseconds_list(values: &[u64]) -> Vec<Duration> {
        values.iter().copied().map(Duration::from_millis).collect()
    }

    fn readings(at: &[u64]) -> Vec<Reading> {
        let origin = Instant::now();

        at.iter()
            .copied()
            .map(Duration::from_millis)
            .map(|passed| Reading {
                at: origin + passed,
                window: passed / 2,
                program: passed * 2,
            })
            .collect()
    }

    #[test]
    fn spread_reports_percentiles_of_sorted_values() {
        let spread = Spread::of(milliseconds_list(&[9, 1, 5, 3, 7, 2, 8, 4, 6, 10]))
            .expect("ten values have a spread");

        assert_eq!(spread.mean, Duration::from_micros(5500));
        assert_eq!(spread.median, Duration::from_millis(6));
        assert_eq!(spread.p95, Duration::from_millis(10));
        assert_eq!(spread.max, Duration::from_millis(10));
    }

    #[test]
    fn an_empty_sample_has_no_spread() {
        assert!(Spread::of(Vec::new()).is_none());
    }

    #[test]
    fn late_frames_are_counted_against_the_median_interval() {
        let report = Report::of(&readings(&[0, 1, 8, 15, 22, 36, 43, 50]))
            .expect("six frames make a report");

        assert_eq!(report.frames, 6);
        assert_eq!(report.late, 1);
        assert_eq!(report.intervals.max, Duration::from_millis(14));
    }

    #[test]
    fn the_program_is_charged_for_the_whole_time() {
        let report = Report::of(&readings(&[0, 10, 20, 30, 100])).expect("three frames");

        assert_eq!(report.window.median, Duration::from_millis(5));
        assert_eq!(report.program, Duration::from_millis(200));
        assert_eq!(report.share_of_a_core(), 200.0);
    }

    #[test]
    fn nothing_is_counted_before_it_is_asked_for() {
        let frames = Frames::default();

        frames.next();

        assert!(frames.report().is_none());
    }
}
