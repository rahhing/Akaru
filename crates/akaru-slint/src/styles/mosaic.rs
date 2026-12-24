mod board;

use std::{cell::RefCell, rc::Rc};

use akaru_app::AniListId;
use akaru_focus::{Direction, Flow, Focus, Row, RowId};
use slint::{ComponentHandle, Image, Model, ModelExt, ModelRc, SharedString, VecModel};

use self::board::{Area, Form, Space, Tile, Wish};
use super::{Block, Look, Move, Stops, Style};
use crate::{
    AppWindow, BackdropForm, CaptionForm, ControlForm, Feed, HeadingForm, HomeData, HomeRail,
    LiftForm, MosaicBoard, MosaicData, MosaicForm, MosaicPlace, MosaicReading, MusicData,
    NavigationEdge, SectionForm, SurfaceForm, TabForm, TitleForm, artwork::Kind, focus,
    navigation::Page, navigation_look, pages::Context,
};

pub(super) const STYLE: Style = Style {
    key: "mosaic",
    name: "Mosaic",
    line: "Everything at a glance in tiles",
    preview: &[
        Block(5.0, 10.0, 46.0, 50.0, 0.44),
        Block(53.0, 10.0, 20.0, 50.0, 0.24),
        Block(75.0, 10.0, 20.0, 23.0, 0.3),
        Block(75.0, 37.0, 20.0, 23.0, 0.24),
        Block(5.0, 65.0, 24.0, 27.0, 0.3),
        Block(31.0, 65.0, 64.0, 27.0, 0.24),
    ],
    navigation: Some(navigation_look::Look {
        edge: NavigationEdge::Bottom,
        stops: navigation_look::in_line,
        menu: navigation_look::others,
    }),
    order,
    step,
    prepare,
    connect,
    activate,
    artwork,
    look: Look {
        card_corner: 14.0,
        panel_corner: 16.0,
        control_corner: 12.0,
        surface: SurfaceForm::Tile,
        control: ControlForm::Block,
        tabs: TabForm::Boxed,
        heading: HeadingForm::Dense,
        page_size: 24.0,
        section: SectionForm::Small,
        section_size: 15.0,
        spacing: 0.8,
        page_margin: 0.8,
        grid_gap: 14.0,
        row_height: 56.0,
        card_size: 0.95,
        caption: CaptionForm::Tight,
        lift: LiftForm::Ring,
        backdrop: BackdropForm::None,
        backdrop_strength: 0.0,
        ..Look::FLOATING
    },
    phone: Some(&PHONE),
    ..Style::PLAIN
};

const PHONE: Style = Style {
    key: "mosaic",
    name: "Mosaic",
    line: "Everything at a glance in tiles",
    preview: &[
        Block(20.0, 6.0, 60.0, 34.0, 0.44),
        Block(20.0, 44.0, 29.0, 28.0, 0.24),
        Block(51.0, 44.0, 29.0, 12.0, 0.3),
        Block(51.0, 60.0, 29.0, 12.0, 0.24),
        Block(20.0, 76.0, 60.0, 18.0, 0.24),
    ],
    order,
    step,
    prepare,
    connect,
    activate,
    artwork,
    look: Look {
        card_corner: 14.0,
        panel_corner: 20.0,
        control_corner: 14.0,
        surface: SurfaceForm::Tile,
        control: ControlForm::Block,
        page_size: 30.0,
        section: SectionForm::Small,
        section_size: 16.0,
        grid_gap: 12.0,
        row_height: 56.0,
        lift: LiftForm::Ring,
        backdrop: BackdropForm::None,
        backdrop_strength: 0.0,
        title_form: TitleForm::Card,
        ..Look::FLOATING
    },
    navigation: Some(navigation_look::THUMB),
    ..Style::PLAIN
};

const EPISODES: i32 = 1;
const RETRY: i32 = 2;
const AIRING_ROW: i32 = 41;
const EXPECTED_WHILE_LOADING: usize = 6;
const TOOLS_SIDE: f32 = 36.0;
const TOOLS_INSET: f32 = 18.0;

thread_local! {
    static STOPS: RefCell<Vec<Stop>> = const { RefCell::new(Vec::new()) };
    static OPENED: RefCell<Opened> = const { RefCell::new(Opened { reading: None, cover: String::new() }) };
}

