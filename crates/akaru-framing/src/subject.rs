use std::collections::VecDeque;

use crate::{
    network::{HEADS, Planes, THINGS, run},
    scan::Picture,
};

pub const COLUMNS: usize = 24;
pub const ROWS: usize = 16;

const LEVELS: [f32; 7] = [0.7, 0.78, 0.84, 0.89, 0.93, 0.96, 0.98];
const CERTAIN: f32 = 0.88;
const LEAST_PART: f32 = 0.08;
const SMALLEST: f32 = 0.0012;
const MOST_HEADS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    pub heads: Vec<Head>,
    mass: [u8; COLUMNS * ROWS],
}

impl Default for Subject {
    fn default() -> Self {
        Self {
            heads: Vec::new(),
            mass: [0; COLUMNS * ROWS],
        }
    }
}

impl Subject {
    pub fn new(heads: Vec<Head>, mass: impl Fn(f32, f32) -> f32) -> Self {
        let mut subject = Self {
            heads,
            ..Self::default()
        };

        for (place, cell) in subject.mass.iter_mut().enumerate() {
            let x = ((place % COLUMNS) as f32 + 0.5) / COLUMNS as f32;
            let y = ((place / COLUMNS) as f32 + 0.5) / ROWS as f32;

            *cell = (mass(x, y).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        subject
    }

    pub fn across(&self) -> [f32; COLUMNS] {
        let mut sums = [0.0; COLUMNS];

        for (place, cell) in self.mass.iter().enumerate() {
            sums[place % COLUMNS] += f32::from(*cell) / (255.0 * ROWS as f32);
        }
        sums
    }

    pub fn down(&self) -> [f32; ROWS] {
        let mut sums = [0.0; ROWS];

        for (place, cell) in self.mass.iter().enumerate() {
            sums[place / COLUMNS] += f32::from(*cell) / (255.0 * COLUMNS as f32);
        }
        sums
    }
}

pub fn analyze(picture: Picture<'_>) -> Subject {
    let answer = run(&picture.reduced());

    Subject {
        heads: heads(&answer),
        mass: mass(&answer),
    }
}

fn mass(answer: &Planes) -> [u8; COLUMNS * ROWS] {
    let plane = answer.plane(THINGS);
    let mut mass = [0; COLUMNS * ROWS];

    for (place, cell) in mass.iter_mut().enumerate() {
        let columns = share(place % COLUMNS, COLUMNS, answer.width);
        let rows = share(place / COLUMNS, ROWS, answer.height);
        let mut sum = 0.0;
        let mut count = 0.0;

        for row in rows {
            for column in columns.clone() {
                sum += plane[row * answer.width + column];
                count += 1.0;
            }
        }
        *cell = (sum / count * 255.0_f32).round() as u8;
    }
    mass
}

fn share(place: usize, places: usize, size: usize) -> std::ops::Range<usize> {
    let start = place * size / places;

    start..((place + 1) * size / places).max(start + 1)
}

struct Field<'a> {
    values: &'a [f32],
    width: usize,
    height: usize,
}

impl Field<'_> {
    fn near(&self, place: usize) -> impl Iterator<Item = usize> {
        let (x, y) = (place % self.width, place / self.width);

        [
            (x > 0).then(|| place - 1),
            (x + 1 < self.width).then(|| place + 1),
            (y > 0).then(|| place - self.width),
            (y + 1 < self.height).then(|| place + self.width),
        ]
        .into_iter()
        .flatten()
    }

    fn least(&self) -> f32 {
        SMALLEST * self.values.len() as f32
    }

    fn patches(&self, cells: &[usize], level: f32) -> Vec<Vec<usize>> {
        let mut free = vec![false; self.values.len()];
        let mut patches = Vec::new();

        for &cell in cells {
            free[cell] = self.values[cell] >= level;
        }
        for &cell in cells {
            if !std::mem::take(&mut free[cell]) {
                continue;
            }

            let mut patch = vec![cell];
            let mut next = 0;

            while let Some(&place) = patch.get(next) {
                for near in self.near(place) {
                    if std::mem::take(&mut free[near]) {
                        patch.push(near);
                    }
                }
                next += 1;
            }
            patches.push(patch);
        }
        patches
    }

    fn grown(&self, cells: &[usize], mut parts: Vec<Vec<usize>>) -> Vec<Vec<usize>> {
        let mut free = vec![false; self.values.len()];
        let mut queue = VecDeque::new();

        for &cell in cells {
            free[cell] = true;
        }
        for (part, cells) in parts.iter().enumerate() {
            for &cell in cells {
                free[cell] = false;
                queue.push_back((part, cell));
            }
        }
        while let Some((part, cell)) = queue.pop_front() {
            for near in self.near(cell) {
                if std::mem::take(&mut free[near]) {
                    parts[part].push(near);
                    queue.push_back((part, near));
                }
            }
        }
        parts
    }

