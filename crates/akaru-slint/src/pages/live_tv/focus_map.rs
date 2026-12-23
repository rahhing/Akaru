use akaru_app::{
    LiveTvTab,
    live_tv::{DvrEntry, Guide, GuideViewport, TvProgramme},
};
use akaru_focus::{Direction, Flow, Focus, Intent, Item, Rect, Row, Target};
use slint::{ComponentHandle, Model};

use super::{LiveTvController, SHELF_START, SLOT_WIDTH, pixel_at, viewport};
use crate::{
    AppWindow, FieldFocus, FocusState, LiveTvData, TvDvrRow, TvGuideFocus,
    focus::{self, Step},
    keys::Pressed,
};

pub(super) const TABS: i32 = 0;
pub(super) const SHELF: i32 = 1;
pub(super) const NOW: i32 = 2;
pub(super) const DAYS: i32 = 3;
pub(super) const MODES: i32 = 4;
pub(super) const CLOSE: i32 = 5;
pub(super) const OPTIONS: i32 = 6;
pub(super) const ACTIONS: i32 = 7;
pub(super) const CONTENT: i32 = 10;

const WATCH_BANNER: i32 = 4;
const REFRESH: i32 = 5;
const PRIMARY: i32 = 0;
const SECONDARY: i32 = 1;
const FIRST_PROGRAMME: i32 = 1_000_000;
const CHOICE_OPTION: i32 = 1;
const TEXT_OPTION: i32 = 2;

pub(super) struct Cell {
    pub key: i32,
    pub entry: DvrEntry<TvProgramme>,
    pub rect: Rect,
}

fn programme_key(guide: &Guide, programme: &TvProgramme) -> i32 {
    let offset = programme.airtime.start - guide.range.start + i64::from(FIRST_PROGRAMME);

    i32::try_from(offset).map_or(i32::MAX, |key| key.max(SECONDARY + 1))
}

pub(super) fn cells(guide: &Guide, row_height: f32, channel: i32, x: f32, width: f32) -> Vec<Cell> {
    let top = channel as f32 * row_height;
    let band = viewport(row_height, x, top, width, row_height);

    guide
        .window(band, guide.range.start)
        .cells
        .into_iter()
        .map(|cell| {
            let airtime = cell.programme.value.airtime;
            let left = pixel_at(guide.range, airtime.start).max(0.0);
            let right = pixel_at(guide.range, airtime.end.min(guide.range.end));

            Cell {
                key: programme_key(guide, &cell.programme.value),
                entry: cell.programme.clone(),
                rect: Rect::new(left, top, right - left, row_height),
            }
        })
        .collect()
}

pub(super) fn programme(guide: &Guide, row_height: f32, channel: i32, key: i32) -> Option<Cell> {
    let seconds = i64::from(key) - i64::from(FIRST_PROGRAMME);
    let left = pixel_at(guide.range, guide.range.start + seconds).max(0.0);

    cells(guide, row_height, channel, left, 1.0)
        .into_iter()
        .find(|cell| cell.key == key)
}

pub(super) fn nearest(cells: &[Cell], anchor: f32) -> Option<&Cell> {
    let distance = |cell: &Cell| {
        (cell.rect.x - anchor)
            .max(anchor - cell.rect.x - cell.rect.width)
            .max(0.0)
    };

    cells
        .iter()
        .min_by(|left, right| distance(left).total_cmp(&distance(right)))
}

fn revealed_top(view: GuideViewport, channel: i32) -> f32 {
    let top = channel as f32 * view.row_height as f32;
    let bottom = top + view.row_height as f32;

    (view.y as f32).min(top).max(bottom - view.height as f32)
}

