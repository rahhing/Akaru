use crate::graph::{Axis, Direction, Rect};

const ASIDE_COST: f32 = 2.0;
const SAME_EDGE: f32 = 2.0;

struct Span {
    start: f32,
    end: f32,
}

impl Span {
    fn of(rect: &Rect, axis: Axis) -> Self {
        let (start, length) = match axis {
            Axis::Horizontal => (rect.x, rect.width),
            Axis::Vertical => (rect.y, rect.height),
        };

        Self {
            start,
            end: start + length,
        }
    }

    fn gap(&self, other: &Self) -> f32 {
        (other.start - self.end)
            .max(self.start - other.end)
            .max(0.0)
    }
}

pub fn nearest(from: Rect, stops: &[Rect], direction: Direction) -> Option<usize> {
    let along = direction.axis();
    let across = match along {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    };

    let here = Span::of(&from, along);
    let lane = Span::of(&from, across);

    stops
        .iter()
        .enumerate()
        .filter_map(|(index, stop)| {
            let there = Span::of(stop, along);
            let ahead = if direction.is_forward() {
                there.start - here.end
            } else {
                here.start - there.end
            };
            let aside = lane.gap(&Span::of(stop, across));

            if ahead < -SAME_EDGE || (along == Axis::Horizontal && aside > 0.0) {
                return None;
            }

            let drift = (stop.center(across) - from.center(across)).abs();

            Some((index, ahead.max(0.0) + aside * ASIDE_COST, drift))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(index, ..)| index)
}

pub fn first(stops: &[Rect], direction: Direction) -> Option<usize> {
    let line = |rect: &Rect| match direction {
        Direction::Up => -(rect.y + rect.height),
        _ => rect.y,
    };

    (0..stops.len()).min_by(|&a, &b| {
        let (a, b) = (&stops[a], &stops[b]);

        let rows_apart = line(a) - line(b);

        if rows_apart.abs() > a.height.min(b.height) / 2.0 {
            rows_apart.total_cmp(&0.0)
        } else {
            a.x.total_cmp(&b.x)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOLBAR: [Rect; 5] = [
        Rect::new(0.0, 0.0, 200.0, 36.0),
        Rect::new(700.0, 0.0, 80.0, 36.0),
        Rect::new(800.0, 0.0, 36.0, 36.0),
        Rect::new(0.0, 60.0, 800.0, 40.0),
        Rect::new(760.0, 120.0, 40.0, 40.0),
    ];

    fn walk(from: usize, direction: Direction) -> Option<usize> {
        nearest(TOOLBAR[from], &TOOLBAR, direction)
    }

    #[test]
    fn sideways_moves_stay_on_the_same_line() {
        assert_eq!(walk(0, Direction::Right), Some(1));
        assert_eq!(walk(1, Direction::Right), Some(2));
        assert_eq!(walk(2, Direction::Right), None);
        assert_eq!(walk(2, Direction::Left), Some(1));
        assert_eq!(walk(4, Direction::Left), None);
    }

    #[test]
    fn vertical_moves_reach_controls_that_do_not_line_up() {
        assert_eq!(walk(0, Direction::Down), Some(3));
        assert_eq!(walk(3, Direction::Down), Some(4));
        assert_eq!(walk(4, Direction::Up), Some(3));
        assert_eq!(walk(4, Direction::Down), None);
    }

    #[test]
    fn entering_starts_at_the_corner_that_is_read_first() {
        assert_eq!(first(&TOOLBAR, Direction::Down), Some(0));
        assert_eq!(first(&TOOLBAR, Direction::Right), Some(0));
        assert_eq!(first(&TOOLBAR, Direction::Up), Some(4));
        assert_eq!(first(&[], Direction::Down), None);
    }
}