#[derive(Clone, Copy, Debug)]
struct Stop {
    row: RowId,
    tile: Tile,
}

struct Opened {
    reading: Option<AniListId>,
    cover: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Shelf(usize),
    Feature,
    Week,
    Music,
    Reading,
}

#[derive(Clone, Copy, Debug, Default)]
struct Extras {
    feature: bool,
    week: bool,
    music: bool,
    reading: bool,
}

fn prepare(ui: &AppWindow) {
    let weak = ui.as_weak();

    ui.global::<MosaicData>()
        .on_arrange(move |width, viewport, scale| {
            weak.upgrade().map_or_else(MosaicBoard::default, |ui| {
                arranged(
                    &ui,
                    Space {
                        width: width.max(1.0),
                        viewport,
                        scale,
                    },
                )
            })
        });
}

fn connect(ctx: &Rc<Context>, ui: &AppWindow) {
    let data = ui.global::<MosaicData>();

    data.on_opened({
        let context = Rc::downgrade(ctx);

        move || {
            if let Some(context) = context.upgrade() {
                load(&context);
            }
        }
    });
    data.on_open_week({
        let context = Rc::downgrade(ctx);

        move || {
            if let Some(context) = context.upgrade() {
                context.open(Page::Stats);
            }
        }
    });
    data.on_open_reading({
        let context = Rc::downgrade(ctx);

        move || {
            let context = context.upgrade();
            let reading = OPENED.with_borrow(|opened| opened.reading);

            if let (Some(context), Some(id)) = (context, reading) {
                context.open(Page::MangaTitle(id));
            }
        }
    });
}

fn artwork(ui: &AppWindow, url: &str, image: &Image) {
    if url.is_empty() || OPENED.with_borrow(|opened| opened.cover != url) {
        return;
    }

    let data = ui.global::<MosaicData>();

    data.set_reading(MosaicReading {
        cover: image.clone(),
        ..data.get_reading()
    });
}

fn activate(ui: &AppWindow, focus: Focus) -> bool {
    let data = ui.global::<MosaicData>();

    if focus.row == focus::row(data.get_week_row()) {
        data.invoke_open_week();
    } else if focus.row == focus::row(data.get_music_row()) {
        ui.global::<MusicData>().set_expanded(true);
    } else if focus.row == focus::row(data.get_reading_row()) {
        data.invoke_open_reading();
    } else {
        return false;
    }

    true
}

fn load(ctx: &Rc<Context>) {
    let app = ctx.app.clone();
    let context = Rc::downgrade(ctx);

    ctx.spawn(
        async move {
            tokio::task::spawn_blocking(move || {
                let week = app
                    .tracking()
                    .and_then(|profile| profile.activity_stats())
                    .map(|stats| stats.last_week)
                    .unwrap_or_default();
                let reading = app
                    .reading_profile()
                    .and_then(|profile| profile.manga_in_progress())
                    .unwrap_or_default();

                (week, reading)
            })
            .await
            .unwrap_or_default()
        },
        move |(week, reading)| {
            let Some(ctx) = context.upgrade() else {
                return;
            };
            let Some(ui) = ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<MosaicData>();
            let most = week.iter().copied().max().unwrap_or_default().max(1) as f32;

            data.set_week_total(i32::try_from(week.iter().sum::<u32>()).unwrap_or(i32::MAX));
            data.set_week_days(ModelRc::new(VecModel::from(
                week.map(|count| count as f32 / most).to_vec(),
            )));

            let current = reading.into_iter().find_map(|entry| {
                let media = entry.media?;
                let title = media.title.filter(|title| !title.trim().is_empty())?;

                Some((
                    entry.key.id,
                    title,
                    media.cover_url.unwrap_or_default(),
                    entry.progress,
                    media.chapters,
                ))
            });
            let Some((id, title, cover, progress, chapters)) = current else {
                OPENED.with_borrow_mut(|opened| {
                    opened.reading = None;
                    opened.cover.clear();
                });
                data.set_reading(MosaicReading::default());
                return;
            };

            let image = ctx.cards.artwork.image(&cover, Kind::Cover);

            OPENED.with_borrow_mut(|opened| {
                opened.reading = Some(id);
                opened.cover = cover;
            });
            data.set_reading(MosaicReading {
                title: title.into(),
                detail: chapter_line(progress, chapters),
                cover: image,
                progress: chapters.map_or(0.0, |total| progress as f32 / total.max(1) as f32),
            });
        },
    );
}