pub(super) fn guide_rows(
    guide: &Guide,
    view: GuideViewport,
    focused: Option<(i32, i32)>,
) -> Vec<Row> {
    let margin = (view.width as f32).max(SLOT_WIDTH as f32 * 4.0);
    let target =
        focused.and_then(|(channel, key)| programme(guide, view.row_height as f32, channel, key));
    let (x, width) = target.map_or((view.x as f32, view.width as f32), |cell| {
        (cell.rect.x, cell.rect.width)
    });

    let left = (x - margin).max(0.0);
    let right = x + width + margin;
    let count = guide.channels.len() as i32;
    let (first, last) = focused.map_or_else(
        || {
            let first = (view.y / view.row_height).floor() as i32;
            let last = ((view.y + view.height) / view.row_height).ceil() as i32;

            (first, last)
        },
        |(channel, _)| (channel - 1, channel + 2),
    );

    (first.max(0)..last.min(count))
        .map(|channel| {
            let programmes = cells(guide, view.row_height as f32, channel, left, right - left)
                .into_iter()
                .map(|cell| Item::at(focus::key(cell.key as usize), cell.rect));

            Row::new(
                focus::row(CONTENT + channel),
                Flow::Horizontal,
                focus::keyed([PRIMARY, SECONDARY]).chain(programmes),
            )
        })
        .collect()
}

fn dvr_rows(rows: impl Iterator<Item = TvDvrRow>) -> Vec<Row> {
    rows.map(|row| {
        let primary = (row.playable || row.editable).then_some(PRIMARY);

        Row::new(
            focus::row(CONTENT + row.index),
            Flow::Horizontal,
            focus::keyed(primary.into_iter().chain([SECONDARY])),
        )
    })
    .collect()
}

pub(super) fn dialog_rows(data: &LiveTvData<'_>) -> Vec<Row> {
    let mut rows = vec![Row::new(
        focus::row(CLOSE),
        Flow::Horizontal,
        focus::indexed(1),
    )];
    let options = data.get_options().row_count();
    let watch = data.get_dialog_watch().then_some(0);
    let confirm = (!data.get_confirm_action().is_empty()).then_some(1);

    if !data.get_dialog_airing().is_empty() && !data.get_dialog_series().is_empty() {
        rows.push(Row::new(
            focus::row(MODES),
            Flow::Horizontal,
            focus::indexed(2),
        ));
    }

    rows.push(Row::new(
        focus::row(OPTIONS),
        Flow::Vertical,
        focus::indexed(options),
    ));
    rows.push(Row::new(
        focus::row(ACTIONS),
        Flow::Horizontal,
        focus::keyed(watch.into_iter().chain(confirm)),
    ));
    rows
}

impl LiveTvController {
    pub(super) fn prefer_tab(&self, tab: LiveTvTab) {
        let mut graph = self.focus.borrow_mut();

        let section = graph.content();
        let item = focus::key(super::tab_index(tab) as usize);

        graph.prefer(Target::item(section, focus::row(TABS), item));
    }

    pub(super) fn update_focus(&self) {
        let Some(ui) = self.ui() else { return };
        let data = ui.global::<LiveTvData>();
        let tab = self.tab.get();

        let watch =
            (tab == LiveTvTab::Guide && data.get_banner_channel() >= 0).then_some(WATCH_BANNER);
        let mut rows = vec![Row::new(
            focus::row(TABS),
            Flow::Horizontal,
            focus::keyed((0..4).chain(watch).chain([REFRESH])),
        )];

        match tab {
            LiveTvTab::Guide => {
                if self.shelf_shown.get() {
                    rows.push(Row::new(
                        focus::row(SHELF),
                        Flow::Horizontal,
                        focus::indexed(data.get_shelf().row_count()),
                    ));
                }
                if let Some(guide) = self.guide.borrow().as_ref()
                    && !guide.channels.is_empty()
                {
                    rows.push(Row::new(
                        focus::row(NOW),
                        Flow::Horizontal,
                        focus::indexed(1),
                    ));
                    rows.push(Row::new(
                        focus::row(DAYS),
                        Flow::Horizontal,
                        focus::indexed(data.get_days().row_count()),
                    ));
                    rows.extend(guide_rows(
                        guide,
                        self.viewport.get(),
                        self.guide_position(),
                    ));
                }
            }
            LiveTvTab::Channels => {
                rows.extend((0..data.get_lineup().row_count() as i32).map(|index| {
                    Row::new(
                        focus::row(CONTENT + index),
                        Flow::Horizontal,
                        focus::keyed([PRIMARY, SECONDARY]),
                    )
                }));
            }
            LiveTvTab::Recordings => rows.extend(dvr_rows(data.get_recordings().iter())),
            LiveTvTab::Rules => rows.extend(dvr_rows(data.get_rules().iter())),
        }

        {
            let mut focus = self.focus.borrow_mut();

            focus.set_rows(rows);
            focus.set_notice(data.get_notice());
        }
        self.show_focus(&ui);
    }