    fn parted(&self, patch: Vec<usize>, levels: &[f32]) -> Vec<Vec<usize>> {
        let least = self.least().max(LEAST_PART * patch.len() as f32);

        for (at, &level) in levels.iter().enumerate() {
            let mut parts = self.patches(&patch, level);

            parts.retain(|part| part.len() as f32 >= least);
            if parts.len() > 1 {
                return self
                    .grown(&patch, parts)
                    .into_iter()
                    .flat_map(|part| self.parted(part, &levels[at + 1..]))
                    .collect();
            }
        }
        vec![patch]
    }

    fn head(&self, patch: &[usize]) -> Head {
        let (mut left, mut top, mut right, mut bottom) = (self.width, self.height, 0, 0);
        let mut sum = 0.0;
        let mut best = 0.0_f32;

        for &place in patch {
            let (x, y) = (place % self.width, place / self.width);

            left = left.min(x);
            right = right.max(x + 1);
            top = top.min(y);
            bottom = bottom.max(y + 1);
            sum += self.values[place];
            best = best.max(self.values[place]);
        }

        Head {
            x: left as f32 / self.width as f32,
            y: top as f32 / self.height as f32,
            width: (right - left) as f32 / self.width as f32,
            height: (bottom - top) as f32 / self.height as f32,
            weight: best * (sum / self.values.len() as f32).sqrt(),
        }
    }

    fn is_certain(&self, patch: &[usize]) -> bool {
        let values = patch.iter().map(|place| self.values[*place]);

        values.clone().sum::<f32>() >= self.least() && values.fold(0.0, f32::max) >= CERTAIN
    }
}

fn heads(answer: &Planes) -> Vec<Head> {
    let field = Field {
        values: answer.plane(HEADS),
        width: answer.width,
        height: answer.height,
    };
    let everywhere = (0..field.values.len()).collect::<Vec<_>>();

    let mut heads = field
        .patches(&everywhere, LEVELS[0])
        .into_iter()
        .filter(|patch| field.is_certain(patch))
        .flat_map(|patch| field.parted(patch, &LEVELS[1..]))
        .map(|patch| field.head(&patch))
        .collect::<Vec<_>>();

    heads.sort_by(|one, other| other.weight.total_cmp(&one.weight));
    heads.truncate(MOST_HEADS);
    heads
}

#[cfg(test)]
mod tests {
    use super::{HEADS, Subject, THINGS, heads, mass};
    use crate::network::Planes;

    #[test]
    fn a_head_is_one_patch_with_a_certain_cell() {
        let mut answer = Planes::new(2, 40, 20);

        let plane = answer.plane_mut(HEADS);

        for y in 2..10 {
            for x in 4..10 {
                plane[y * 40 + x] = 0.9;
            }
        }
        for y in 12..16 {
            for x in 30..34 {
                plane[y * 40 + x] = 0.75;
                plane[y * 40 + x - 12] = 0.75;
            }
        }
        plane[13 * 40 + 31] = 0.9;
        plane[19 * 40] = 0.9;

        let heads = heads(&answer);

        assert_eq!(heads.len(), 2);
        assert_eq!((heads[0].x, heads[0].y), (0.1, 0.1));
        assert_eq!((heads[0].width, heads[0].height), (0.15, 0.4));
        assert!(heads[0].weight > 1.5 * heads[1].weight);
    }

    #[test]
    fn heads_that_touch_are_told_apart() {
        let mut answer = Planes::new(2, 40, 20);

        let plane = answer.plane_mut(HEADS);

        for y in 4..12 {
            for x in 4..24 {
                plane[y * 40 + x] = 0.75;
            }
            for x in (5..12).chain(16..23) {
                plane[y * 40 + x] = 0.95;
            }
        }

        let mut heads = heads(&answer);

        heads.sort_by(|one, other| one.x.total_cmp(&other.x));

        assert_eq!(heads.len(), 2);
        assert_eq!((heads[0].x, heads[0].width), (0.1, 0.25));
        assert_eq!((heads[1].x, heads[1].width), (0.35, 0.25));
    }

    #[test]
    fn mass_adds_up_along_both_sides() {
        let mut answer = Planes::new(2, 48, 32);

        for value in &mut answer.plane_mut(THINGS)[..48 * 16] {
            *value = 1.0;
        }

        let subject = Subject {
            heads: Vec::new(),
            mass: mass(&answer),
        };

        assert!(subject.across().iter().all(|sum| (sum - 0.5).abs() < 0.01));
        assert!(
            subject.down()[..8]
                .iter()
                .all(|sum| (sum - 1.0).abs() < 0.01)
        );
        assert!(subject.down()[8..].iter().all(|sum| *sum == 0.0));
    }
}
