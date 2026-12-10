use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

use slint::{ComponentHandle, RenderingState, SetRenderingNotifierError, Timer, TimerMode};

use crate::{AppWindow, LibraryData, artwork_store::ArtworkStore};

const SETTLE: Duration = Duration::from_secs(3);
const TICK: Duration = Duration::from_millis(1);
pub const SPEED: f32 = 3000.0;
const LATE_FACTOR: f64 = 1.5;

#[derive(Default)]
struct Samples {
    running: bool,
    render_started: Option<Instant>,
    presented: Vec<Instant>,
    renders: Vec<Duration>,
}

pub struct ScrollBench {
    samples: Rc<RefCell<Samples>>,
    settle: Timer,
    tick: Timer,
    started: Cell<Option<Instant>>,
}

pub struct Report {
    seconds: f64,
    distance: f32,
    frames: usize,
    intervals: Spread,
    renders: Spread,
    late: usize,
    artwork_pending: usize,
}

pub struct Spread {
    median: Duration,
    p95: Duration,
    p99: Duration,
    max: Duration,
}

impl ScrollBench {
    pub fn start(
        ui: &AppWindow,
        length: Duration,
        artwork: Rc<ArtworkStore>,
    ) -> Result<Rc<Self>, SetRenderingNotifierError> {
        let samples = Rc::new(RefCell::new(Samples::default()));
        let recorder = Rc::clone(&samples);

        ui.window()
            .set_rendering_notifier(move |state, _api| record(&recorder, state))?;

        let bench = Rc::new(Self {
            samples,
            settle: Timer::default(),
            tick: Timer::default(),
            started: Cell::new(None),
        });
        let weak_bench = Rc::downgrade(&bench);
        let handle = ui.as_weak();

        bench.settle.start(TimerMode::SingleShot, SETTLE, move || {
            let (Some(bench), Some(ui)) = (weak_bench.upgrade(), handle.upgrade()) else {
                return;
            };

            bench.run(&ui, length, artwork.clone());
        });

        Ok(bench)
    }

    fn run(self: &Rc<Self>, ui: &AppWindow, length: Duration, artwork: Rc<ArtworkStore>) {
        let started = Instant::now();
        let weak_bench = Rc::downgrade(self);
        let handle = ui.as_weak();

        self.started.set(Some(started));
        self.samples.borrow_mut().running = true;

        self.tick.start(TimerMode::Repeated, TICK, move || {
            let (Some(bench), Some(ui)) = (weak_bench.upgrade(), handle.upgrade()) else {
                return;
            };
            let elapsed = started.elapsed();

            ui.global::<LibraryData>()
                .set_scroll(-(SPEED * elapsed.as_secs_f32()));
            ui.window().request_redraw();

            if elapsed >= length {
                bench.finish(elapsed, artwork.pending());
            }
        });
    }

    fn finish(&self, elapsed: Duration, artwork_pending: usize) {
        self.tick.stop();

        let mut samples = self.samples.borrow_mut();

        samples.running = false;

        match Report::from_samples(&samples, elapsed, artwork_pending) {
            Some(report) => println!("{report}"),
            None => println!("no frames were rendered while scrolling"),
        }

        let _ignored = slint::quit_event_loop();
    }
}

fn record(samples: &RefCell<Samples>, state: RenderingState) {
    let mut samples = samples.borrow_mut();

    if !samples.running {
        return;
    }

    match state {
        RenderingState::BeforeRendering => samples.render_started = Some(Instant::now()),
        RenderingState::AfterRendering => {
            let now = Instant::now();

            if let Some(started) = samples.render_started.take() {
                samples.renders.push(now - started);
            }
            samples.presented.push(now);
        }
        _ => {}
    }
}

impl Report {
    fn from_samples(samples: &Samples, elapsed: Duration, artwork_pending: usize) -> Option<Self> {
        let intervals: Vec<Duration> = samples
            .presented
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        let interval_spread = Spread::of(intervals.clone())?;
        let late_threshold = interval_spread.median.mul_f64(LATE_FACTOR);

        Some(Self {
            seconds: elapsed.as_secs_f64(),
            distance: SPEED * elapsed.as_secs_f32(),
            frames: samples.presented.len(),
            late: intervals
                .iter()
                .filter(|interval| **interval > late_threshold)
                .count(),
            intervals: interval_spread,
            renders: Spread::of(samples.renders.clone())?,
            artwork_pending,
        })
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
            "median {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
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
            "scrolled {:.0} px in {:.2} s at {SPEED:.0} px/s",
            self.distance, self.seconds
        )?;
        writeln!(
            formatter,
            "frames: {} ({:.1} per second)",
            self.frames,
            self.frames as f64 / self.seconds
        )?;
        writeln!(formatter, "frame interval: {}", self.intervals)?;
        writeln!(formatter, "render time: {}", self.renders)?;
        writeln!(
            formatter,
            "late frames (over {LATE_FACTOR}x the median interval): {}",
            self.late
        )?;
        write!(
            formatter,
            "artwork requests still pending: {}",
            self.artwork_pending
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

    #[test]
    fn spread_reports_percentiles_of_sorted_values() {
        let spread = Spread::of(milliseconds_list(&[9, 1, 5, 3, 7, 2, 8, 4, 6, 10]))
            .expect("ten values have a spread");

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
        let origin = Instant::now();
        let samples = Samples {
            running: false,
            render_started: None,
            presented: [0, 7, 14, 21, 35, 42]
                .iter()
                .map(|offset| origin + Duration::from_millis(*offset))
                .collect(),
            renders: milliseconds_list(&[2, 2, 3, 2, 2, 2]),
        };

        let report = Report::from_samples(&samples, Duration::from_secs(1), 0)
            .expect("six frames make a report");

        assert_eq!(report.frames, 6);
        assert_eq!(report.late, 1);
        assert_eq!(report.intervals.max, Duration::from_millis(14));
    }
}
