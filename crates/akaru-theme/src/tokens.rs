#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FittedSpring {
    pub curve: CubicBezier,
    pub duration_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TokenValue {
    Length(f32),
    Number(f32),
    Weight(u16),
    DurationMs(u32),
    Easing(CubicBezier),
    Spring(Spring),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    pub name: &'static str,
    pub value: TokenValue,
}

const fn length(name: &'static str, value: f32) -> Token {
    Token {
        name,
        value: TokenValue::Length(value),
    }
}

const fn number(name: &'static str, value: f32) -> Token {
    Token {
        name,
        value: TokenValue::Number(value),
    }
}

const fn weight(name: &'static str, value: u16) -> Token {
    Token {
        name,
        value: TokenValue::Weight(value),
    }
}

const fn duration(name: &'static str, milliseconds: u32) -> Token {
    Token {
        name,
        value: TokenValue::DurationMs(milliseconds),
    }
}

const fn easing(name: &'static str, x1: f64, y1: f64, x2: f64, y2: f64) -> Token {
    Token {
        name,
        value: TokenValue::Easing(CubicBezier { x1, y1, x2, y2 }),
    }
}

const fn spring(name: &'static str, stiffness: f64, damping: f64, mass: f64) -> Token {
    Token {
        name,
        value: TokenValue::Spring(Spring {
            stiffness,
            damping,
            mass,
        }),
    }
}