fn chapter_line(progress: u32, chapters: Option<u32>) -> SharedString {
    match (progress, chapters) {
        (0, _) => "Not started".into(),
        (progress, Some(total)) => format!("Chapter {progress} of {total}").into(),
        (progress, None) => format!("Chapter {progress}").into(),
    }
}

fn arranged(ui: &AppWindow, space: Space) -> MosaicBoard {
    let home = ui.global::<HomeData>();
    let data = ui.global::<MosaicData>();
    let feed = ui.global::<Feed>();
    let rails = feed.get_rails();

    rails.model_tracker().track_row_count_changes();

    let shelves: Vec<_> = (0..rails.row_count())
        .filter_map(|index| rails.row_data_tracked(index))
        .map(|rail| (focus::row(rail.row), wish(&rail)))
        .collect();
    let extras = Extras {
        feature: feed.get_waiting()
            || (feed.get_enabled() && !feed.get_feature().item.title.is_empty()),
        week: !feed.get_reading() && data.get_week_total() > 0,
        music: !feed.get_reading() && ui.global::<MusicData>().get_visible(),
        reading: !feed.get_reading() && !data.get_reading().title.is_empty(),
    };
    let wanted: Vec<_> = shelves.iter().map(|(_, wish)| *wish).collect();

    let (sources, wishes): (Vec<_>, Vec<_>) = gather(&wanted, extras).into_iter().unzip();
    let before = ui.global::<crate::NovelsData>().get_filter_before();

    let split = if feed.get_novel() && before > 1 {
        sources
            .iter()
            .position(|source| *source == Source::Shelf((before - 1) as usize))
    } else {
        None
    };
    let tiles = if let Some(at) = split {
        let mut tiles = board::arrange(&wishes[..at], space);

        let y = tiles
            .iter()
            .map(|tile| tile.area.bottom())
            .fold(0., f32::max)
            + board::GAP;

        tiles.extend(
            board::arrange(&wishes[at..], space)
                .into_iter()
                .map(|mut tile| {
                    tile.area.y += y;
                    tile
                }),
        );
        tiles
    } else if feed.get_waiting() {
        board::arrange_waiting(&wishes, space)
    } else {
        board::arrange(&wishes, space)
    };

    let row = |source: &Source| match source {
        Source::Shelf(index) => shelves[*index].0,
        Source::Feature => focus::row(home.get_feature_row()),
        Source::Week => focus::row(data.get_week_row()),
        Source::Music => focus::row(data.get_music_row()),
        Source::Reading => focus::row(data.get_reading_row()),
    };
    let stops = sources
        .iter()
        .zip(&tiles)
        .map(|(source, tile)| Stop {
            row: row(source),
            tile: *tile,
        })
        .collect();

    STOPS.replace(stops);
    drawn(shelves.len(), &sources, &tiles)
}

fn drawn(shelves: usize, sources: &[Source], tiles: &[Tile]) -> MosaicBoard {
    let mut places = vec![MosaicPlace::default(); shelves];
    let mut board = MosaicBoard {
        height: tiles
            .iter()
            .map(|tile| tile.area.bottom())
            .fold(0.0, f32::max),
        ..Default::default()
    };

    for (source, tile) in sources.iter().zip(tiles) {
        let place = MosaicPlace {
            form: match tile.form {
                Form::Resume | Form::Picture => MosaicForm::Episode,
                Form::Covers => MosaicForm::Covers,
                Form::Agenda => MosaicForm::Agenda,
                Form::Note => MosaicForm::Note,
                Form::Feature { .. } | Form::Reading | Form::Week | Form::Music => {
                    MosaicForm::Extra
                }
            },
            x: tile.area.x,
            y: tile.area.y,
            width: tile.area.width,
            height: tile.area.height,
            cards: i32::try_from(match tile.form {
                Form::Agenda => tile.agenda_rows(),
                _ => tile.cards,
            })
            .unwrap_or_default(),
        };

        match source {
            Source::Shelf(index) => places[*index] = place,
            Source::Feature => board.feature = place,
            Source::Week => board.week = place,
            Source::Music => board.music = place,
            Source::Reading => board.reading = place,
        }
    }
    board.shelves = ModelRc::new(VecModel::from(places));
    board
}

