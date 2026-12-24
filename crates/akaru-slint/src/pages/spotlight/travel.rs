#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Card,
    Cover(usize),
    Row(usize),
    Tool(usize),
}

#[derive(Default)]
pub struct Lines {
    lines: Vec<Vec<Spot>>,
    rows: usize,
}

impl Lines {
    pub fn card(&mut self) {
        self.line(std::iter::once(Spot::Card));
    }

    pub fn covers(&mut self, count: usize) {
        self.line((0..count).map(Spot::Cover));
    }

    pub fn rows(&mut self, count: usize, across: usize) {
        let end = self.rows + count;

        for start in (self.rows..end).step_by(across.max(1)) {
            self.line((start..end.min(start + across.max(1))).map(Spot::Row));
        }
        self.rows = end;
    }

    pub fn tools(&mut self, count: usize) {
        self.line((0..count).map(Spot::Tool));
    }

    fn line(&mut self, spots: impl Iterator<Item = Spot>) {
        let line = spots.collect::<Vec<_>>();

        if !line.is_empty() {
            self.lines.push(line);
        }
    }

    pub fn step(&self, from: Spot, way: Way) -> Option<Spot> {
        let place = self.lines.iter().enumerate().find_map(|(index, line)| {
            let place = line.iter().position(|spot| *spot == from)?;

            Some((index, place))
        });
        let Some((line, place)) = place else {
            return self.lines.first()?.first().copied();
        };
        let across = |next: usize| {
            let from = self.lines[line].len();
            let to = self.lines[next].len();

            let place = if from == to { place } else { place * to / from };

            (next, place.min(to - 1))
        };

        let (line, place) = match way {
            Way::Left => (line, place.saturating_sub(1)),
            Way::Right => (line, (place + 1).min(self.lines[line].len() - 1)),
            Way::Up if line > 0 => across(line - 1),
            Way::Down if line + 1 < self.lines.len() => across(line + 1),
            Way::Up | Way::Down => (line, place),
        };

        Some(self.lines[line][place])
    }
}

#[cfg(test)]
mod tests {
    use super::{Lines, Spot, Way};

    #[test]
    fn arrows_walk_covers_rows_and_tools_as_they_stand_on_screen() {
        let mut lines = Lines::default();

        lines.covers(6);
        lines.rows(4, 2);
        lines.rows(1, 1);
        lines.tools(3);

        for (from, way, to) in [
            (Spot::Cover(0), Way::Right, Spot::Cover(1)),
            (Spot::Cover(5), Way::Right, Spot::Cover(5)),
            (Spot::Cover(0), Way::Left, Spot::Cover(0)),
            (Spot::Cover(1), Way::Down, Spot::Row(0)),
            (Spot::Cover(4), Way::Down, Spot::Row(1)),
            (Spot::Row(1), Way::Down, Spot::Row(3)),
            (Spot::Row(3), Way::Down, Spot::Row(4)),
            (Spot::Row(4), Way::Down, Spot::Tool(0)),
            (Spot::Tool(2), Way::Down, Spot::Tool(2)),
            (Spot::Tool(1), Way::Right, Spot::Tool(2)),
            (Spot::Tool(2), Way::Up, Spot::Row(4)),
            (Spot::Row(1), Way::Up, Spot::Cover(3)),
            (Spot::Cover(3), Way::Up, Spot::Cover(3)),
        ] {
            assert_eq!(lines.step(from, way), Some(to), "{from:?} {way:?}");
        }
    }

    #[test]
    fn a_card_stands_above_its_rows_and_tools() {
        let mut lines = Lines::default();

        lines.card();
        lines.rows(2, 1);
        lines.tools(2);

        for (from, way, to) in [
            (Spot::Card, Way::Up, Spot::Card),
            (Spot::Card, Way::Down, Spot::Row(0)),
            (Spot::Row(1), Way::Down, Spot::Tool(0)),
            (Spot::Row(0), Way::Up, Spot::Card),
        ] {
            assert_eq!(lines.step(from, way), Some(to), "{from:?} {way:?}");
        }
    }

    #[test]
    fn a_spot_that_is_gone_starts_at_the_first_one() {
        let mut lines = Lines::default();

        assert_eq!(lines.step(Spot::Cover(0), Way::Down), None);

        lines.rows(2, 2);

        assert_eq!(lines.step(Spot::Cover(0), Way::Down), Some(Spot::Row(0)));
    }
}