    pub(super) fn show_focus(&self, ui: &AppWindow) {
        let data = ui.global::<LiveTvData>();

        if data.get_dialog() > 0 {
            return;
        }

        self.focus.borrow().sync(ui);

        let cell = self.guide_position().and_then(|(channel, key)| {
            let guide = self.guide.borrow();

            programme(guide.as_ref()?, self.row_height(), channel, key)
        });
        let previous = data.get_guide_focus();

        data.set_guide_focus(cell.map_or(
            TvGuideFocus {
                active: false,
                ..previous
            },
            |cell| TvGuideFocus {
                active: true,
                x: cell.rect.x,
                y: cell.rect.y,
                width: cell.rect.width,
            },
        ));
    }

    fn guide_position(&self) -> Option<(i32, i32)> {
        let graph = self.focus.borrow();
        let focus = graph.focus()?;
        let row = focus.row.0 as i32;

        (self.tab.get() == LiveTvTab::Guide && focus.section == graph.content() && row >= CONTENT)
            .then(|| (row - CONTENT, focus::item_value(focus)))
    }

    fn focus_row(&self, ui: &AppWindow, row: i32) {
        let mut graph = self.focus.borrow_mut();

        let section = graph.content();

        graph.focus_on(Target::row(section, focus::row(row)));
        drop(graph);
        self.show_focus(ui);
    }

    fn focus_cell(&self, ui: &AppWindow, channel: i32, key: i32) {
        let guide = self.guide.borrow();
        let Some(guide) = guide.as_ref() else { return };

        let mut graph = self.focus.borrow_mut();

        let section = graph.content();
        let kept: Vec<Row> = graph
            .rows()
            .iter()
            .filter(|row| row.id < focus::row(CONTENT))
            .cloned()
            .collect();
        let near = guide_rows(guide, self.viewport.get(), Some((channel, key)));

        graph.set_rows(kept.into_iter().chain(near));
        graph.focus_on(Target::item(
            section,
            focus::row(CONTENT + channel),
            focus::key(key as usize),
        ));
        drop(graph);
        self.show_focus(ui);
    }

    fn enter_guide(&self, ui: &AppWindow) {
        let view = self.viewport.get();
        let data = ui.global::<LiveTvData>();
        let channel = (view.y / view.row_height).ceil() as i32;
        let now = data.get_now_left();

        let anchor = view.x as f32
            + if now >= 0.0 {
                now
            } else {
                SLOT_WIDTH as f32 / 4.0
            };

        self.guide_anchor.set(anchor);
        self.focus_channel(ui, channel, PRIMARY + 2);
    }

    fn focus_channel(&self, ui: &AppWindow, channel: i32, from: i32) {
        let view = self.viewport.get();
        let anchor = self.guide_anchor.get();

        let key = if from <= SECONDARY {
            from
        } else {
            let guide = self.guide.borrow();
            let Some(guide) = guide.as_ref() else { return };
            let row = cells(
                guide,
                view.row_height as f32,
                channel,
                view.x as f32,
                view.width as f32,
            );

            nearest(&row, anchor).map_or(PRIMARY, |cell| cell.key)
        };

        self.focus_cell(ui, channel, key);
        self.reveal_channel(ui, channel);
    }

    fn reveal_channel(&self, ui: &AppWindow, channel: i32) {
        let view = self.viewport.get();

        self.glide(ui, view.x as f32, revealed_top(view, channel));
    }

    fn row_height(&self) -> f32 {
        self.viewport.get().row_height as f32
    }