fn wish(rail: &HomeRail) -> Wish {
    rail.posters.model_tracker().track_row_count_changes();
    rail.episodes.model_tracker().track_row_count_changes();

    let posters = rail.posters.row_count();
    let episodes = rail.episodes.row_count();

    let count = posters.max(episodes);

    let (form, count) = if rail.kind == RETRY || (count == 0 && !rail.loading) {
        (Form::Note, 1)
    } else if rail.kind == EPISODES || episodes > 0 {
        (Form::Picture, count)
    } else if rail.row == AIRING_ROW {
        (Form::Agenda, count)
    } else if count == 0 {
        (Form::Covers, EXPECTED_WHILE_LOADING)
    } else {
        (Form::Covers, count)
    };

    Wish { form, count }
}

fn gather(shelves: &[Wish], extras: Extras) -> Vec<(Source, Wish)> {
    let single = |form| Wish { form, count: 1 };
    let mut list: Vec<_> = shelves
        .iter()
        .enumerate()
        .map(|(index, wish)| (Source::Shelf(index), *wish))
        .collect();

    let lead = list
        .iter()
        .position(|(_, wish)| wish.form == Form::Picture)
        .inspect(|&index| list[index].1.form = Form::Resume);

    if extras.feature && lead.is_none() {
        list.insert(0, (Source::Feature, single(Form::Feature { lead: true })));
    }

    let after = lead.map_or(0, |index| index + 1);
    let beside_picture = list
        .iter()
        .enumerate()
        .skip(after)
        .take(3)
        .find(|(_, (_, wish))| wish.form == Form::Picture)
        .map(|(index, _)| index + 1);

    let mut at = beside_picture.unwrap_or(after + 1).min(list.len());

    for (wanted, source, form) in [
        (extras.week, Source::Week, Form::Week),
        (extras.music, Source::Music, Form::Music),
        (extras.reading, Source::Reading, Form::Reading),
    ] {
        if wanted {
            list.insert(at, (source, single(form)));
            at += 1;
        }
    }
    if extras.feature && lead.is_some() {
        let at = (at + 2).min(list.len());

        list.insert(at, (Source::Feature, single(Form::Feature { lead: false })));
    }

    list
}

fn order(stops: Stops) -> Vec<Row> {
    let mut rows = stops.stacked();

    STOPS.with_borrow(|board| {
        for stop in board {
            match rows.iter_mut().find(|row| row.id == stop.row) {
                Some(row) if stop.tile.form == Form::Agenda => row.flow = Flow::Vertical,
                Some(_) => {}
                None if matches!(stop.tile.form, Form::Week | Form::Music | Form::Reading) => {
                    rows.push(Row::new(stop.row, Flow::Horizontal, focus::indexed(1)));
                }
                None => {}
            }
        }
    });
    rows
}

fn step(rows: &[Row], from: Focus, direction: Direction) -> Move {
    STOPS.with_borrow(|board| step_on(board, rows, from, direction))
}

fn step_on(board: &[Stop], rows: &[Row], from: Focus, direction: Direction) -> Move {
    let filled = |id: RowId| {
        rows.iter()
            .find(|row| row.id == id)
            .map_or(0, |row| row.items.len())
    };
    let known = |id: RowId| board.iter().any(|stop| stop.row == id);
    let tools = rows
        .iter()
        .find(|row| !known(row.id) && !row.items.is_empty())
        .map(|row| row.id);
    let Some(lead) = board.first() else {
        return Move::Usual;
    };
    let corner = Area {
        x: lead.tile.area.right() - TOOLS_INSET - TOOLS_SIDE,
        y: lead.tile.area.y + TOOLS_INSET,
        width: TOOLS_SIDE,
        height: TOOLS_SIDE,
    };
    let current = board.iter().find(|stop| stop.row == from.row);

    if current.is_none() && direction == Direction::Down {
        return Move::Enter(lead.row, 0);
    }

    let index = focus::item_index(from);
    let count = filled(from.row);
    let inner = match current.map(|stop| stop.tile.form) {
        Some(Form::Agenda) => match direction {
            Direction::Up => index.checked_sub(1),
            Direction::Down => Some(index + 1),
            Direction::Left | Direction::Right => None,
        },
        Some(_) => match direction {
            Direction::Left => index.checked_sub(1),
            Direction::Right => Some(index + 1),
            Direction::Up | Direction::Down => None,
        },
        None => None,
    };

    if let Some(next) = inner.filter(|next| *next < count) {
        return Move::To(from.row, next);
    }

    let (edge, spot) = current.map_or((corner, corner), |stop| {
        (stop.tile.area, stop.tile.spot(index))
    });

    if let Some(tools) = tools
        && current.is_some_and(|stop| stop.row == lead.row)
        && direction == Direction::Up
    {
        return Move::Enter(tools, 0);
    }

    let next = board
        .iter()
        .filter(|stop| stop.row != from.row && filled(stop.row) > 0)
        .filter(|stop| current.is_some() || stop.row != lead.row)
        .filter_map(|stop| distance(edge, spot, stop.tile.area, direction).map(|far| (far, stop)))
        .min_by(|(one, _), (other, _)| one.total_cmp(other))
        .map(|(_, stop)| stop);

    match next {
        Some(stop) => Move::Enter(
            stop.row,
            entry(stop, filled(stop.row), spot.middle(), direction),
        ),
        None => Move::Leave,
    }
}

