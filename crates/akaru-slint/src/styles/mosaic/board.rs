pub(super) const GAP: f32 = 16.0;
pub(super) const PADDING: f32 = 24.0;
pub(super) const HEADING: f32 = 40.0;
pub(super) const CARD_GAP: f32 = 20.0;
const CAPTION: f32 = 26.0;
const FOOT: f32 = 16.0;
const CARD_RATIO: f32 = 1.45;
const CARD_WIDTH: f32 = 150.0;
const SMALLEST_CARD: f32 = 0.78;
const PLAIN_HEIGHT: f32 = 304.0;
const NOTE_HEIGHT: f32 = (PLAIN_HEIGHT - GAP) / 2.0;
const PHONE_WIDTH: f32 = 600.0;
const AGENDA_ROW: f32 = 64.0;
const COVER_RHYTHM: [usize; 4] = [7, 5, 4, 7];
const AROUND: f32 = 184.0;
const LOWEST_LEAD: f32 = 340.0;
const LOWEST_PHONE_LEAD: f32 = 160.0;
const HIGHEST_LEAD: f32 = 680.0;
const CARDS_BESIDE_LEAD: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    Resume,
    Feature { lead: bool },
    Picture,
    Covers,
    Agenda,
    Reading,
    Week,
    Music,
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wish {
    pub form: Form,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tile {
    pub form: Form,
    pub area: Area,
    pub cards: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Space {
    pub width: f32,
    pub viewport: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
enum Block {
    One(usize),
    Pair(usize, usize),
}

#[derive(Clone, Copy, Debug)]
enum Column {
    Whole(Block),
    Split(Block, Block),
}

struct Band {
    columns: Vec<(Column, f32, usize)>,
    height: f32,
    cost: f32,
    tall: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shelves {
    BesideLead,
    InOwnRow,
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

impl Space {
    fn lowest_lead(self) -> f32 {
        if self.width < PHONE_WIDTH {
            (self.viewport - AROUND)
                .floor()
                .clamp(LOWEST_PHONE_LEAD, LOWEST_LEAD)
        } else {
            LOWEST_LEAD
        }
    }
}

impl Band {
    fn stretches(&self) -> bool {
        self.tall && self.columns.iter().all(|(_, _, cards)| *cards == 0)
    }
}

impl Form {
    fn leads(self) -> bool {
        matches!(self, Self::Resume | Self::Feature { lead: true })
    }

    fn tiny(self) -> bool {
        matches!(self, Self::Week | Self::Music)
    }

    fn stacks(self) -> bool {
        self.tiny() || matches!(self, Self::Picture | Self::Note)
    }

    fn smallest(self) -> f32 {
        match self {
            Self::Resume | Self::Feature { lead: true } => 540.0,
            Self::Feature { lead: false } => 420.0,
            Self::Reading => 340.0,
            Self::Covers => 300.0,
            Self::Agenda => 296.0,
            Self::Picture | Self::Note => 256.0,
            Self::Week | Self::Music => 148.0,
        }
    }

    fn preferred(self, tall: bool) -> f32 {
        match self {
            Self::Resume | Self::Feature { lead: true } => 1012.0,
            Self::Feature { lead: false } => 640.0,
            Self::Reading => 456.0,
            Self::Covers => 900.0,
            Self::Agenda => 361.0,
            Self::Picture if tall => 361.0,
            Self::Picture => 520.0,
            Self::Note => 340.0,
            Self::Week | Self::Music => 172.0,
        }
    }
}

impl Tile {
    pub fn agenda_rows(&self) -> usize {
        ((self.area.height - PADDING - HEADING - FOOT + 8.0) / AGENDA_ROW)
            .floor()
            .max(1.0) as usize
    }

    pub fn spot(&self, index: usize) -> Area {
        match self.form {
            Form::Covers => {
                let pitch = (self.area.width - 2.0 * PADDING + CARD_GAP) / self.cards.max(1) as f32;
                let slot = index.min(self.cards.saturating_sub(1)) as f32;

                Area {
                    x: self.area.x + PADDING + slot * pitch,
                    width: pitch - CARD_GAP,
                    ..self.area
                }
            }
            Form::Agenda => {
                let rows = self.agenda_rows();
                let height = (self.area.height - PADDING - HEADING - FOOT) / rows as f32;
                let slot = index.min(rows - 1) as f32;

                Area {
                    y: self.area.y + PADDING + HEADING + slot * height,
                    height,
                    ..self.area
                }
            }
            _ => self.area,
        }
    }
}

pub(super) fn arrange(wishes: &[Wish], space: Space) -> Vec<Tile> {
    match roomy(wishes, space) {
        Some(chosen) => placed(wishes, chosen),
        None => arrange_waiting(wishes, space),
    }
}

pub(super) fn arrange_waiting(wishes: &[Wish], space: Space) -> Vec<Tile> {
    placed(wishes, bands(wishes, space, Shelves::BesideLead))
}

fn placed(wishes: &[Wish], chosen: Vec<(usize, Band)>) -> Vec<Tile> {
    let mut tiles = Vec::with_capacity(wishes.len());
    let mut top = 0.0;

    for (start, band) in chosen {
        let mut left = 0.0;

        for (column, width, cards) in band.columns {
            let area = Area {
                x: left,
                y: top,
                width,
                height: band.height,
            };

            place(column, area, cards, start, wishes, &mut tiles);
            left += width + GAP;
        }
        top += band.height + GAP;
    }

    tiles
}

fn roomy(wishes: &[Wish], space: Space) -> Option<Vec<(usize, Band)>> {
    let mut chosen = bands(wishes, space, Shelves::InOwnRow);

    let height = chosen
        .iter()
        .map(|(_, band)| band.height + GAP)
        .sum::<f32>();
    let excess = height - GAP - (space.viewport - AROUND);
    let lead = chosen
        .iter_mut()
        .map(|(_, band)| band)
        .find(|band| band.stretches() && band.height - excess >= space.lowest_lead());

    match lead {
        Some(lead) => {
            let highest = lead.height.max(HIGHEST_LEAD);

            lead.height = (lead.height - excess).floor().min(highest);
        }
        None if excess > 0.0 => return None,
        None => {}
    }
    Some(chosen)
}

fn bands(wishes: &[Wish], space: Space, shelves: Shelves) -> Vec<(usize, Band)> {
    let count = wishes.len();
    let ordinals = cover_ordinals(wishes);
    let mut best: Vec<Option<(f32, usize, Band)>> = (0..=count).map(|_| None).collect();

    best[count] = Some((
        0.0,
        count,
        Band {
            columns: Vec::new(),
            height: 0.0,
            cost: 0.0,
            tall: false,
        },
    ));
    for start in (0..count).rev() {
        for end in start + 1..=count {
            let Some(rest) = best[end].as_ref().map(|(cost, _, _)| *cost) else {
                continue;
            };
            let Some(band) = band(&wishes[start..end], &ordinals[start..end], space, shelves)
            else {
                continue;
            };

            let total = rest + band.cost;

            if best[start]
                .as_ref()
                .is_none_or(|(cost, _, _)| total < *cost)
            {
                best[start] = Some((total, end, band));
            }
        }
    }

    let mut chosen = Vec::new();
    let mut start = 0;

    while start < count {
        let Some((_, end, band)) = best[start].take() else {
            break;
        };

        chosen.push((start, band));
        start = end;
    }

    chosen
}

fn cover_ordinals(wishes: &[Wish]) -> Vec<usize> {
    let mut seen = 0;

    wishes
        .iter()
        .map(|wish| {
            let ordinal = seen;

            seen += usize::from(wish.form == Form::Covers);
            ordinal
        })
        .collect()
}

fn band(wishes: &[Wish], ordinals: &[usize], space: Space, shelves: Shelves) -> Option<Band> {
    let leads = wishes.iter().filter(|wish| wish.form.leads()).count();

    if leads > 1 {
        return None;
    }

    let columns = columns(wishes, leads == 1);
    let room = space.width - GAP * (columns.len() - 1) as f32;

    if leads == 1
        && shelves == Shelves::InOwnRow
        && wishes
            .iter()
            .any(|wish| wish.form == Form::Covers && wish.count > CARDS_BESIDE_LEAD)
    {
        return None;
    }
    if leads == 1 {
        tall_band(wishes, columns, room, space)
    } else {
        flat_band(wishes, ordinals, columns, room, space)
    }
}

fn tall_band(wishes: &[Wish], columns: Vec<Column>, room: f32, space: Space) -> Option<Band> {
    let height = ((space.viewport * 0.425 / 2.0).round() * 2.0).clamp(space.lowest_lead(), 560.0);
    let card = (height - PADDING - HEADING - CAPTION - FOOT) / CARD_RATIO;
    let alone = columns.len() == 1;
    let mut taken = 0.0;
    let mut cost = 0.0;
    let mut placed = Vec::with_capacity(columns.len());

    for column in &columns {
        let (width, cards) = if covers(*column, wishes) {
            let cards = CARDS_BESIDE_LEAD;

            (
                2.0 * PADDING - CARD_GAP + cards as f32 * (card + CARD_GAP),
                cards,
            )
        } else if leads(*column, wishes) {
            (0.0, 0)
        } else {
            cost += stretched(*column, wishes);
            (preferred(*column, wishes, true), 0)
        };

        taken += width.round();
        placed.push((*column, width.round(), cards));
    }

    let lead = room - taken;
    let wanted = 1012.0_f32.min(space.width * 0.6).max(540.0);

    if !alone && lead < Form::Resume.smallest() {
        return None;
    }
    for (column, width, _) in &mut placed {
        if leads(*column, wishes) {
            *width = lead;
        }
    }

    cost += ((lead - wanted) / wanted).powi(2) * 3.0;

    Some(Band {
        columns: placed,
        height,
        cost,
        tall: true,
    })
}

fn flat_band(
    wishes: &[Wish],
    ordinals: &[usize],
    columns: Vec<Column>,
    room: f32,
    space: Space,
) -> Option<Band> {
    let alone = columns.len() == 1;
    let plain: Vec<_> = columns
        .iter()
        .filter(|column| !covers(**column, wishes))
        .collect();
    let shelves: Vec<_> = columns
        .iter()
        .filter_map(|column| match column {
            Column::Whole(Block::One(index)) if covers(*column, wishes) => Some(*index),
            _ => None,
        })
        .collect();
    let wanted: f32 = plain
        .iter()
        .map(|column| preferred(**column, wishes, false))
        .sum();

    if shelves.is_empty() {
        let stretch = room / wanted;
        let fits = columns
            .iter()
            .all(|column| preferred(*column, wishes, false) * stretch >= smallest(*column, wishes));

        if !alone && !fits {
            return None;
        }

        let cost = (stretch - 1.0).powi(2)
            + columns
                .iter()
                .map(|column| lonely(*column, wishes))
                .sum::<f32>();
        let widths = columns
            .iter()
            .map(|column| (*column, preferred(*column, wishes, false) * stretch, 0))
            .collect();
        let only_a_note = matches!(wishes, [only] if only.form == Form::Note);
        let low = only_a_note && space.width < PHONE_WIDTH;

        return Some(Band {
            columns: whole_pixels(widths, room),
            height: if low { NOTE_HEIGHT } else { PLAIN_HEIGHT },
            cost,
            tall: false,
        });
    }

    let card = (CARD_WIDTH * space.scale).max(72.0);
    let inset = 2.0 * PADDING - CARD_GAP;
    let left = room - wanted - inset * shelves.len() as f32;

    let total = ((left / (card + CARD_GAP)).round().max(1.0) as usize).max(shelves.len());
    let width = left / total as f32 - CARD_GAP;

    if !alone && (width < card * SMALLEST_CARD || total < 2 * shelves.len()) {
        return None;
    }

    let hopes: Vec<_> = shelves
        .iter()
        .map(|index| {
            let rhythm = COVER_RHYTHM[ordinals[*index] % COVER_RHYTHM.len()];

            wishes[*index].count.clamp(3, rhythm)
        })
        .collect();
    let shares = share(total, &hopes);
    let mut next = shares.iter().copied();
    let mut cost = 0.0;
    let mut widths = Vec::with_capacity(columns.len());

    for column in &columns {
        if covers(*column, wishes) {
            let cards = next.next().unwrap_or(1);

            widths.push((*column, inset + cards as f32 * (width + CARD_GAP), cards));
        } else {
            cost += lonely(*column, wishes);
            widths.push((*column, preferred(*column, wishes, false), 0));
        }
    }
    for ((index, hope), cards) in shelves.iter().zip(&hopes).zip(&shares) {
        let empty = cards.saturating_sub(wishes[*index].count.max(3)) as f32 / *cards as f32;

        cost += ((*cards as f32 - *hope as f32) / *hope as f32).powi(2) * 0.6 + empty * empty * 3.0;
    }

    let height = (PADDING + HEADING + width.max(1.0) * CARD_RATIO + CAPTION + FOOT).ceil();

    Some(Band {
        columns: whole_pixels(widths, room),
        height,
        cost,
        tall: false,
    })
}

fn share(total: usize, hopes: &[usize]) -> Vec<usize> {
    let sum: usize = hopes.iter().sum();
    let mut shares = Vec::with_capacity(hopes.len());
    let mut left = total;
    let mut remaining = sum;

    for (index, hope) in hopes.iter().enumerate() {
        let after = hopes.len() - index - 1;
        let fair = (left as f32 * *hope as f32 / remaining as f32).round() as usize;

        let cards = fair.clamp(1, left.saturating_sub(after).max(1));

        shares.push(cards);
        left -= cards.min(left);
        remaining -= hope;
    }

    shares
}

fn whole_pixels(columns: Vec<(Column, f32, usize)>, room: f32) -> Vec<(Column, f32, usize)> {
    let last = columns.len() - 1;
    let mut left = room;

    columns
        .into_iter()
        .enumerate()
        .map(|(index, (column, width, cards))| {
            let width = if index == last { left } else { width.round() };

            left -= width;
            (column, width, cards)
        })
        .collect()
}

fn columns(wishes: &[Wish], tall: bool) -> Vec<Column> {
    let mut columns = Vec::new();
    let mut index = 0;

    while index < wishes.len() {
        let end = (index..wishes.len())
            .find(|&at| !wishes[at].form.stacks())
            .unwrap_or(wishes.len());

        if end == index {
            columns.push(Column::Whole(Block::One(index)));
            index += 1;
        } else {
            columns.extend(stacked(wishes, index..end, tall));
            index = end;
        }
    }

    columns
}

fn stacked(wishes: &[Wish], run: std::ops::Range<usize>, tall: bool) -> Vec<Column> {
    if !tall {
        let mut columns = Vec::new();
        let mut index = run.start;

        while index < run.end {
            let form = wishes[index].form;
            let pairs = index + 1 < run.end
                && (form.tiny() && wishes[index + 1].form.tiny()
                    || form == Form::Note && wishes[index + 1].form == Form::Note);

            if pairs {
                columns.push(Column::Split(Block::One(index), Block::One(index + 1)));
                index += 2;
            } else {
                columns.push(Column::Whole(Block::One(index)));
                index += 1;
            }
        }
        return columns;
    }

    let mut blocks = Vec::new();
    let mut index = run.start;

    while index < run.end {
        if index + 1 < run.end && wishes[index].form.tiny() && wishes[index + 1].form.tiny() {
            blocks.push(Block::Pair(index, index + 1));
            index += 2;
        } else {
            blocks.push(Block::One(index));
            index += 1;
        }
    }

    blocks
        .chunks(2)
        .map(|chunk| match *chunk {
            [upper, lower] => Column::Split(upper, lower),
            [Block::Pair(first, second)] => Column::Split(Block::One(first), Block::One(second)),
            [only] => Column::Whole(only),
            _ => unreachable!("chunks of two hold one or two blocks"),
        })
        .collect()
}

fn blocks(column: Column) -> impl Iterator<Item = Block> {
    let (first, second) = match column {
        Column::Whole(block) => (block, None),
        Column::Split(upper, lower) => (upper, Some(lower)),
    };

    std::iter::once(first).chain(second)
}

fn covers(column: Column, wishes: &[Wish]) -> bool {
    matches!(column, Column::Whole(Block::One(index)) if wishes[index].form == Form::Covers)
}

fn leads(column: Column, wishes: &[Wish]) -> bool {
    matches!(column, Column::Whole(Block::One(index)) if wishes[index].form.leads())
}

fn lonely(column: Column, wishes: &[Wish]) -> f32 {
    match column {
        Column::Whole(Block::One(index)) if wishes[index].form.tiny() => 0.5,
        _ => 0.0,
    }
}

fn stretched(column: Column, wishes: &[Wish]) -> f32 {
    match column {
        Column::Whole(Block::One(index)) if wishes[index].form == Form::Reading => 0.4,
        _ => lonely(column, wishes),
    }
}

fn widest(column: Column, measure: impl Fn(usize) -> f32) -> f32 {
    blocks(column)
        .map(|block| match block {
            Block::One(index) => measure(index),
            Block::Pair(first, second) => measure(first) + GAP + measure(second),
        })
        .fold(0.0, f32::max)
}

fn preferred(column: Column, wishes: &[Wish], tall: bool) -> f32 {
    widest(column, |index| wishes[index].form.preferred(tall))
}

fn smallest(column: Column, wishes: &[Wish]) -> f32 {
    widest(column, |index| wishes[index].form.smallest())
}

fn place(
    column: Column,
    area: Area,
    cards: usize,
    start: usize,
    wishes: &[Wish],
    tiles: &mut Vec<Tile>,
) {
    let mut add = |index: usize, area: Area| {
        tiles.push(Tile {
            form: wishes[start + index].form,
            area,
            cards,
        });
    };

    let mut fill = |block: Block, area: Area| match block {
        Block::One(index) => add(index, area),
        Block::Pair(first, second) => {
            let width = ((area.width - GAP) / 2.0).round();

            add(first, Area { width, ..area });
            add(
                second,
                Area {
                    x: area.x + width + GAP,
                    width: area.width - width - GAP,
                    ..area
                },
            );
        }
    };

    match column {
        Column::Whole(block) => fill(block, area),
        Column::Split(upper, lower) => {
            let height = ((area.height - GAP) / 2.0).round();

            fill(upper, Area { height, ..area });
            fill(
                lower,
                Area {
                    y: area.y + height + GAP,
                    height: area.height - height - GAP,
                    ..area
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMS: [Form; 8] = [
        Form::Covers,
        Form::Picture,
        Form::Agenda,
        Form::Week,
        Form::Covers,
        Form::Note,
        Form::Music,
        Form::Reading,
    ];

    fn wish(form: Form, count: usize) -> Wish {
        Wish { form, count }
    }

    fn mixed(length: usize, seed: usize, lead: Option<Form>) -> Vec<Wish> {
        let mut wishes: Vec<_> = (0..length)
            .map(|index| {
                let form = FORMS[(index * (seed % 5 + 1) + seed) % FORMS.len()];

                wish(form, (index * 7 + seed) % 21)
            })
            .collect();

        if let Some(form) = lead
            && let Some(first) = wishes.get_mut(seed % length.max(1))
        {
            first.form = form;
        }
        wishes
    }

    fn assert_filled(wishes: &[Wish], space: Space) {
        let tiles = arrange(wishes, space);
        let bottom = tiles
            .iter()
            .map(|tile| tile.area.bottom())
            .fold(0.0, f32::max);
        let covered: f32 = tiles
            .iter()
            .map(|tile| (tile.area.width + GAP) * (tile.area.height + GAP))
            .sum();
        let board = (space.width + GAP) * (bottom + GAP);

        assert_eq!(tiles.len(), wishes.len(), "{space:?} {wishes:?}");

        for (tile, wish) in tiles.iter().zip(wishes) {
            assert_eq!(tile.form, wish.form);
            assert!(tile.area.x >= 0.0 && tile.area.y >= 0.0);
            assert!(tile.area.width > 40.0, "{tile:?} {space:?} {wishes:?}");
            assert!(tile.area.height > 100.0, "{tile:?} {space:?} {wishes:?}");
            assert!(tile.area.right() <= space.width + 0.01);
        }
        for (index, one) in tiles.iter().enumerate() {
            for other in &tiles[index + 1..] {
                let apart = one.area.right() + GAP <= other.area.x + 0.01
                    || other.area.right() + GAP <= one.area.x + 0.01
                    || one.area.bottom() + GAP <= other.area.y + 0.01
                    || other.area.bottom() + GAP <= one.area.y + 0.01;

                assert!(apart, "{one:?} {other:?} {space:?}");
            }
        }
        if !wishes.is_empty() {
            assert!(
                (covered - board).abs() / board < 0.0001,
                "{covered} {board} {space:?} {wishes:?}"
            );
        }
    }

    #[test]
    fn any_number_of_sections_fills_any_width_without_holes() {
        for width in [120, 312, 480, 640, 942, 1100, 1324, 1766, 2352, 3632, 5000] {
            for viewport in [640.0, 1080.0, 2160.0] {
                for scale in [0.6, 1.5] {
                    for length in [0, 1, 2, 3, 4, 5, 7, 9, 12, 17] {
                        for seed in 0..3 {
                            for lead in
                                [None, Some(Form::Resume), Some(Form::Feature { lead: true })]
                            {
                                let space = Space {
                                    width: width as f32,
                                    viewport,
                                    scale,
                                };

                                assert_filled(&mixed(length, seed, lead), space);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_wide_window_puts_the_large_tile_beside_the_small_ones() {
        let wishes = [
            wish(Form::Resume, 8),
            wish(Form::Agenda, 12),
            wish(Form::Picture, 9),
            wish(Form::Week, 7),
            wish(Form::Music, 1),
            wish(Form::Reading, 1),
            wish(Form::Covers, 20),
        ];
        let tiles = arrange(
            &wishes,
            Space {
                width: 1766.0,
                viewport: 1080.0,
                scale: 1.0,
            },
        );

        assert!(tiles[..5].iter().all(|tile| tile.area.y < 460.0));
        assert!(tiles[0].area.width > 900.0);
        assert_eq!(tiles[2].area.x, tiles[3].area.x);
        assert_eq!(tiles[3].area.y, tiles[4].area.y);
        assert_eq!(tiles[5].area.y, tiles[6].area.y);
        assert!(tiles[6].area.width > tiles[5].area.width);
    }

    #[test]
    fn the_first_tile_fits_into_a_low_window_of_a_phone() {
        let height = |width, viewport| {
            let space = Space {
                width,
                viewport,
                scale: 1.0,
            };

            arrange(&[wish(Form::Resume, 8), wish(Form::Note, 1)], space)[0]
                .area
                .height
        };

        assert_eq!(height(371.0, 290.0), LOWEST_PHONE_LEAD);
        assert_eq!(height(371.0, 430.0), 430.0 - AROUND);
        assert_eq!(height(335.0, 486.0), 486.0 - AROUND);
        assert!(height(320.0, 640.0) >= LOWEST_LEAD);
        assert!(height(750.0, 390.0) >= LOWEST_LEAD);
    }

    #[test]
    fn a_note_on_a_phone_takes_no_more_than_it_needs() {
        let height = |width| {
            let space = Space {
                width,
                viewport: 844.0,
                scale: 1.0,
            };

            arrange(&[wish(Form::Note, 1)], space)[0].area.height
        };

        assert_eq!(height(350.0), NOTE_HEIGHT);
        assert_eq!(height(942.0), PLAIN_HEIGHT);
    }

    #[test]
    fn covers_beside_each_other_share_one_card_width() {
        let wishes = vec![wish(Form::Covers, 20); 6];
        let tiles = arrange(
            &wishes,
            Space {
                width: 1766.0,
                viewport: 1080.0,
                scale: 1.0,
            },
        );

        for one in &tiles {
            for other in tiles.iter().filter(|tile| tile.area.y == one.area.y) {
                assert!((one.spot(0).width - other.spot(0).width).abs() < 1.0);
            }
        }

        assert!(tiles[0].area.width != tiles[1].area.width);
    }

    #[test]
    fn a_single_section_takes_the_whole_width() {
        for form in FORMS {
            let tiles = arrange(
                &[wish(form, 1)],
                Space {
                    width: 942.0,
                    viewport: 640.0,
                    scale: 1.0,
                },
            );

            assert_eq!(tiles.len(), 1);
            assert_eq!(tiles[0].area.width, 942.0);
        }
    }

    #[test]
    fn a_page_with_one_shelf_gives_it_a_row_of_its_own() {
        let wishes = [
            wish(Form::Feature { lead: true }, 12),
            wish(Form::Covers, 12),
        ];

        for (width, viewport) in [(1360.0, 900.0), (1840.0, 1080.0), (1872.0, 1125.0)] {
            let tiles = arrange(
                &wishes,
                Space {
                    width,
                    viewport,
                    scale: 0.95,
                },
            );

            assert_eq!(tiles[0].area.width, width);
            assert_eq!(tiles[1].area.width, width);
            assert!(tiles[1].cards >= 7, "{tiles:?}");
            assert!(tiles[0].area.height >= LOWEST_LEAD, "{tiles:?}");
            assert!(tiles[1].area.bottom() <= viewport - AROUND, "{tiles:?}");
            assert!(
                tiles[1].area.bottom() > viewport - AROUND - 1.0,
                "{tiles:?}"
            );
        }
    }

    #[test]
    fn a_shelf_of_two_stays_beside_the_large_tile() {
        let wishes = [
            wish(Form::Feature { lead: true }, 12),
            wish(Form::Covers, 2),
        ];
        let tiles = arrange(
            &wishes,
            Space {
                width: 1872.0,
                viewport: 1125.0,
                scale: 0.95,
            },
        );

        assert_eq!(tiles[1].area.y, 0.0);
        assert_eq!(tiles[1].area.right(), 1872.0);
    }

    #[test]
    fn the_large_tile_never_changes_height_beside_covers() {
        let wishes = [
            wish(Form::Feature { lead: true }, 12),
            wish(Form::Covers, 2),
        ];
        let heights = [900.0, 1125.0, 1440.0].map(|viewport| {
            let space = Space {
                width: 1872.0,
                viewport,
                scale: 0.95,
            };

            (
                arrange(&wishes, space)[0].area.height,
                arrange_waiting(&wishes, space)[0].area.height,
            )
        });

        for (settled, waiting) in heights {
            assert_eq!(settled, waiting);
        }
    }

    #[test]
    fn the_large_tile_stops_growing_in_a_very_tall_window() {
        let wishes = [
            wish(Form::Feature { lead: true }, 12),
            wish(Form::Covers, 12),
        ];
        let tiles = arrange(
            &wishes,
            Space {
                width: 1360.0,
                viewport: 2560.0,
                scale: 1.0,
            },
        );

        assert_eq!(tiles[0].area.height, HIGHEST_LEAD);
    }
}