pub const TOKENS: &[Token] = &[
    length("rail-width", 80.0),
    length("rail-expanded-width", 260.0),
    length("rail-padding", 16.0),
    length("rail-item-width", 48.0),
    length("rail-item-height", 40.0),
    length("rail-item-gap", 4.0),
    length("rail-item-radius", 16.0),
    length("rail-icon-size", 20.0),
    length("rail-logo-size", 40.0),
    length("rail-group-gap", 8.0),
    length("rail-dock-gutter", 12.0),
    length("rail-dock-cap-padding", 16.0),
    length("rail-bar-height", 60.0),
    length("navigation-blur-radius", 14.0),
    length("top-bar-height", 80.0),
    length("top-bar-padding", 16.0),
    length("top-bar-gap", 12.0),
    length("top-menu-item-padding", 8.0),
    length("top-menu-compact-item-padding", 5.0),
    length("top-menu-item-height", 40.0),
    length("page-padding", 16.0),
    length("page-padding-wide", 32.0),
    length("section-gap", 32.0),
    length("section-gap-wide", 40.0),
    length("radius-md", 6.0),
    length("radius", 8.0),
    length("radius-lg", 12.0),
    length("radius-xl", 16.0),
    length("radius-2xl", 24.0),
    length("radius-popup", 11.2),
    length("poster-width", 200.0),
    length("poster-width-wide", 250.0),
    length("poster-margin", 8.0),
    length("poster-top", 32.0),
    length("poster-caption-gap", 4.0),
    length("poster-caption-top", 8.0),
    length("poster-caption-height", 72.0),
    length("progress-strip", 4.0),
    length("score-badge-width", 56.0),
    length("score-badge-height", 28.0),
    length("badge-sm", 19.2),
    length("badge-md", 24.0),
    length("badge-lg", 28.0),
    length("badge-xl", 32.0),
    length("button-xs", 24.0),
    length("button-sm", 32.0),
    length("button-md", 36.0),
    length("button-lg", 40.0),
    length("button-xl", 48.0),
    length("chip-height", 40.0),
    length("chip-padding", 16.0),
    length("chip-gap", 8.0),
    length("segment-padding-x", 16.0),
    length("segment-padding-y", 8.0),
    length("segment-overlap", 40.0),
    length("capsule-toolbar-height", 56.0),
    length("capsule-toolbar-padding", 20.0),
    length("hero-cover-width", 180.0),
    length("hero-cover-height", 280.0),
    length("hero-padding", 24.0),
    length("hero-gap", 24.0),
    length("hero-title-max", 448.0),
    length("hero-synopsis-max", 512.0),
    length("hero-synopsis-height", 77.0),
    length("hero-container-height", 448.0),
    length("hero-compact-breakpoint", 600.0),
    length("hero-compact-cover-width", 124.0),
    length("hero-compact-top", 20.0),
    length("hero-image-height", 560.0),
    length("hero-text-top", 80.0),
    length("hero-dash-height", 6.0),
    length("hero-dash-width", 12.0),
    length("hero-dash-active-width", 24.0),
    length("hero-dash-gap", 8.0),
    length("hero-dash-radius", 2.0),
    length("dot-hit", 20.0),
    length("dot-bar", 8.0),
    length("dot-bar-hover", 12.0),
    length("dots-offset", 32.0),
    length("banner-home", 400.0),
    length("banner-custom", 480.0),
    length("banner-title", 480.0),
    length("banner-title-small", 416.0),
    length("banner-title-compact", 320.0),
    length("episode-gap", 16.0),
    length("episode-caption-height", 68.0),
    length("grid-gap", 16.0),
    length("glass-blur", 24.0),
    length("toast-width", 360.0),
    length("toast-padding", 12.0),
    length("toast-spacing", 8.0),
    length("settings-tab-width", 240.0),
    length("settings-tab-row-height", 38.0),
    length("settings-section-radius", 17.0),
    length("settings-row-min-height", 60.0),
    length("rail-media-gap", 32.0),
    length("rail-media-padding", 24.0),
    length("text-xs", 12.0),
    length("text-sm", 14.0),
    length("text-base", 16.0),
    length("text-lg", 18.0),
    length("text-xl", 20.0),
    length("text-2xl", 24.0),
    length("text-3xl", 30.0),
    length("text-4xl", 36.0),
    length("text-5xl", 48.0),
    length("text-menu", 18.4),
    length("text-tab", 17.6),
    length("text-help", 13.28),
    length("text-title-md", 32.0),
    length("text-title-lg", 41.6),
    length("text-editorial-title", 34.0),
    length("text-settings-heading", 33.0),
    length("text-question", 44.0),
    length("text-search-field", 22.0),
    length("text-best-match", 42.0),
    length("text-big-type", 58.0),
    length("text-sentence", 27.0),
    number("tracking-tight", -0.025),
    number("badge-tracking", 0.05),
    number("backdrop-focal-y", 0.06),
    number("poster-aspect", 0.75),
    number("episode-aspect", 2.0),
    number("hover-scale-button", 1.01),
    number("hover-scale-icon-button", 1.04),
    number("press-scale-button", 0.98),
    number("press-scale-icon-button", 0.96),
    number("poster-zoom", 1.1),
    number("icon-tilt-scale", 1.05),
    number("icon-tilt-degrees", -2.0),
    weight("weight-regular", 400),
    weight("weight-medium", 500),
    weight("weight-semibold", 600),
    weight("weight-bold", 700),
    weight("weight-extrabold", 800),
    duration("press", 150),
    duration("fade-fast", 150),
    duration("zoom", 200),
    duration("modal", 200),
    duration("menu", 250),
    duration("rail", 300),
    duration("dots", 300),
    duration("tab-panel", 350),
    duration("drawer", 500),
    duration("banner-fade", 500),
    duration("banner-delay", 600),
    duration("home-banner-dim", 700),
    duration("title-banner-dim", 300),
    duration("hero-fade", 1200),
    duration("hero-swap", 900),
    duration("hero-interval", 12000),
    duration("hero-trailer-delay", 1000),
    duration("carousel-interval", 5000),
    duration("continue-interval", 8000),
    duration("tooltip-delay", 50),
    duration("popup-close-delay", 35),
    duration("reveal-stagger", 200),
    duration("reveal-word", 2000),
    duration("mini-player", 320),
    duration("motion-quick", 180),
    duration("motion-base", 420),
    duration("motion-enter", 520),
    duration("motion-exit", 150),
    duration("motion-page-exit", 90),
    duration("motion-page-enter", 220),
    duration("motion-glide", 560),
    duration("motion-stagger", 35),
    duration("motion-field", 300),
    duration("motion-spotlight", 260),
    duration("motion-light-up", 520),
    duration("motion-light-near", 240),
    duration("motion-light-down", 620),
    easing("ease-press", 0.25, 1.0, 0.5, 1.0),
    easing("ease-mini-player", 0.22, 1.0, 0.36, 1.0),
    easing("ease-calm", 0.33, 1.0, 0.68, 1.0),
    easing("ease-glide", 0.34, 1.22, 0.5, 1.0),
    easing("ease-light", 0.3, 0.0, 0.2, 1.0),
    spring("spring-pill", 500.0, 38.0, 1.0),
    spring("spring-page", 260.0, 28.0, 0.7),
    spring("spring-hero", 100.0, 20.0, 1.0),
];

impl CubicBezier {
    fn component(p1: f64, p2: f64, s: f64) -> f64 {
        let inverse = 1.0 - s;

        3.0 * inverse * inverse * s * p1 + 3.0 * inverse * s * s * p2 + s * s * s
    }

    pub fn ease(&self, x: f64) -> f64 {
        let mut low = 0.0;
        let mut high = 1.0;

        for _ in 0..48 {
            let middle = (low + high) / 2.0;

            if Self::component(self.x1, self.x2, middle) < x {
                low = middle;
            } else {
                high = middle;
            }
        }

        Self::component(self.y1, self.y2, (low + high) / 2.0)
    }
}

const SPRING_STEP_SECONDS: f64 = 0.0005;
const SPRING_REST_DELTA: f64 = 0.005;
const SPRING_SAMPLES: usize = 48;

