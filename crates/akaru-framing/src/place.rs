use std::ops::RangeInclusive;

use crate::subject::{Head, ROWS, Subject};

const STEPS: usize = 48;
const FINER: usize = 6;
const PLAIN_TOP: f32 = 0.28;
const SOMETHING: f32 = 0.004;
const BODY: f32 = 5.0;
const MENU_TOP: f32 = 0.34;
const SHELVES: f32 = 0.8;
const SMALLEST: f32 = 0.7;
const WIDTHS: usize = 10;
const FADE: f32 = 0.1;
const SMALLER: f32 = 0.5;
const PLAIN_LEAN: f32 = 0.06;
const LEAST_SEEN: f32 = 0.2;
const TOP_FIRST: f32 = 0.7;
const CUT_HEAD: f32 = 1.6;
const NARROW: f32 = 0.2;
const ROOMY: f32 = 0.4;
const USABLE: RangeInclusive<f32> = 1e-4..=1e4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quiet {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Quiet {
    fn covers(&self, left: f32, top: f32, right: f32, bottom: f32) -> f32 {
        let across = (self.right.min(right) - self.left.max(left)).max(0.0);
        let down = (self.bottom.min(bottom) - self.top.max(top)).max(0.0);

        across * down / ((right - left) * (bottom - top)).max(f32::EPSILON)
    }

    fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn middle_beside(&self) -> f32 {
        let beside = ((1.0 - self.right - NARROW) / (ROOMY - NARROW)).clamp(0.0, 1.0);

        0.5 + beside * self.right / 2.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub aspect: f32,
    pub quiet: Quiet,
    pub seen: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface {
    pub aspect: f32,
    pub bar: f32,
    pub menu: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Across,
    Down,
}

struct Span {
    start: f32,
    end: f32,
    weight: f32,
    head: Head,
}

struct Scene {
    axis: Axis,
    view: f32,
    spans: Vec<Span>,
    mass: Vec<f32>,
    total: f32,
    quiet: Quiet,
}

impl Scene {
    fn new(subject: &Subject, axis: Axis, view: f32, quiet: Quiet) -> Self {
        let mass = match axis {
            Axis::Across => subject.across().to_vec(),
            Axis::Down if subject.heads.is_empty() => top_first(subject.down()),
            Axis::Down => subject.down().to_vec(),
        };
        let spans = subject.heads.iter().map(|head| {
            let (start, size) = match axis {
                Axis::Across => (head.x, head.width),
                Axis::Down => (head.y, head.height),
            };

            Span {
                start,
                end: start + size,
                weight: head.weight,
                head: *head,
            }
        });

        Self {
            axis,
            view,
            spans: spans.collect(),
            total: mass.iter().sum::<f32>().max(f32::EPSILON),
            mass,
            quiet,
        }
    }

    fn is_plain(&self) -> bool {
        self.spans.is_empty() && self.total / (self.mass.len() as f32) < SOMETHING
    }

    fn seen_through(mut self, left: f32, width: f32) -> Self {
        for span in &mut self.spans {
            span.head.x = left + span.head.x * width;
            span.head.width *= width;
        }
        self
    }

    fn middle(&self) -> f32 {
        match self.axis {
            Axis::Down if self.quiet.is_empty() => 0.43,
            Axis::Down => 0.38,
            Axis::Across if self.quiet.is_empty() || self.quiet.left > 0.2 => 0.5,
            Axis::Across => self.quiet.middle_beside(),
        }
    }

    fn eyes(&self, span: &Span) -> f32 {
        let share = match self.axis {
            Axis::Down => 0.55,
            Axis::Across => 0.5,
        };

        span.start + share * (span.end - span.start)
    }

    fn kept(&self, span: &Span, start: f32) -> f32 {
        let size = span.end - span.start;
        let (before, after) = match self.axis {
            Axis::Down => (0.14 * size, 0.2 * size),
            Axis::Across => (0.2 * size, 0.2 * size),
        };
        let from = (span.start - before).max(0.0);
        let to = (span.end + after).min(1.0);
        let end = start + self.view;

        let seen = ((to.min(end) - from.max(start)) / (to - from)).clamp(0.0, 1.0);
        let whole = seen - 2.6 * seen * (1.0 - seen) - self.headless(span, start);
        let near =
            1.0 - ((start + 0.47 * self.view - self.eyes(span)).abs() / (0.5 * size)).min(1.5);
        let crowded = (((to - from) / self.view - 0.92) / 0.2).clamp(0.0, 1.0);

        whole + (near - whole) * crowded
    }

    fn headless(&self, span: &Span, start: f32) -> f32 {
        if self.axis == Axis::Across {
            return 0.0;
        }

        let size = span.end - span.start;
        let cut = ((start - span.start) / size).clamp(0.0, 1.0);
        let body = 1.0 - ((start - span.end) / (BODY * size)).clamp(0.0, 1.0);

        CUT_HEAD * cut * body
    }

    fn hidden(&self, span: &Span, start: f32) -> f32 {
        if self.quiet.is_empty() {
            return 0.0;
        }

        let from = (span.start - start) / self.view;
        let to = (span.end - start) / self.view;
        let head = span.head;

        match self.axis {
            Axis::Down => self.quiet.covers(head.x, from, head.x + head.width, to),
            Axis::Across => self.quiet.covers(from, head.y, to, head.y + head.height),
        }
    }

    fn seen_mass(&self, start: f32) -> f32 {
        let size = self.mass.len() as f32;
        let end = start + self.view;

        self.mass
            .iter()
            .enumerate()
            .map(|(place, mass)| {
                let place = place as f32;
                let share = ((place + 1.0).min(end * size) - place.max(start * size)).max(0.0);

                mass * share
            })
            .sum::<f32>()
            / self.total
    }

    fn balance(&self, start: f32) -> f32 {
        let size = self.mass.len() as f32;
        let middle = self
            .mass
            .iter()
            .enumerate()
            .map(|(place, mass)| (place as f32 + 0.5) / size * mass)
            .sum::<f32>()
            / self.total;

        ((middle - start) / self.view - self.middle()).powi(2)
    }

    fn worth(&self, start: f32) -> f32 {
        let weights = self.spans.iter().map(|span| span.weight).sum::<f32>();

        if weights <= 0.0 {
            return self.seen_mass(start) - 1.2 * self.balance(start);
        }

        let heads = self
            .spans
            .iter()
            .map(|span| {
                let off = (self.eyes(span) - start) / self.view - self.middle();

                span.weight
                    * (self.kept(span, start)
                        - 0.55 * self.hidden(span, start)
                        - 0.9 * off.powi(2).min(0.6))
            })
            .sum::<f32>()
            / weights;

        heads + 0.3 * self.seen_mass(start)
    }

    fn best(&self, from: f32, to: f32) -> (f32, f32) {
        let search = |from: f32, to: f32, steps: usize| {
            (0..=steps)
                .map(|step| from + (to - from) * step as f32 / steps as f32)
                .map(|start| (start, self.worth(start)))
                .fold(
                    (from, f32::MIN),
                    |best, one| {
                        if one.1 > best.1 { one } else { best }
                    },
                )
        };
        let coarse = search(from, to, STEPS).0;
        let step = (to - from) / STEPS as f32;

        search(
            (coarse - step).max(from),
            (coarse + step).min(to),
            2 * FINER,
        )
    }
}

fn top_first(mut rows: [f32; ROWS]) -> Vec<f32> {
    let total = rows.iter().sum::<f32>().max(f32::EPSILON);
    let mut above = 0.0;

    for row in &mut rows {
        let share = above / total;

        above += *row;
        *row *= 1.0 - TOP_FIRST * share;
    }
    rows.to_vec()
}

const WHOLE: Placement = Placement {
    x: 0.0,
    y: 0.0,
    width: 1.0,
    height: 1.0,
};

pub fn place(subject: &Subject, picture_aspect: f32, room: Room) -> Placement {
    let wide = picture_aspect / room.aspect;

    if !USABLE.contains(&wide) {
        return WHOLE;
    }

    let (axis, extent) = if wide >= 1.0 {
        (Axis::Across, wide)
    } else {
        (Axis::Down, wide.recip())
    };
    let seen = match axis {
        Axis::Across => 1.0,
        Axis::Down => room.seen.map_or(1.0, |seen| seen.clamp(LEAST_SEEN, 1.0)),
    };
    let quiet = Quiet {
        top: room.quiet.top / seen,
        bottom: room.quiet.bottom / seen,
        ..room.quiet
    };

    let scene = Scene::new(subject, axis, seen / extent, quiet);
    let free = 1.0 - extent.recip();

    let start = if scene.is_plain() {
        free * match axis {
            Axis::Across => 0.5,
            Axis::Down => PLAIN_TOP,
        }
    } else {
        scene.best(0.0, free).0
    };

    match axis {
        Axis::Across => Placement {
            x: -start * extent,
            width: extent,
            ..WHOLE
        },
        Axis::Down => Placement {
            y: -start * extent,
            height: extent,
            ..WHOLE
        },
    }
}

pub fn compose(subject: &Subject, picture_aspect: f32, surface: Surface) -> Placement {
    let wide = picture_aspect / surface.aspect;

    if !USABLE.contains(&wide) {
        return WHOLE;
    }

    let menu = |top: f32, height: f32| Quiet {
        left: 0.0,
        top: (MENU_TOP - top) / height,
        right: surface.menu.clamp(0.0, 1.0),
        bottom: 2.0,
    };

    if wide >= 1.0 {
        let scene = Scene::new(subject, Axis::Across, wide.recip(), menu(0.0, 1.0));
        let free = 1.0 - scene.view;

        let start = if scene.is_plain() {
            0.5 * free
        } else {
            scene.best(0.0, free).0
        };

        return Placement {
            x: -start * wide,
            width: wide,
            ..WHOLE
        };
    }

    let top = surface.bar.clamp(0.0, 0.3);
    let shown = SHELVES - top;
    let smallest = if surface.menu > 0.0 {
        wide.max(SMALLEST)
    } else {
        1.0
    };
    let widths = if smallest < 1.0 { WIDTHS } else { 0 };

    (0..=widths)
        .map(|step| 1.0 - (1.0 - smallest) * step as f32 / WIDTHS as f32)
        .map(|width| {
            let height = width / wide;
            let left = 1.0 - width;
            let mut quiet = menu(top, shown);

            quiet.right = quiet
                .right
                .max(if left > 0.0 { left + FADE * width } else { 0.0 });

            let scene =
                Scene::new(subject, Axis::Down, shown / height, quiet).seen_through(left, width);
            let (from, to) = (top / height, (top + height - 1.0) / height);

            let (start, worth) = if scene.is_plain() {
                (from + PLAIN_LEAN * (to - from), 0.0)
            } else {
                scene.best(from, to)
            };
            let placement = Placement {
                x: left,
                y: (top - start * height).max(1.0 - height).min(0.0),
                width,
                height,
            };

            (placement, worth - SMALLER * left)
        })
        .fold(
            (WHOLE, f32::MIN),
            |best, one| {
                if one.1 > best.1 { one } else { best }
            },
        )
        .0
}

#[cfg(test)]
mod tests {
    use super::{Placement, Quiet, Room, SHELVES, Surface, compose, place};
    use crate::subject::{Head, Subject};

    fn head(x: f32, y: f32, width: f32, height: f32) -> Head {
        Head {
            x,
            y,
            width,
            height,
            weight: (width * height).sqrt(),
        }
    }

    fn figure(head: Head) -> Subject {
        let middle = head.x + head.width / 2.0;

        Subject::new(vec![head], |x, y| {
            f32::from(y > head.y && (x - middle).abs() < head.width)
        })
    }

    fn shown(placement: Placement, head: Head) -> (f32, f32, f32, f32) {
        (
            placement.x + head.x * placement.width,
            placement.y + head.y * placement.height,
            placement.x + (head.x + head.width) * placement.width,
            placement.y + (head.y + head.height) * placement.height,
        )
    }

    fn room(aspect: f32) -> Room {
        Room {
            aspect,
            ..Room::default()
        }
    }

    #[test]
    fn no_shape_of_a_window_breaks_the_backdrop() {
        let subject = figure(head(0.6, 0.1, 0.1, 0.2));

        for step in 0..60_000 {
            let aspect = 1.7 + step as f32 * 0.000_02;
            let at = compose(
                &subject,
                16.0 / 9.0,
                Surface {
                    aspect,
                    bar: 0.05,
                    menu: 0.4,
                },
            );

            assert!(at.height >= 0.999 && at.y <= 0.0, "{aspect}: {at:?}");
        }
    }

    #[test]
    fn unusable_numbers_leave_the_picture_filling_its_frame() {
        let subject = figure(head(0.2, 0.1, 0.2, 0.2));
        let odd = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -1.0,
            1e-40,
            1e30,
        ];

        for value in odd {
            for at in [
                place(&subject, value, room(1.0)),
                place(&subject, 1.5, room(value)),
                place(
                    &subject,
                    0.7,
                    Room {
                        aspect: 2.0,
                        quiet: Quiet {
                            left: value,
                            top: value,
                            right: value,
                            bottom: value,
                        },
                        seen: Some(value),
                    },
                ),
                compose(
                    &subject,
                    1.78,
                    Surface {
                        aspect: 2.4,
                        bar: value,
                        menu: value,
                    },
                ),
                compose(
                    &subject,
                    value,
                    Surface {
                        aspect: 2.4,
                        ..Surface::default()
                    },
                ),
            ] {
                let numbers = [at.x, at.y, at.width, at.height];

                assert!(numbers.iter().all(|n| n.is_finite()), "{value}: {at:?}");
                assert!(at.width >= 0.6999 && at.height >= 0.9999, "{value}: {at:?}");
            }
        }
    }

    #[test]
    fn a_picture_always_fills_its_frame() {
        for picture in [0.5, 0.68, 1.0, 1.78, 4.75] {
            for frame in [0.4, 0.67, 1.0, 1.78, 3.2, 6.0] {
                for subject in [
                    Subject::default(),
                    figure(head(0.1, 0.02, 0.2, 0.2)),
                    figure(head(0.7, 0.7, 0.3, 0.3)),
                ] {
                    let at = place(&subject, picture, room(frame));

                    assert!(at.x <= 1e-4 && at.x + at.width >= 0.9999, "{at:?}");
                    assert!(at.y <= 1e-4 && at.y + at.height >= 0.9999, "{at:?}");
                    assert!((at.width / at.height * frame / picture - 1.0).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn a_head_that_fits_is_never_cut() {
        for top in [0.0, 0.05, 0.2, 0.4, 0.6, 0.75] {
            let head = head(0.4, top, 0.15, 0.25);
            let (_, from, _, to) = shown(place(&figure(head), 16.0 / 9.0, room(3.2)), head);

            assert!(from >= -1e-3 && to <= 1.001, "{top}: {from} to {to}");
        }
        for left in [0.0, 0.1, 0.45, 0.7, 0.85] {
            let head = head(left, 0.1, 0.15, 0.25);
            let (from, _, to, _) = shown(place(&figure(head), 16.0 / 9.0, room(0.67)), head);

            assert!(from >= -1e-3 && to <= 1.001, "{left}: {from} to {to}");
        }
    }

    #[test]
    fn a_face_larger_than_the_frame_shows_its_eyes() {
        let head = head(0.3, 0.05, 0.4, 0.8);
        let (_, from, _, to) = shown(place(&figure(head), 16.0 / 9.0, room(4.2)), head);

        let eyes = from + 0.55 * (to - from);

        assert!((0.3..0.62).contains(&eyes), "{eyes}");
    }

    #[test]
    fn a_larger_head_wins_over_a_smaller_one() {
        let large = head(0.05, 0.2, 0.25, 0.4);
        let small = head(0.9, 0.2, 0.06, 0.1);

        let subject = Subject::new(vec![large, small], |_, _| 0.2);
        let (from, _, to, _) = shown(place(&subject, 16.0 / 9.0, room(0.67)), large);

        assert!(from >= -1e-3 && to <= 1.001, "{from} to {to}");
    }

    #[test]
    fn no_body_is_shown_without_its_head() {
        let standing = [head(0.1, 0.1, 0.1, 0.12), head(0.3, 0.14, 0.1, 0.12)];
        let sitting = Head {
            weight: 0.13,
            ..head(0.5, 0.5, 0.11, 0.13)
        };

        let subject = Subject::new([standing.as_slice(), &[sitting]].concat(), |_, y| {
            f32::from(y > 0.1) * 0.5
        });
        let at = place(&subject, 0.71, room(1.78));

        for head in standing {
            let (_, from, _, to) = shown(at, head);

            assert!(from >= -1e-3 && to <= 1.001, "{from} to {to}");
        }
    }

    #[test]
    fn a_head_moves_out_of_the_words() {
        let head = head(0.1, 0.4, 0.14, 0.2);
        let words = Quiet {
            left: 0.0,
            top: 0.5,
            right: 0.5,
            bottom: 1.0,
        };
        let free = place(&figure(head), 16.0 / 9.0, room(2.6));

        let kept = place(
            &figure(head),
            16.0 / 9.0,
            Room {
                quiet: words,
                ..room(2.6)
            },
        );

        assert!(shown(kept, head).3 <= shown(free, head).3);
        assert!(shown(kept, head).3 <= 0.55, "{:?}", shown(kept, head));
        assert!(shown(kept, head).1 >= -1e-3);
    }

    #[test]
    fn words_along_the_whole_foot_leave_the_subject_in_the_middle() {
        let foot = Room {
            quiet: Quiet {
                left: 0.0,
                top: 0.55,
                right: 1.0,
                bottom: 1.0,
            },
            ..room(1.3)
        };
        let animal = Subject::new(Vec::new(), |x, _| f32::from((0.1..0.72).contains(&x)));
        let face = head(0.45, 0.1, 0.1, 0.2);

        let at = place(&animal, 2.0, foot);
        let (from, _, to, _) = shown(place(&figure(face), 2.0, foot), face);

        assert!(at.x + 0.1 * at.width >= -0.03, "{at:?}");
        assert!(at.x + 0.72 * at.width <= 1.03, "{at:?}");
        assert!((0.4..0.6).contains(&((from + to) / 2.0)), "{from} to {to}");
    }

    #[test]
    fn a_head_stays_in_the_part_that_is_seen() {
        for top in [0.1, 0.3, 0.5] {
            let head = head(0.6, top, 0.1, 0.18);
            let covered = Room {
                seen: Some(0.6),
                ..room(3.0)
            };

            let (_, from, _, to) = shown(place(&figure(head), 16.0 / 9.0, covered), head);

            assert!(from >= -1e-3 && to <= 0.601, "{top}: {from} to {to}");
        }
    }

    #[test]
    fn a_picture_without_a_subject_leans_to_its_upper_part() {
        let at = place(&Subject::default(), 16.0 / 9.0, room(3.2));

        assert!((at.y / (1.0 - at.height) - 0.28).abs() < 1e-3);

        let at = place(&Subject::default(), 16.0 / 9.0, room(0.67));

        assert!((at.x / (1.0 - at.width) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn a_frame_that_grows_does_not_make_the_picture_jump() {
        let head = head(0.55, 0.12, 0.18, 0.3);
        let subject = figure(head);
        let mut before = place(&subject, 16.0 / 9.0, room(2.0));

        for step in 1..200 {
            let after = place(&subject, 16.0 / 9.0, room(2.0 + step as f32 / 100.0));

            assert!((after.y - before.y).abs() < 0.03, "{before:?} {after:?}");

            before = after;
        }
    }

    const SURFACES: [f32; 7] = [1.0, 1.5, 1.8, 2.3, 2.7, 3.3, 5.0];

    fn page(aspect: f32) -> Surface {
        Surface {
            aspect,
            bar: 0.1,
            menu: 0.42,
        }
    }

    #[test]
    fn a_backdrop_reaches_the_right_edge_and_keeps_its_shape() {
        for picture in [1.4, 1.78, 2.4, 4.75] {
            for aspect in SURFACES {
                for subject in [
                    Subject::default(),
                    figure(head(0.1, 0.05, 0.15, 0.25)),
                    figure(head(0.7, 0.5, 0.2, 0.3)),
                ] {
                    let at = compose(&subject, picture, page(aspect));

                    assert!(at.x + at.width >= 0.9999, "{at:?}");
                    assert!(at.x <= 0.3001, "{at:?}");
                    assert!(at.y <= 1e-4 && at.y + at.height >= 0.9999, "{at:?}");
                    assert!((at.width / at.height * aspect / picture - 1.0).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn a_backdrop_keeps_the_head_between_the_bar_and_the_shelves() {
        for aspect in [1.8, 2.3, 2.7, 3.3] {
            for top in [0.0, 0.1, 0.3, 0.5] {
                let head = head(0.62, top, 0.12, 0.2);
                let (_, from, _, to) =
                    shown(compose(&figure(head), 16.0 / 9.0, page(aspect)), head);

                assert!(to <= SHELVES + 1e-3, "{aspect} {top}: {from} to {to}");
                if top > 0.0 {
                    assert!(from >= 0.05, "{aspect} {top}: {from} to {to}");
                }
            }
        }
    }

    #[test]
    fn a_head_behind_the_menu_moves_aside() {
        let near = head(0.2, 0.3, 0.13, 0.2);
        let far = head(0.7, 0.3, 0.13, 0.2);
        let moved = compose(&figure(near), 16.0 / 9.0, page(2.7));
        let calm = compose(&figure(far), 16.0 / 9.0, page(2.7));

        assert!(moved.width < calm.width, "{moved:?} {calm:?}");
        assert_eq!(calm.width, 1.0);

        let open = Surface {
            menu: 0.0,
            ..page(2.7)
        };

        assert_eq!(compose(&figure(near), 16.0 / 9.0, open).width, 1.0);
    }

    #[test]
    fn a_backdrop_without_a_subject_fills_the_surface_from_its_top() {
        let at = compose(&Subject::default(), 16.0 / 9.0, page(2.7));

        assert_eq!((at.x, at.width), (0.0, 1.0));
        assert!((at.y / (1.0 - at.height) - 0.06).abs() < 1e-3, "{at:?}");
    }
}
