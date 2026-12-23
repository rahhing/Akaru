const DAY: i32 = 24 * 60;
const DOT: f32 = 4.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub(crate) stops: Vec<f32>,
    pub(crate) width: f32,
    anchors: Vec<(i32, f32)>,
}

impl Line {
    pub(crate) fn new(minutes: &[i32], width: f32, pitch: f32, gap: f32) -> Self {
        let card = pitch - gap;
        let needed = minutes.len() as f32 * pitch - gap;
        let width = width.max(needed);
        let mut stops = Vec::with_capacity(minutes.len());
        let mut free = 0.0_f32;

        for minute in minutes {
            let at = (*minute as f32 / DAY as f32 * width).round().max(free);

            stops.push(at);
            free = at + pitch;
        }

        let mut limit = width - card;

        for stop in stops.iter_mut().rev() {
            *stop = stop.min(limit).max(0.0);
            limit = *stop - pitch;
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

    const PITCH: f32 = 140.0;
    const GAP: f32 = 18.0;

    fn line(minutes: &[i32], width: f32) -> Line {
        Line::new(minutes, width, PITCH, GAP)
    }

    #[test]
    fn lone_releases_stand_at_their_own_time() {
        let day = line(&[6 * 60, 12 * 60], 1200.0);

        assert_eq!(day.stops, [300.0, 600.0]);
        assert_eq!(day.width, 1200.0);
        assert_eq!(day.at(12 * 60), 604.0);
    }

    #[test]
    fn close_releases_keep_their_distance_and_stay_inside() {
        let day = line(&[20 * 60, 20 * 60, 23 * 60 + 59], 600.0);

        assert!(day.stops.windows(2).all(|pair| pair[1] - pair[0] >= PITCH));
        assert_eq!(day.stops.last().copied(), Some(600.0 - (PITCH - GAP)));
        assert!(day.stops[0] >= 0.0);
    }

    #[test]
    fn a_full_day_grows_wider_instead_of_overlapping() {
        let minutes = (0..20).map(|hour| hour * 60).collect::<Vec<_>>();
        let day = line(&minutes, 900.0);

        assert_eq!(day.width, 20.0 * PITCH - GAP);
        assert!(
            day.stops
                .iter()
                .enumerate()
                .all(|(index, stop)| *stop == index as f32 * PITCH)
        );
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
