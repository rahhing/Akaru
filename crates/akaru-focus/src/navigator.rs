use std::collections::HashMap;

use crate::graph::{Axis, Boundary, Direction, ItemKey, Rect, RowId, Section, SectionId};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Focus {
    pub section: SectionId,
    pub row: RowId,
    pub item: ItemKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub section: SectionId,
    pub row: Option<RowId>,
    pub item: Option<ItemKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Moved(Focus),
    Held,
    Unhandled,
}

#[derive(Debug, Default)]
pub struct Navigator {
    sections: Vec<Section>,
    cursor: Option<Cursor>,
    row_memory: HashMap<(SectionId, RowId), ItemKey>,
    section_memory: HashMap<SectionId, RowId>,
    band_memory: HashMap<(SectionId, RowId), RowId>,
    preference: Option<Target>,
    user_moved: bool,
}

#[derive(Clone, Copy, Debug)]
struct Cursor {
    focus: Focus,
    row_index: usize,
    item_index: usize,
}

#[derive(Clone, Copy, Debug)]
struct Origin {
    rect: Option<Rect>,
    column: usize,
}

struct Resolved {
    section_index: usize,
    row_index: usize,
    item_index: usize,
    exact: bool,
}

impl Target {
    pub const fn section(section: SectionId) -> Self {
        Self {
            section,
            row: None,
            item: None,
        }
    }

    pub const fn row(section: SectionId, row: RowId) -> Self {
        Self {
            section,
            row: Some(row),
            item: None,
        }
    }

    pub const fn item(section: SectionId, row: RowId, item: ItemKey) -> Self {
        Self {
            section,
            row: Some(row),
            item: Some(item),
        }
    }
}