fn distance(edge: Area, spot: Area, target: Area, direction: Direction) -> Option<f32> {
    let gap = match direction {
        Direction::Left => edge.x - target.right(),
        Direction::Right => target.x - edge.right(),
        Direction::Up => edge.y - target.bottom(),
        Direction::Down => target.y - edge.bottom(),
    };

    let (middle, start, end) = match direction {
        Direction::Left | Direction::Right => (spot.middle().1, target.y, target.bottom()),
        Direction::Up | Direction::Down => (spot.middle().0, target.x, target.right()),
    };

    let aside = (start - middle).max(middle - end).max(0.0);
    let beside = match direction {
        Direction::Left | Direction::Right => target.y < edge.bottom() && edge.y < target.bottom(),
        Direction::Up | Direction::Down => true,
    };

    (gap >= 0.0 && beside).then_some(gap + 2.0 * aside)
}

fn entry(stop: &Stop, count: usize, from: (f32, f32), direction: Direction) -> usize {
    let visible = match stop.tile.form {
        Form::Covers => stop.tile.cards,
        Form::Agenda => stop.tile.agenda_rows(),
        Form::Feature { .. } if direction == Direction::Left => 2,
        _ => 1,
    };
    let last = count.min(visible).max(1);

    if matches!(stop.tile.form, Form::Feature { .. }) {
        return last - 1;
    }

    (0..last)
        .min_by(|one, other| {
            let far = |index: usize| {
                let (x, y) = stop.tile.spot(index).middle();

                (x - from.0).powi(2) + (y - from.1).powi(2)
            };

            far(*one).total_cmp(&far(*other))
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Space = Space {
        width: 1766.0,
        viewport: 1080.0,
        scale: 1.0,
    };
    const EVERYTHING: Extras = Extras {
        feature: true,
        week: true,
        music: true,
        reading: true,
    };

    fn shelves() -> Vec<Wish> {
        [
            (Form::Picture, 8),
            (Form::Agenda, 12),
            (Form::Picture, 9),
            (Form::Covers, 20),
            (Form::Covers, 20),
            (Form::Covers, 20),
        ]
        .map(|(form, count)| Wish { form, count })
        .to_vec()
    }

    fn laid(shelves: &[Wish], extras: Extras, space: Space) -> (Vec<Stop>, Vec<Row>) {
        let (_, wishes): (Vec<_>, Vec<_>) = gather(shelves, extras).into_iter().unzip();
        let stops: Vec<_> = board::arrange(&wishes, space)
            .into_iter()
            .enumerate()
            .map(|(index, tile)| Stop {
                row: RowId(index as u64 + 1),
                tile,
            })
            .collect();

        let rows = std::iter::once(Row::new(RowId(60_000), Flow::Horizontal, focus::indexed(1)))
            .chain(stops.iter().zip(&wishes).map(|(stop, wish)| {
                Row::new(stop.row, Flow::Horizontal, focus::indexed(wish.count))
            }))
            .collect();

        (stops, rows)
    }

    fn at(row: RowId, index: usize) -> Focus {
        Focus {
            section: focus::section(10),
            row,
            item: focus::key(index),
        }
    }

    fn landing(next: Move) -> Option<(RowId, usize)> {
        match next {
            Move::To(row, index) | Move::Enter(row, index) => Some((row, index)),
            _ => None,
        }
    }

    #[test]
    fn the_first_episodes_lead_and_the_featured_title_waits_below() {
        let list = gather(&shelves(), EVERYTHING);
        let sources: Vec<_> = list.iter().map(|(source, _)| *source).collect();

        assert_eq!(list[0].1.form, Form::Resume);
        assert_eq!(
            sources,
            [
                Source::Shelf(0),
                Source::Shelf(1),
                Source::Shelf(2),
                Source::Week,
                Source::Music,
                Source::Reading,
                Source::Shelf(3),
                Source::Shelf(4),
                Source::Feature,
                Source::Shelf(5),
            ]
        );
    }

    #[test]
    fn without_episodes_the_featured_title_leads() {
        let list = gather(&shelves()[3..], EVERYTHING);

        assert_eq!(list[0].0, Source::Feature);
        assert_eq!(list[0].1.form, Form::Feature { lead: true });
    }

    #[test]
    fn every_shelf_keeps_its_order_and_none_is_lost() {
        for length in 0..=6 {
            for extras in [Extras::default(), EVERYTHING] {
                let shelves = &shelves()[..length];
                let kept: Vec<_> = gather(shelves, extras)
                    .into_iter()
                    .filter_map(|(source, _)| match source {
                        Source::Shelf(index) => Some(index),
                        _ => None,
                    })
                    .collect();

                assert_eq!(kept, (0..length).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn focus_moves_to_the_tile_it_points_at() {
        for width in [312.0, 942.0, 1324.0, 1766.0, 3632.0] {
            let space = Space { width, ..WIDE };
            let (board, rows) = laid(&shelves(), EVERYTHING, space);

            for stop in &board {
                let count = rows
                    .iter()
                    .find(|row| row.id == stop.row)
                    .unwrap()
                    .items
                    .len();

                for index in 0..count {
                    for direction in Direction::ALL {
                        let next = step_on(&board, &rows, at(stop.row, index), direction);
                        let Some((row, index)) = landing(next) else {
                            assert_eq!(next, Move::Leave);

                            continue;
                        };
                        let Some(target) = board.iter().find(|stop| stop.row == row) else {
                            assert_eq!(direction, Direction::Up);

                            continue;
                        };
                        let area = target.tile.area;
                        let from = stop.tile.area;

                        assert!(index < 20);
                        if row != stop.row {
                            assert!(match direction {
                                Direction::Up => area.bottom() <= from.y,
                                Direction::Down => area.y >= from.bottom(),
                                Direction::Left => area.right() <= from.x,
                                Direction::Right => area.x >= from.right(),
                            });
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_tile_is_reached_from_the_first_one() {
        for width in [312.0, 942.0, 1324.0, 1766.0, 3632.0] {
            let space = Space { width, ..WIDE };
            let (board, rows) = laid(&shelves(), EVERYTHING, space);
            let mut reached = vec![(board[0].row, 0)];
            let mut index = 0;

            while index < reached.len() {
                let (row, item) = reached[index];

                for direction in Direction::ALL {
                    let next = landing(step_on(&board, &rows, at(row, item), direction));

                    if let Some(next) = next
                        && !reached.contains(&next)
                    {
                        reached.push(next);
                    }
                }
                index += 1;
            }

            for row in &rows {
                for index in 0..row.items.len() {
                    assert!(
                        reached.contains(&(row.id, index)),
                        "{width} {row:?} {index}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_tools_sit_above_the_first_tile() {
        let (board, rows) = laid(&shelves(), EVERYTHING, WIDE);
        let tools = RowId(60_000);
        let lead = board[0].row;

        assert_eq!(
            step_on(&board, &rows, at(lead, 2), Direction::Up),
            Move::Enter(tools, 0)
        );
        assert_eq!(
            step_on(&board, &rows, at(tools, 0), Direction::Down),
            Move::Enter(lead, 0)
        );
        assert_eq!(
            step_on(&board, &rows, at(tools, 0), Direction::Up),
            Move::Leave
        );
        assert_eq!(
            step_on(&board, &rows, at(tools, 0), Direction::Right),
            Move::Enter(board[1].row, 0)
        );
    }
}
