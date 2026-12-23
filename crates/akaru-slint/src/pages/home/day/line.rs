const DAY: i32 = 24 * 60;
const DOT: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    pub(crate) width: f32,
    pub(crate) card: f32,
    pub(crate) gap: f32,
    pub(crate) least_gap: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub(crate) stops: Vec<f32>,
    pub(crate) width: f32,
    pub(crate) step: f32,
    anchors: Vec<(i32, f32)>,
}

impl Room {
    fn columns(&self) -> usize {
        ((self.width + self.least_gap) / (self.card + self.least_gap))
            .floor()
            .max(1.0) as usize
    }

    fn gap_between(&self, covers: usize) -> f32 {
        let beside = covers.min(self.columns());

        if beside < 2 {
            return self.gap;
        }

        let widest = (self.width - beside as f32 * self.card) / (beside - 1) as f32;
        let gap = if covers > beside {
            widest
        } else {
            widest.min(self.gap)
        };

        gap.floor().max(self.least_gap)
    }
}

impl Line {
    pub(crate) fn new(minutes: &[i32], room: Room) -> Self {
        let gap = room.gap_between(minutes.len());
        let step = room.card + gap;
        let width = room.width.max(minutes.len() as f32 * step - gap);
        let mut stops = Vec::with_capacity(minutes.len());
        let mut free = 0.0_f32;

        for minute in minutes {
            let at = (*minute as f32 / DAY as f32 * width).round().max(free);

            stops.push(at);
            free = at + step;
        }

        let mut limit = width - room.card;

        for stop in stops.iter_mut().rev() {
            *stop = stop.min(limit).max(0.0);
            limit = *stop - step;
        }

        let anchors = [(0, 0.0)]
            .into_iter()
            .chain(
                minutes
                    .iter()
                    .copied()
                    .zip(stops.iter().map(|stop| stop + DOT)),
            )
            .chain([(DAY, width)])
            .collect();

        Self {
            stops,
            width,
            step,
            anchors,
        }
    }

    pub(crate) fn at(&self, minute: i32) -> f32 {
        let after = self.anchors.partition_point(|(at, _)| *at <= minute);

        let Some(&(from, start)) = after
            .checked_sub(1)
            .and_then(|index| self.anchors.get(index))
        else {
            return 0.0;
        };
        let Some(&(to, end)) = self.anchors.get(after) else {
            return self.width;
        };

        (start + (end - start) * (minute - from) as f32 / (to - from) as f32).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: f32 = 88.0;
    const LEAST_GAP: f32 = 10.0;

    fn line(minutes: &[i32], width: f32) -> Line {
        Line::new(
            minutes,
            Room {
                width,
                card: CARD,
                gap: 18.0,
                least_gap: LEAST_GAP,
            },
        )
    }

    fn keeps_apart(day: &Line) -> bool {
        day.stops
            .windows(2)
            .all(|pair| pair[1] - pair[0] >= CARD + LEAST_GAP)
    }

    #[test]
    fn a_lone_release_stands_at_its_own_time() {
        let day = line(&[12 * 60], 1200.0);

        assert_eq!(day.stops, [600.0]);
        assert_eq!(day.width, 1200.0);
        assert_eq!(day.at(12 * 60), 604.0);
    }

    #[test]
    fn close_releases_move_apart_and_end_inside() {
        let day = line(&[90, 540, 870, 960, 1050, 1380], 588.0);

        assert!(keeps_apart(&day));
        assert_eq!(day.width, 588.0);
        assert!(day.stops[0] >= 0.0);
        assert!(day.stops[5] + CARD <= 588.0);
    }

    #[test]
    fn two_releases_of_one_minute_stand_beside_each_other() {
        let day = line(&[20 * 60, 20 * 60], 1200.0);

        assert_eq!(day.stops, [1000.0, 1000.0 + CARD + 18.0]);
        assert!(keeps_apart(&day));
        assert!(day.at(20 * 60) > day.stops[1]);
    }

    #[test]
    fn a_release_at_the_edge_of_the_day_stays_inside() {
        let day = line(&[0, 23 * 60 + 59], 600.0);

        assert_eq!(day.stops, [0.0, 600.0 - CARD]);
    }

    #[test]
    fn a_full_day_shows_whole_covers_and_scrolls() {
        let minutes = (0..12).map(|hour| 720 + hour * 60).collect::<Vec<_>>();

        for width in [588.0, 640.0, 850.0, 1100.0] {
            let day = line(&minutes, width);
            let seen = ((width + LEAST_GAP) / (CARD + LEAST_GAP)).floor();
            let shown_until = seen * day.step - (day.step - CARD);

            assert!(keeps_apart(&day));
            assert!(shown_until <= width);
            assert!(seen >= 12.0 || width < seen * day.step);
            assert_eq!(day.stops[11] + CARD, day.width);
        }
    }

    #[test]
    fn now_moves_forward_and_sits_between_its_neighbours() {
        let day = line(&[14 * 60, 14 * 60, 15 * 60], 700.0);
        let places = (0..=DAY).map(|minute| day.at(minute)).collect::<Vec<_>>();

        assert!(places.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(day.at(14 * 60 + 30) > day.stops[1]);
        assert!(day.at(14 * 60 + 30) < day.stops[2] + DOT);
        assert_eq!(day.at(0), 0.0);
        assert_eq!(day.at(DAY), 700.0);
    }

    #[test]
    fn an_empty_day_is_a_plain_line() {
        let day = line(&[], 800.0);

        assert!(day.stops.is_empty());
        assert_eq!(day.width, 800.0);
        assert_eq!(day.at(12 * 60), 400.0);
    }
}