    fn step_programme(&self, ui: &AppWindow, channel: i32, key: i32, step: i32) -> bool {
        let view = self.viewport.get();
        let next = {
            let guide = self.guide.borrow();
            let Some(guide) = guide.as_ref() else {
                return false;
            };
            let rows = guide_rows(guide, view, Some((channel, key)));
            let Some(row) = rows
                .iter()
                .find(|row| row.id == focus::row(CONTENT + channel))
            else {
                return false;
            };
            let Some(position) = row.position(focus::key(key as usize)) else {
                return false;
            };

            usize::try_from(position as i32 + step)
                .ok()
                .and_then(|index| row.items.get(index).copied())
        };
        let Some(next) = next else {
            return step > 0;
        };

        self.focus_cell(ui, channel, next.key.0 as i32);

        if let Some(rect) = next.rect {
            let left = view.x as f32;
            let width = view.width as f32;

            let x = left.max(rect.x + rect.width - width).min(rect.x);
            let visible = rect.width.min(x + width - rect.x);

            self.guide_anchor
                .set(rect.x + visible.min(SLOT_WIDTH as f32) / 2.0);
            self.glide(ui, x, revealed_top(view, channel));
        }

        true
    }

    pub(super) fn glide(&self, ui: &AppWindow, x: f32, y: f32) {
        let data = ui.global::<LiveTvData>();
        let view = self.viewport.get();
        let limit = |total: f32, visible: f64| (total - visible as f32).max(0.0);

        let x = x.clamp(0.0, limit(data.get_guide_width(), view.width));
        let y = y.clamp(0.0, limit(data.get_guide_height(), view.height));

        data.set_glide_x(-x);
        data.set_glide_y(-y);
        data.set_glide_request(data.get_glide_request().wrapping_add(1));
    }

    pub(super) fn guide_move(&self, ui: &AppWindow, direction: Direction) -> bool {
        let Some(focus) = self.focus.borrow().focus() else {
            return false;
        };

        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let row = focus.row.0 as i32;
        let item = focus::item_value(focus);
        let channels = self
            .guide
            .borrow()
            .as_ref()
            .map_or(0, |guide| guide.channels.len() as i32);

        match (row, direction) {
            (NOW, Direction::Right) => self.focus_row(ui, DAYS),
            (DAYS, Direction::Left) if item == 0 => self.focus_row(ui, NOW),
            (DAYS, Direction::Up) => {
                let shelf =
                    self.shelf_shown.get() && ui.global::<LiveTvData>().get_shelf().row_count() > 0;

                self.focus_row(ui, if shelf { SHELF } else { TABS });
            }
            (NOW | DAYS, Direction::Down) => self.enter_guide(ui),
            (CONTENT.., Direction::Up) if row > CONTENT => {
                self.focus_channel(ui, row - CONTENT - 1, item);
            }
            (CONTENT, Direction::Up) => self.focus_row(ui, DAYS),
            (CONTENT.., Direction::Down) => {
                if row - CONTENT + 1 < channels {
                    self.focus_channel(ui, row - CONTENT + 1, item);
                }
            }
            (CONTENT.., Direction::Left) => {
                return self.step_programme(ui, row - CONTENT, item, -1);
            }
            (CONTENT.., Direction::Right) => {
                return self.step_programme(ui, row - CONTENT, item, 1);
            }
            _ => return false,
        }

        true
    }

    pub(super) fn page_key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        if ui.global::<LiveTvData>().get_dialog() > 0 {
            return Some(self.dialog_key(ui, pressed));
        }

        let Some(Intent::Move(direction)) = pressed.routed().intent else {
            return None;
        };
        let handled = self.tab.get() == LiveTvTab::Guide
            && ui.global::<FocusState>().get_visible()
            && self.guide_move(ui, direction);