impl Spring {
    fn simulate(&self) -> Vec<f64> {
        let mut position = 0.0;
        let mut velocity = 0.0;
        let mut samples = vec![position];
        let mut settled_since = None;

        while samples.len() < 40_000 {
            let force = -self.stiffness * (position - 1.0) - self.damping * velocity;

            velocity += force / self.mass * SPRING_STEP_SECONDS;
            position += velocity * SPRING_STEP_SECONDS;
            samples.push(position);

            if (position - 1.0).abs() < SPRING_REST_DELTA {
                let since = *settled_since.get_or_insert(samples.len());

                if samples.len() - since > 200 {
                    samples.truncate(since);
                    break;
                }
            } else {
                settled_since = None;
            }
        }

        samples
    }

    pub fn fit(&self) -> FittedSpring {
        let trajectory = self.simulate();
        let duration_ms =
            ((trajectory.len() as f64 * SPRING_STEP_SECONDS * 100.0).round() * 10.0) as u32;
        let targets: Vec<(f64, f64)> = (0..=SPRING_SAMPLES)
            .map(|index| {
                let progress = index as f64 / SPRING_SAMPLES as f64;
                let sample = ((trajectory.len() - 1) as f64 * progress).round() as usize;

                (progress, trajectory[sample])
            })
            .collect();

        FittedSpring {
            curve: fit_curve(&targets),
            duration_ms,
        }
    }
}

fn curve_error(curve: &CubicBezier, targets: &[(f64, f64)]) -> f64 {
    targets
        .iter()
        .map(|&(x, y)| (curve.ease(x) - y).abs())
        .fold(0.0, f64::max)
}

fn fit_curve(targets: &[(f64, f64)]) -> CubicBezier {
    let mut best = coarse_fit(targets);

    let mut best_error = curve_error(&to_curve(best), targets);
    let mut step = 0.05;

    while step > 0.0002 {
        let mut improved = false;

        for candidate in (1..81).filter_map(move |moves| neighbour(best, moves, step)) {
            let error = curve_error(&to_curve(candidate), targets);

            if error < best_error {
                best = candidate;
                best_error = error;
                improved = true;
            }
        }

        if !improved {
            step /= 2.0;
        }
    }

    to_curve(best.map(|value| (value * 1000.0).round() / 1000.0))
}

fn neighbour(origin: [f64; 4], moves: u32, step: f64) -> Option<[f64; 4]> {
    let mut candidate = origin;
    let mut remaining = moves;

    for (axis, value) in candidate.iter_mut().enumerate() {
        *value += (f64::from(remaining % 3) - 1.0) * step;
        remaining /= 3;

        if !within_bounds(axis, *value) {
            return None;
        }
    }

    Some(candidate)
}

fn coarse_fit(targets: &[(f64, f64)]) -> [f64; 4] {
    let mut best = [0.2, 1.0, 0.3, 1.0];
    let mut best_error = f64::INFINITY;

    for x1 in grid(0.0, 1.0, 10) {
        for y1 in grid(0.0, 2.0, 10) {
            for x2 in grid(0.0, 1.0, 10) {
                for y2 in grid(0.8, 1.2, 8) {
                    let candidate = [x1, y1, x2, y2];
                    let error = curve_error(&to_curve(candidate), targets);

                    if error < best_error {
                        best = candidate;
                        best_error = error;
                    }
                }
            }
        }
    }

    best
}

fn grid(start: f64, end: f64, steps: u32) -> impl Iterator<Item = f64> {
    (0..=steps).map(move |index| start + (end - start) * f64::from(index) / f64::from(steps))
}

fn within_bounds(axis: usize, value: f64) -> bool {
    match axis {
        0 | 2 => (0.0..=1.0).contains(&value),
        _ => (-0.5..=2.0).contains(&value),
    }
}

const fn to_curve([x1, y1, x2, y2]: [f64; 4]) -> CubicBezier {
    CubicBezier { x1, y1, x2, y2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_fit_within_two_percent() {
        let springs = TOKENS.iter().filter_map(|token| match token.value {
            TokenValue::Spring(spring) => Some(spring),
            _ => None,
        });

        for spring in springs {
            let trajectory = spring.simulate();
            let fitted = spring.fit();

            let worst = (0..=SPRING_SAMPLES * 4)
                .map(|index| {
                    let progress = index as f64 / (SPRING_SAMPLES * 4) as f64;
                    let sample = ((trajectory.len() - 1) as f64 * progress).round() as usize;

                    (fitted.curve.ease(progress) - trajectory[sample]).abs()
                })
                .fold(0.0, f64::max);

            assert!(worst < 0.02, "{spring:?} misses its trajectory by {worst}");
            assert!((150..=1000).contains(&fitted.duration_ms));
        }
    }

    #[test]
    fn token_names_are_unique() {
        let mut names: Vec<_> = TOKENS.iter().map(|token| token.name).collect();

        names.sort_unstable();
        names.dedup();

        assert_eq!(names.len(), TOKENS.len());
    }
}
