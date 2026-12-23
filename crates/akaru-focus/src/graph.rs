use std::{iter::StepBy, num::NonZeroUsize, ops::Range};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SectionId(pub u32);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowId(pub u64);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemKey(pub u64);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub key: ItemKey,
    pub rect: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Horizontal,
    Vertical,
    Grid { columns: NonZeroUsize },
    Lanes { lanes: NonZeroUsize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: RowId,
    pub flow: Flow,
    pub items: Vec<Item>,
    pub beside: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Boundary {
    #[default]
    Propagate,
    Hold,
    Section(SectionId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: SectionId,
    pub rows: Vec<Row>,
    boundaries: [Boundary; 4],
    back: Option<SectionId>,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    pub const fn axis(self) -> Axis {
        match self {
            Self::Up | Self::Down => Axis::Vertical,
            Self::Left | Self::Right => Axis::Horizontal,
        }
    }

    pub const fn is_forward(self) -> bool {
        matches!(self, Self::Down | Self::Right)
    }

    const fn index(self) -> usize {
        match self {
            Self::Up => 0,
            Self::Down => 1,
            Self::Left => 2,
            Self::Right => 3,
        }
    }
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Horizontal => self.x + self.width / 2.0,
            Axis::Vertical => self.y + self.height / 2.0,
        }
    }
}

impl Item {
    pub const fn new(key: ItemKey) -> Self {
        Self { key, rect: None }
    }

    pub const fn at(key: ItemKey, rect: Rect) -> Self {
        Self {
            key,
            rect: Some(rect),
        }
    }
}

impl Row {
    pub fn new(id: RowId, flow: Flow, items: impl IntoIterator<Item = Item>) -> Self {
        Self {
            id,
            flow,
            items: items.into_iter().collect(),
            beside: false,
        }
    }

    #[must_use]
    pub const fn beside_previous(mut self) -> Self {
        self.beside = true;
        self
    }

    pub fn position(&self, key: ItemKey) -> Option<usize> {
        self.items.iter().position(|item| item.key == key)
    }

    pub(crate) fn columns(&self) -> usize {
        match self.flow {
            Flow::Horizontal => self.items.len().max(1),
            Flow::Vertical => 1,
            Flow::Grid { columns } => columns.get(),
            Flow::Lanes { lanes } => self.items.len().div_ceil(lanes.get()).max(1),
        }
    }

    pub(crate) fn column_of(&self, index: usize) -> usize {
        match self.flow {
            Flow::Lanes { lanes } => index / lanes.get(),
            _ => index % self.columns(),
        }
    }

    pub(crate) fn step(&self, index: usize, direction: Direction) -> Option<usize> {
        let last = self.items.len().checked_sub(1)?;

        if let Flow::Lanes { lanes } = self.flow {
            return step_in_lanes(index, last, lanes.get(), direction);
        }

        let columns = self.columns();
        let column = index % columns;

        match (self.flow, direction) {
            (Flow::Horizontal, Direction::Up | Direction::Down)
            | (Flow::Vertical, Direction::Left | Direction::Right) => None,
            (_, Direction::Left) => (column > 0).then(|| index - 1),
            (_, Direction::Right) => (column + 1 < columns && index < last).then_some(index + 1),
            (_, Direction::Up) => index.checked_sub(columns),
            (_, Direction::Down) => {
                let line_start = (index / columns + 1) * columns;

                (line_start <= last).then(|| (index + columns).min(last))
            }
        }
    }

    pub(crate) fn entry_line(&self, direction: Direction) -> StepBy<Range<usize>> {
        let length = self.items.len();

        if let Flow::Lanes { lanes } = self.flow {
            let lane = match direction {
                Direction::Up => lanes.get().min(length).saturating_sub(1),
                _ => 0,
            };

            return (lane..length).step_by(lanes.get());
        }

        let columns = self.columns();

        match (self.flow, direction) {
            (Flow::Vertical, Direction::Up) => length.saturating_sub(1)..length,
            (Flow::Vertical, Direction::Down) => 0..length.min(1),
            (Flow::Grid { .. }, Direction::Up) => {
                let last_line = length.saturating_sub(1) / columns * columns;

                last_line..length
            }
            (Flow::Grid { .. }, Direction::Down) => 0..length.min(columns),
            _ => 0..length,
        }
        .step_by(1)
    }
}