impl Navigator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn focus(&self) -> Option<Focus> {
        self.cursor.map(|cursor| cursor.focus)
    }

    pub fn focus_index(&self) -> Option<usize> {
        self.cursor.map(|cursor| cursor.item_index)
    }

    pub fn section(&self, id: SectionId) -> Option<&Section> {
        self.sections.iter().find(|section| section.id == id)
    }

    pub fn remembered(&self, section: SectionId, row: RowId) -> Option<ItemKey> {
        self.row_memory.get(&(section, row)).copied()
    }

    pub fn remember(&mut self, target: Target) -> bool {
        let (Some(row), Some(found)) = (target.row, self.resolve(target)) else {
            return false;
        };
        let item = self.sections[found.section_index].rows[found.row_index].items[found.item_index];

        self.row_memory.insert((target.section, row), item.key);
        true
    }

    pub fn set_section(&mut self, section: Section) -> bool {
        let previous = self.focus();
        let id = section.id;

        self.row_memory
            .retain(|&(owner, row), _| owner != id || section.row(row).is_some());
        self.section_memory
            .retain(|&owner, row| owner != id || section.row(*row).is_some());
        self.band_memory
            .retain(|&(owner, _), row| owner != id || section.row(*row).is_some());

        match self.section_index(id) {
            Some(index) => self.sections[index] = section,
            None => self.sections.push(section),
        }

        if let Some(cursor) = self.cursor.filter(|cursor| cursor.focus.section == id) {
            self.reconcile(cursor);
        }

        self.apply_preference();

        previous != self.focus()
    }

    pub fn remove_section(&mut self, id: SectionId) -> bool {
        let Some(index) = self.section_index(id) else {
            return false;
        };

        self.sections.remove(index);
        self.row_memory.retain(|&(owner, _), _| owner != id);
        self.band_memory.retain(|&(owner, _), _| owner != id);
        self.section_memory.remove(&id);

        let focused_here = self.focus().is_some_and(|focus| focus.section == id);

        if focused_here {
            self.cursor = None;
        }

        focused_here
    }

    pub fn set_rects(
        &mut self,
        section: SectionId,
        row: RowId,
        rects: impl IntoIterator<Item = (ItemKey, Rect)>,
    ) {
        let rects: HashMap<ItemKey, Rect> = rects.into_iter().collect();
        let Some(row) = self
            .sections
            .iter_mut()
            .find(|candidate| candidate.id == section)
            .and_then(|section| {
                section
                    .rows
                    .iter_mut()
                    .find(|candidate| candidate.id == row)
            })
        else {
            return;
        };

        for item in &mut row.items {
            item.rect = rects.get(&item.key).copied();
        }
    }

    pub fn focus_on(&mut self, target: Target) -> Option<Focus> {
        let resolved = self.resolve(target)?;

        self.user_moved = true;
        self.preference = None;
        self.place(
            resolved.section_index,
            resolved.row_index,
            resolved.item_index,
        );

        self.focus()
    }

    pub fn begin(&mut self, section: SectionId) -> bool {
        self.cursor.is_none() && self.focus_on(Target::section(section)).is_some()
    }

    pub fn prefer(&mut self, target: Target) -> bool {
        if self.user_moved {
            return false;
        }

        let previous = self.focus();

        self.preference = Some(target);
        self.apply_preference();

        previous != self.focus()
    }

    pub fn navigate(&mut self, direction: Direction) -> Outcome {
        let Some(cursor) = self.cursor else {
            return Outcome::Unhandled;
        };
        let Some(section_index) = self.section_index(cursor.focus.section) else {
            return Outcome::Unhandled;
        };
        let section = &self.sections[section_index];

        let row = &section.rows[cursor.row_index];
        let origin = Origin {
            rect: row.items[cursor.item_index].rect,
            column: row.column_of(cursor.item_index),
        };

        if let Some(next) = row.step(cursor.item_index, direction) {
            return self.user_move(section_index, cursor.row_index, next);
        }

        if direction.axis() == Axis::Vertical
            && let Some(row_index) = self.next_filled_row(section, cursor.row_index, direction)
        {
            let item_index = self.entry_item(section, row_index, direction, Some(origin));

            return self.user_move(section_index, row_index, item_index);
        }

        if direction.axis() == Axis::Horizontal
            && let Some(row_index) = filled_neighbour(section, cursor.row_index, direction)
        {
            let entered = &section.rows[row_index];
            let facing = if direction.is_forward() {
                0
            } else {
                entered.items.len() - 1
            };

            let item_index = self
                .remembered(section.id, entered.id)
                .and_then(|key| entered.position(key))
                .unwrap_or(facing);

            return self.user_move(section_index, row_index, item_index);
        }

        self.cross(section.boundary(direction), direction, origin)
    }

    pub fn leave(&mut self, direction: Direction) -> Outcome {
        let Some(cursor) = self.cursor else {
            return Outcome::Unhandled;
        };
        let Some(section) = self.section(cursor.focus.section) else {
            return Outcome::Unhandled;
        };

        let row = &section.rows[cursor.row_index];
        let origin = Origin {
            rect: row.items[cursor.item_index].rect,
            column: row.column_of(cursor.item_index),
        };

        self.cross(section.boundary(direction), direction, origin)
    }

    fn cross(&mut self, boundary: Boundary, direction: Direction, origin: Origin) -> Outcome {
        match boundary {
            Boundary::Propagate => Outcome::Unhandled,
            Boundary::Hold => Outcome::Held,
            Boundary::Section(target) => self.enter_section(target, direction, Some(origin)),
        }
    }

    pub fn back(&mut self) -> Outcome {
        let Some(target) = self
            .focus()
            .and_then(|focus| self.section(focus.section))
            .and_then(Section::back)
        else {
            return Outcome::Unhandled;
        };

        match self.enter_section(target, Direction::Left, None) {
            Outcome::Held => Outcome::Unhandled,
            outcome => outcome,
        }
    }

    fn enter_section(
        &mut self,
        target: SectionId,
        direction: Direction,
        origin: Option<Origin>,
    ) -> Outcome {
        let Some(section_index) = self.section_index(target) else {
            return Outcome::Held;
        };
        let section = &self.sections[section_index];
        let remembered = self
            .section_memory
            .get(&target)
            .and_then(|row| section.row_position(*row))
            .filter(|&index| !section.rows[index].items.is_empty());
        let first_filled = || {
            let mut rows = section.rows.iter().enumerate();

            match direction {
                Direction::Up => rows.rev().find(|(_, row)| !row.items.is_empty()),
                _ => rows.find(|(_, row)| !row.items.is_empty()),
            }
            .map(|(index, _)| index)
        };

        let Some(row_index) = remembered.or_else(first_filled) else {
            return Outcome::Held;
        };
        let item_index = self.entry_item(section, row_index, direction, origin);

        self.user_move(section_index, row_index, item_index)
    }

    fn next_filled_row(
        &self,
        section: &Section,
        from: usize,
        direction: Direction,
    ) -> Option<usize> {
        let filled = |index: &usize| !section.rows[*index].items.is_empty();
        let band = section.band(from);

        let nearest = if direction.is_forward() {
            (band.end..section.rows.len()).find(filled)
        } else {
            (0..band.start).rev().find(filled)
        }?;
        let mut entered = section.band(nearest);

        let visited = self
            .band_memory
            .get(&(section.id, section.rows[entered.start].id))
            .and_then(|row| section.row_position(*row))
            .filter(|row| entered.contains(row) && filled(row));

        visited.or_else(|| entered.find(filled))
    }

    fn entry_item(
        &self,
        section: &Section,
        row_index: usize,
        direction: Direction,
        origin: Option<Origin>,
    ) -> usize {
        let row = &section.rows[row_index];

        if let Some(index) = self
            .remembered(section.id, row.id)
            .and_then(|key| row.position(key))
        {
            return index;
        }

        let line = row.entry_line(direction);
        let across = match direction.axis() {
            Axis::Vertical => Axis::Horizontal,
            Axis::Horizontal => Axis::Vertical,
        };

        let nearest = origin.and_then(|origin| origin.rect).and_then(|from| {
            let wanted = from.center(across);

            line.clone()
                .filter_map(|index| row.items[index].rect.map(|rect| (index, rect)))
                .min_by(|(_, a), (_, b)| {
                    (a.center(across) - wanted)
                        .abs()
                        .total_cmp(&(b.center(across) - wanted).abs())
                })
                .map(|(index, _)| index)
        });

        nearest.unwrap_or_else(|| {
            let column = origin.map_or(0, |origin| origin.column);

            {
                let last = line.len().saturating_sub(1);

                line.clone().nth(column.min(last)).unwrap_or_default()
            }
        })
    }

    fn user_move(&mut self, section_index: usize, row_index: usize, item_index: usize) -> Outcome {
        self.user_moved = true;
        self.preference = None;
        self.place(section_index, row_index, item_index);

        self.focus().map_or(Outcome::Held, Outcome::Moved)
    }

    fn place(&mut self, section_index: usize, row_index: usize, item_index: usize) {
        let section = &self.sections[section_index];
        let row = &section.rows[row_index];

        let focus = Focus {
            section: section.id,
            row: row.id,
            item: row.items[item_index].key,
        };

        self.row_memory
            .insert((focus.section, focus.row), focus.item);
        self.section_memory.insert(focus.section, focus.row);
        self.band_memory.insert(
            (
                focus.section,
                section.rows[section.band(row_index).start].id,
            ),
            focus.row,
        );
        self.cursor = Some(Cursor {
            focus,
            row_index,
            item_index,
        });
    }

    fn reconcile(&mut self, cursor: Cursor) {
        let Some(section_index) = self.section_index(cursor.focus.section) else {
            self.cursor = None;
            return;
        };
        let section = &self.sections[section_index];

        if let Some(row_index) = section.row_position(cursor.focus.row) {
            let row = &section.rows[row_index];

            if let Some(item_index) = row.position(cursor.focus.item) {
                self.place(section_index, row_index, item_index);
                return;
            }

            if !row.items.is_empty() {
                self.place(
                    section_index,
                    row_index,
                    cursor.item_index.min(row.items.len() - 1),
                );
                return;
            }
        }

        let start = cursor.row_index.min(section.rows.len().saturating_sub(1));
        let replacement = (start..section.rows.len())
            .chain((0..start).rev())
            .find(|&index| !section.rows[index].items.is_empty());

        self.cursor = None;

        if let Some(row_index) = replacement {
            let origin = Origin {
                rect: None,
                column: cursor.item_index,
            };
            let item_index = self.entry_item(section, row_index, Direction::Down, Some(origin));

            self.place(section_index, row_index, item_index);
        }
    }

    fn apply_preference(&mut self) {
        let Some(target) = self.preference.filter(|_| !self.user_moved) else {
            return;
        };
        let Some(resolved) = self.resolve(target) else {
            return;
        };

        if resolved.exact {
            self.preference = None;
        }

        self.place(
            resolved.section_index,
            resolved.row_index,
            resolved.item_index,
        );
    }

    fn resolve(&self, target: Target) -> Option<Resolved> {
        let section_index = self.section_index(target.section)?;
        let section = &self.sections[section_index];
        let filled = |index: &usize| !section.rows[*index].items.is_empty();

        let row_index = match target.row {
            Some(row) => section.row_position(row).filter(filled)?,
            None => self
                .section_memory
                .get(&target.section)
                .and_then(|row| section.row_position(*row))
                .filter(filled)
                .or_else(|| (0..section.rows.len()).find(filled))?,
        };
        let row = &section.rows[row_index];
        let fallback = || {
            self.remembered(section.id, row.id)
                .and_then(|key| row.position(key))
                .unwrap_or(0)
        };

        let (item_index, exact) = match target.item {
            Some(key) => row
                .position(key)
                .map_or_else(|| (fallback(), false), |index| (index, true)),
            None => (fallback(), true),
        };

        Some(Resolved {
            section_index,
            row_index,
            item_index,
            exact,
        })
    }

    fn section_index(&self, id: SectionId) -> Option<usize> {
        self.sections.iter().position(|section| section.id == id)
    }
}

fn filled_neighbour(section: &Section, from: usize, direction: Direction) -> Option<usize> {
    let band = section.band(from);
    let filled = |index: &usize| !section.rows[*index].items.is_empty();

    if direction.is_forward() {
        (from + 1..band.end).find(filled)
    } else {
        (band.start..from).rev().find(filled)
    }
}