        handled.then_some(true)
    }

    pub(super) fn activate_focus(&self, ui: &AppWindow, focus: Focus) {
        let data = ui.global::<LiveTvData>();
        let row = focus.row.0 as i32;
        let item = focus::item_value(focus);

        match row {
            TABS => match item {
                WATCH_BANNER => self.tune(data.get_banner_channel()),
                REFRESH => self.refresh(),
                tab => self.select_tab(tab),
            },
            SHELF => self.programme(SHELF_START + item),
            NOW => self.jump_now(),
            DAYS => self.jump_day(item),
            _ => self.activate_content(&data, row - CONTENT, item),
        }
    }

    fn activate_content(&self, data: &LiveTvData<'_>, row: i32, item: i32) {
        match (self.tab.get(), item) {
            (LiveTvTab::Guide, PRIMARY) => self.tune(row),
            (LiveTvTab::Guide, SECONDARY) => self.favourite(row),
            (LiveTvTab::Guide, key) => {
                let cell = self
                    .guide
                    .borrow()
                    .as_ref()
                    .and_then(|guide| programme(guide, self.row_height(), row, key));

                if let Some(cell) = cell {
                    self.open_programme(cell.entry);
                }
            }
            (LiveTvTab::Channels, item) => {
                if let Some(channel) = data.get_lineup().row_data(row as usize) {
                    if item == PRIMARY {
                        self.tune(channel.index);
                    } else {
                        self.favourite(channel.index);
                    }
                }
            }
            (LiveTvTab::Recordings, PRIMARY) => self.play_recording(row),
            (LiveTvTab::Recordings, _) => self.remove_recording(row),
            (LiveTvTab::Rules, item) => self.rule(row, item == PRIMARY),
        }
    }

    pub(super) fn update_dialog_focus(&self, ui: &AppWindow) {
        let data = ui.global::<LiveTvData>();

        if data.get_dialog() == 0 {
            return;
        }

        let mut graph = self.dialog_focus.borrow_mut();

        graph.set_rows(dialog_rows(&data));
        graph.sync(ui);
    }

    pub(super) fn begin_dialog_focus(&self, ui: &AppWindow) {
        let data = ui.global::<LiveTvData>();
        let mut graph = self.dialog_focus.borrow_mut();

        let section = graph.content();

        graph.set_rows(dialog_rows(&data));
        graph.focus_on(Target::row(section, focus::row(CLOSE)));
        graph.sync(ui);
    }

    fn focused_option(&self, data: &LiveTvData<'_>) -> Option<crate::TvOptionRow> {
        let focus = self.dialog_focus.borrow().focus()?;

        (focus.row == focus::row(OPTIONS))
            .then(|| data.get_options().row_data(focus::item_index(focus)))
            .flatten()
    }

    fn stop_editing(&self, ui: &AppWindow) {
        ui.global::<LiveTvData>().set_edit_index(-1);
        ui.invoke_reclaim_keys();
    }

    pub(super) fn dialog_key(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let data = ui.global::<LiveTvData>();
        let intent = pressed.routed().intent;

        if ui.global::<FieldFocus>().get_editing() {
            match intent {
                Some(Intent::Back | Intent::Dismiss) => {
                    self.stop_editing(ui);
                    return true;
                }
                Some(Intent::Move(Direction::Up | Direction::Down)) => self.stop_editing(ui),
                _ => return false,
            }
        }

        if let Some(Intent::Move(direction @ (Direction::Left | Direction::Right))) = intent
            && ui.global::<FocusState>().get_visible()
            && let Some(option) = self.focused_option(&data)
            && option.kind == CHOICE_OPTION
        {
            self.cycle_option(&option, if direction == Direction::Left { -1 } else { 1 });
            return true;
        }

        let step = self.dialog_focus.borrow_mut().handle(ui, pressed);

        match step {
            Step::Activate(focus) => self.activate_dialog(ui, focus),
            Step::Back => self.close_dialog(),
            _ => {}
        }

        true
    }

    fn cycle_option(&self, option: &crate::TvOptionRow, step: i32) {
        let count = option.choices.row_count() as i32;

        if count > 0 {
            self.pick_option(option.index, (option.selected + step).rem_euclid(count));
        }
    }

    fn activate_dialog(&self, ui: &AppWindow, focus: Focus) {
        let data = ui.global::<LiveTvData>();
        let item = focus::item_value(focus);

        if data.get_dialog_busy() {
            return;
        }

        match focus.row.0 as i32 {
            CLOSE => self.close_dialog(),
            MODES => self.select_mode(item == 1),
            OPTIONS => {
                let Some(option) = self.focused_option(&data) else {
                    return;
                };

                match option.kind {
                    CHOICE_OPTION => self.cycle_option(&option, 1),
                    TEXT_OPTION => data.set_edit_index(option.index),
                    _ => self
                        .edit_option(option.index, if option.checked { "false" } else { "true" }),
                }
            }
            ACTIONS if item == 0 => self.watch_selected(),
            _ => self.save_dialog(),
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{
        ServerId, ServerItemId,
        live_tv::{ChannelEntry, ChannelKey, GuideRange, TvChannel},
    };

    use super::*;

    const HOUR: i64 = 3_600;
    const HOUR_WIDTH: f32 = 480.0;
    const ROW_HEIGHT: f32 = 60.0;

    fn guide() -> Guide {
        let server = ServerId::new("mock");
        let channels = (0..3)
            .map(|index| {
                let id = ServerItemId::new(index.to_string());

                ChannelEntry {
                    key: ChannelKey {
                        server: server.clone(),
                        channel: id.clone(),
                    },
                    channel: TvChannel {
                        id,
                        identifier: None,
                        name: "News".into(),
                        number: None,
                        logo: None,
                    },
                    favourite: false,
                }
            })
            .collect();
        let programmes = [(0, -1, 2), (0, 2, 3), (0, 9, 10), (1, 0, 12)]
            .map(|(channel, start, end)| DvrEntry {
                server: server.clone(),
                value: TvProgramme {
                    id: ServerItemId::new(format!("{channel}-{start}")),
                    channel: ServerItemId::new(channel.to_string()),
                    title: "Show".into(),
                    series: None,
                    summary: None,
                    airtime: GuideRange {
                        start: start * HOUR,
                        end: end * HOUR,
                    },
                    can_record_series: false,
                },
            })
            .to_vec();

        Guide::new(
            GuideRange {
                start: 0,
                end: 24 * HOUR,
            },
            channels,
            programmes,
            Vec::new(),
        )
    }

    #[test]
    fn cells_keep_their_full_span_and_a_key_that_survives_scrolling() {
        let guide = guide();
        let shown = cells(&guide, ROW_HEIGHT, 0, HOUR_WIDTH, HOUR_WIDTH * 2.0);
        let first = &shown[0];

        assert_eq!(shown.len(), 2);
        assert_eq!(
            first.rect,
            Rect::new(0.0, 0.0, HOUR_WIDTH * 2.0, ROW_HEIGHT)
        );
        assert_eq!(first.key, FIRST_PROGRAMME - HOUR as i32);

        let found = programme(&guide, ROW_HEIGHT, 0, first.key).unwrap();

        assert_eq!(found.entry.value.id, first.entry.value.id);
        assert!(programme(&guide, ROW_HEIGHT, 2, first.key).is_none());
    }

    #[test]
    fn vertical_steps_pick_the_programme_under_the_anchor() {
        let guide = guide();
        let row = cells(&guide, ROW_HEIGHT, 0, 0.0, HOUR_WIDTH * 12.0);

        let under = nearest(&row, HOUR_WIDTH * 2.5).unwrap();
        let gap = nearest(&row, HOUR_WIDTH * 8.0).unwrap();

        assert_eq!(under.entry.value.airtime.start, 2 * HOUR);
        assert_eq!(gap.entry.value.airtime.start, 9 * HOUR);
        assert!(nearest(&[], 0.0).is_none());
    }

    #[test]
    fn rows_surround_the_focused_programme_instead_of_the_viewport() {
        let guide = guide();
        let view = viewport(ROW_HEIGHT, HOUR_WIDTH * 15.0, 0.0, HOUR_WIDTH, ROW_HEIGHT);
        let key = programme_key(
            &guide,
            &cells(&guide, ROW_HEIGHT, 0, HOUR_WIDTH * 2.0, 10.0)[0]
                .entry
                .value,
        );

        let rows = guide_rows(&guide, view, Some((0, key)));

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, focus::row(CONTENT));
        assert!(rows[0].position(focus::key(key as usize)).is_some());
        assert_eq!(rows[0].items[0].key, focus::key(PRIMARY as usize));
        assert_eq!(rows[0].items[1].key, focus::key(SECONDARY as usize));
    }
}