fn step_in_lanes(index: usize, last: usize, lanes: usize, direction: Direction) -> Option<usize> {
    let lane = index % lanes;

    match direction {
        Direction::Up => (lane > 0).then(|| index - 1),
        Direction::Down => (lane + 1 < lanes && index < last).then_some(index + 1),
        Direction::Left => index.checked_sub(lanes),
        Direction::Right => {
            let next_column = (index / lanes + 1) * lanes;

            (next_column <= last).then(|| (index + lanes).min(last))
        }
    }
}

impl Section {
    pub fn new(id: SectionId) -> Self {
        Self {
            id,
            rows: Vec::new(),
            boundaries: [Boundary::Propagate; 4],
            back: None,
        }
    }

    #[must_use]
    pub fn with_row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    #[must_use]
    pub fn with_rows(mut self, rows: impl IntoIterator<Item = Row>) -> Self {
        self.rows.extend(rows);
        self
    }

    #[must_use]
    pub const fn on_boundary(mut self, direction: Direction, boundary: Boundary) -> Self {
        self.boundaries[direction.index()] = boundary;
        self
    }

    #[must_use]
    pub const fn on_back(mut self, section: SectionId) -> Self {
        self.back = Some(section);
        self
    }

    pub const fn boundary(&self, direction: Direction) -> Boundary {
        self.boundaries[direction.index()]
    }

    pub const fn back(&self) -> Option<SectionId> {
        self.back
    }

    pub fn row(&self, id: RowId) -> Option<&Row> {
        self.rows.iter().find(|row| row.id == id)
    }

    pub(crate) fn band(&self, index: usize) -> Range<usize> {
        let start = (0..=index)
            .rev()
            .find(|&row| !self.rows[row].beside)
            .unwrap_or_default();
        let length = self.rows[start + 1..]
            .iter()
            .take_while(|row| row.beside)
            .count();

        start..start + 1 + length
    }

    pub(crate) fn row_position(&self, id: RowId) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(length: u64, columns: usize) -> Row {
        Row::new(
            RowId(1),
            Flow::Grid {
                columns: NonZeroUsize::new(columns).unwrap(),
            },
            (0..length).map(|key| Item::new(ItemKey(key))),
        )
    }

    #[test]
    fn grid_steps_keep_the_column_and_clamp_into_a_short_last_line() {
        let row = grid(7, 3);

        assert_eq!(row.step(1, Direction::Down), Some(4));
        assert_eq!(row.step(5, Direction::Down), Some(6));
        assert_eq!(row.step(6, Direction::Down), None);
        assert_eq!(row.step(4, Direction::Up), Some(1));
        assert_eq!(row.step(1, Direction::Up), None);
        assert_eq!(row.step(2, Direction::Right), None);
        assert_eq!(row.step(3, Direction::Left), None);
        assert_eq!(row.step(6, Direction::Right), None);
    }

    #[test]
    fn grid_entry_lines_face_the_direction_of_travel() {
        let row = grid(7, 3);

        assert!(row.entry_line(Direction::Down).eq(0..3));
        assert!(row.entry_line(Direction::Up).eq(6..7));
        assert!(grid(6, 3).entry_line(Direction::Up).eq(3..6));
    }

    #[test]
    fn column_lists_read_downwards_and_turn_sideways() {
        let row = Row::new(
            RowId(1),
            Flow::Lanes {
                lanes: NonZeroUsize::new(3).unwrap(),
            },
            (0..7).map(|key| Item::new(ItemKey(key))),
        );

        assert_eq!(row.step(0, Direction::Down), Some(1));
        assert_eq!(row.step(2, Direction::Down), None);
        assert_eq!(row.step(3, Direction::Up), None);
        assert_eq!(row.step(1, Direction::Right), Some(4));
        assert_eq!(row.step(5, Direction::Right), Some(6));
        assert_eq!(row.step(6, Direction::Right), None);
        assert_eq!(row.step(6, Direction::Left), Some(3));
        assert_eq!(row.step(1, Direction::Left), None);
        assert_eq!(row.step(6, Direction::Down), None);

        assert!(row.entry_line(Direction::Down).eq([0, 3, 6]));
        assert!(row.entry_line(Direction::Up).eq([2, 5]));
        assert_eq!(row.column_of(4), 1);
    }

    #[test]
    fn horizontal_rows_leave_on_the_vertical_axis() {
        let row = Row::new(
            RowId(1),
            Flow::Horizontal,
            (0..4).map(|key| Item::new(ItemKey(key))),
        );

        assert_eq!(row.step(0, Direction::Right), Some(1));
        assert_eq!(row.step(3, Direction::Right), None);
        assert_eq!(row.step(0, Direction::Left), None);
        assert_eq!(row.step(2, Direction::Down), None);
    }
}
