use std::{
    cell::{Cell, RefCell},
    num::NonZeroUsize,
    rc::Rc,
};

use akaru_focus::{Direction, Flow, Focus, Intent, Row, Target};
use slint::{ComponentHandle, Model};

use super::{SECTION_ORDER, SettingsHub, sections::shown};
use crate::{
    AppWindow, FieldFocus, FocusState, Ids, NavigationEdge, SettingControl, SettingRow,
    SettingsData, SettingsPanel, Styles,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    pages::{Controller, read_aloud},
};

pub struct SettingsController {
    hub: Rc<SettingsHub>,
    focus: RefCell<PageFocus>,
    awaits_its_control: Cell<bool>,
}

fn row_id(index: usize) -> akaru_focus::RowId {
    focus::row(index as i32 + 1)
}

fn row_index(focus: Focus) -> Option<usize> {
    (focus.row.0 as usize).checked_sub(1)
}

const SEGMENT_LIMIT: usize = 4;
const FINE_STEPS: usize = 40;
const COARSE_STEP: usize = 5;
const THEME_COLUMNS: usize = 5;

fn opens_list(row: &SettingRow) -> bool {
    row.options.row_count() > SEGMENT_LIMIT
}

fn stepped(selected: usize, count: usize, forward: bool) -> usize {
    let step = if count > FINE_STEPS { COARSE_STEP } else { 1 };

    if forward {
        ((selected / step + 1) * step).min(count.saturating_sub(1))
    } else {
        selected.div_ceil(step).saturating_sub(1) * step
    }
}

fn columns(ui: &AppWindow, row: &SettingRow) -> Option<NonZeroUsize> {
    NonZeroUsize::new(match row.kind {
        SettingControl::Styles => ui.global::<Styles>().get_columns() as usize,
        SettingControl::Themes => THEME_COLUMNS,
        _ => 0,
    })
}

fn focus_count(data: &SettingsData<'_>, row: &SettingRow) -> usize {
    match row.kind {
        SettingControl::Information => 0,
        SettingControl::Choice if opens_list(row) => 1,
        SettingControl::Choice | SettingControl::Styles => row.options.row_count(),
        SettingControl::Amount => 2,
        SettingControl::HomeItem | SettingControl::CustomColour => 3,
        SettingControl::Position => 5,
        SettingControl::Accents => data.get_accents().row_count() + 1,
        SettingControl::Themes => {
            let first = row.id == "appearance.theme";
            data.get_themes()
                .iter()
                .enumerate()
                .filter(|(index, _)| (*index == 0) == first)
                .map(|(_, group)| group.options.row_count())
                .sum()
        }
        _ => 1,
    }
}

fn saved_choice(row: &SettingRow) -> Option<usize> {
    let spread_out = match row.kind {
        SettingControl::Choice => !opens_list(row),
        SettingControl::Styles => true,
        _ => false,
    };

    spread_out.then_some(row.selected as usize)
}

impl SettingsController {
    pub fn open(ui: &AppWindow, hub: &Rc<SettingsHub>) -> Rc<Self> {
        let controller = Rc::new(Self {
            hub: hub.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_settings()),
                Exit::ToRail,
            )),
            awaits_its_control: Cell::new(false),
        });

        *hub.controller.borrow_mut() = Rc::downgrade(&controller);
        controller.rebuild(ui);

        let data = ui.global::<SettingsData>();
        let target = data.get_highlight();
        let mut focus = controller.focus.borrow_mut();

        let content = focus.content();
        let initial = data
            .get_rows()
            .iter()
            .position(|row| row.id == target)
            .map_or_else(
                || {
                    Target::item(
                        content,
                        focus::row(0),
                        focus::key(data.get_section_index() as usize),
                    )
                },
                |index| Target::item(content, row_id(index), focus::key(0)),
            );

        focus.prefer(initial);
        drop(focus);
        controller
    }

    pub(crate) fn rebuild(&self, ui: &AppWindow) {
        let data = ui.global::<SettingsData>();
        let links = Row::new(
            focus::row(0),
            Flow::Vertical,
            focus::indexed(SECTION_ORDER.len()),
        );
        let rows: Vec<SettingRow> = data.get_rows().iter().collect();

        let controls = rows.iter().enumerate().map(|(index, row)| {
            let count = if row.kind == SettingControl::Result || shown(&rows, row) {
                focus_count(&data, row)
            } else {
                0
            };

            let flow = columns(ui, row).map_or(Flow::Horizontal, |columns| Flow::Grid { columns });

            Row::new(row_id(index), flow, focus::indexed(count))
        });
        let mut focus = self.focus.borrow_mut();

        if focus.set_rows(std::iter::once(links).chain(controls)) {
            focus.sync(ui);
        }
        drop(focus);

        if self.awaits_its_control.get() {
            self.arrive(ui);
        }
    }

    fn enter_rows_at_saved_choices(&self, data: &SettingsData<'_>) {
        let mut focus = self.focus.borrow_mut();

        for (index, row) in data.get_rows().iter().enumerate() {
            if let Some(choice) = saved_choice(&row) {
                focus.remember_item(row_id(index), choice);
            }
        }
    }

    fn move_to(&self, ui: &AppWindow, row: akaru_focus::RowId, item: usize) {
        let mut focus = self.focus.borrow_mut();

        let target = Target::item(focus.content(), row, focus::key(item));

        focus.focus_on(target);
        focus.sync(ui);
    }

    pub(super) fn arrive(&self, ui: &AppWindow) {
        let data = ui.global::<SettingsData>();
        let target = data.get_highlight();

        let marked = data
            .get_rows()
            .iter()
            .enumerate()
            .find(|(_, row)| row.id == target);
        let still_without_a_control = marked
            .as_ref()
            .is_some_and(|(_, row)| focus_count(&data, row) == 0);

        self.awaits_its_control.set(still_without_a_control);
        if let Some((index, row)) = marked.filter(|_| !still_without_a_control) {
            self.move_to(ui, row_id(index), saved_choice(&row).unwrap_or(0));
        }
    }

    pub(super) fn follow_home(&self, ui: &AppWindow, from: usize, to: usize) {
        let current = self.focus.borrow().focus();
        let first = ui
            .global::<SettingsData>()
            .get_rows()
            .iter()
            .position(|row| row.kind == SettingControl::HomeItem);

        if let Some(current) = current
            && let Some(first) = first
            && row_index(current) == Some(first + from)
            && current.section == self.focus.borrow().content()
        {
            self.move_to(ui, row_id(first + to), focus::item_index(current));
        }
    }

    fn activate_row(&self, ui: &AppWindow, row: SettingRow, item: usize) {
        let data = ui.global::<SettingsData>();
        match row.kind {
            SettingControl::Toggle | SettingControl::Disclosure => {
                self.hub
                    .change(ui, &row.id, if row.checked { "false" } else { "true" });
            }
            SettingControl::Choice if opens_list(&row) => data.set_opening(row.id),
            SettingControl::Choice | SettingControl::Styles | SettingControl::Amount => {
                let index = if row.kind == SettingControl::Amount {
                    stepped(row.selected as usize, row.options.row_count(), item == 1)
                } else {
                    item
                };
                if let Some(value) = row.options.row_data(index) {
                    self.hub.change(ui, &row.id, &value);
                }
            }
            SettingControl::HomeItem => {
                let Some(index) = row
                    .id
                    .strip_prefix("home.section:")
                    .and_then(|s| s.parse::<usize>().ok())
                else {
                    return;
                };
                match item {
                    0 => self.hub.move_home(ui, index, index.saturating_sub(1)),
                    1 => self.hub.move_home(ui, index, index + 1),
                    _ => self
                        .hub
                        .change(ui, &row.id, if row.checked { "false" } else { "true" }),
                }
            }
            SettingControl::Themes => {
                let first = row.id == "appearance.theme";
                let theme = data
                    .get_themes()
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| (*index == 0) == first)
                    .flat_map(|(_, group)| group.options.iter().collect::<Vec<_>>())
                    .nth(item);
                if let Some(theme) = theme {
                    data.invoke_select_theme(theme.id);
                }
            }
            SettingControl::Accents => {
                data.invoke_select_accent(
                    data.get_accents()
                        .row_data(item)
                        .map(|colour| colour.hex)
                        .unwrap_or_default(),
                );
            }
            SettingControl::Position => {
                let edges = [
                    NavigationEdge::Top,
                    NavigationEdge::Left,
                    NavigationEdge::Right,
                    NavigationEdge::Bottom,
                ];
                match item.checked_sub(1) {
                    None => data.invoke_select_style_navigation(),
                    Some(place) => {
                        if let Some(edge) = edges.get(place) {
                            data.invoke_select_edge(*edge);
                        }
                    }
                }
            }
            SettingControl::CustomColour => {
                let background = row.id == "appearance.background";

                match (item, background) {
                    (0, _) => data.set_opening(row.id),
                    (1, true) => data.invoke_select_background(data.get_background_input()),
                    (1, false) => data.invoke_select_accent(data.get_accent_input()),
                    (_, true) => {
                        data.set_background_picker_open(!data.get_background_picker_open());
                    }
                    (_, false) => data.set_accent_picker_open(!data.get_accent_picker_open()),
                }
            }
            SettingControl::Result => self.hub.jump(ui, row),
            SettingControl::Button => self.hub.action(ui, &row.id),
            SettingControl::Information => {}
        }
    }
}

impl Controller for SettingsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let data = ui.global::<SettingsData>();
        let item = focus::item_index(focus);

        if let Some(index) = row_index(focus) {
            if let Some(row) = data.get_rows().row_data(index)
                && !data.get_working()
            {
                self.activate_row(ui, row, item);
            }
        } else if let Some(&panel) = SECTION_ORDER.get(item) {
            data.invoke_select(panel);
        }
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        self.awaits_its_control.set(false);

        if let Some(handled) = self.hub.key(ui, pressed) {
            return Some(handled);
        }

        let data = ui.global::<SettingsData>();

        if data.get_torrent_client_edit()
            || data.get_streaming_login()
            || !data.get_license().is_empty()
        {
            if matches!(
                pressed.routed().intent,
                Some(Intent::Dismiss | Intent::Back)
            ) {
                data.set_license("".into());
                data.set_streaming_login(false);
                data.set_streaming_api_key("".into());
                data.invoke_cancel_streaming_link();
                data.set_torrent_client_edit(false);
                data.set_torrent_client_password("".into());
                ui.invoke_reclaim_keys();
                return Some(true);
            }
            return Some(false);
        }
        if (pressed.modifiers.control || pressed.modifiers.meta)
            && pressed.text.eq_ignore_ascii_case("f")
        {
            data.set_focus_search(data.get_focus_search().wrapping_add(1));
            return Some(true);
        }

        let intent = pressed.routed().intent?;

        if data.get_searching() && matches!(intent, Intent::Back | Intent::Dismiss) {
            self.hub.search(ui, "");
            ui.invoke_reclaim_keys();
            return Some(true);
        }
        if data.get_panel() == SettingsPanel::Requests && !data.get_searching() {
            return None;
        }

        let current = self.focus.borrow().focus()?;
        let visible = ui.global::<FocusState>();
        let editing = ui.global::<FieldFocus>().get_editing();

        if editing && data.get_searching() && intent == Intent::Move(Direction::Down) {
            ui.invoke_reclaim_keys();
            visible.set_visible(true);
            self.move_to(ui, row_id(0), 0);
            return Some(true);
        }
        if editing || !visible.get_visible() || current.section != self.focus.borrow().content() {
            return None;
        }

        let item = focus::item_index(current);

        if matches!(intent, Intent::Move(Direction::Up | Direction::Down)) {
            self.enter_rows_at_saved_choices(&data);
        }

        if let Some(index) = row_index(current) {
            let leading = data
                .get_rows()
                .row_data(index)
                .and_then(|row| columns(ui, &row))
                .map_or(item, |columns| item % columns);

            if matches!(intent, Intent::Move(Direction::Left)) && leading == 0
                || matches!(intent, Intent::Back | Intent::Dismiss)
            {
                self.move_to(ui, focus::row(0), data.get_section_index() as usize);
                return Some(true);
            }
            if pressed.modifiers.control
                && let Intent::Move(direction @ (Direction::Up | Direction::Down)) = intent
                && let Some(row) = data.get_rows().row_data(index)
                && row.kind == SettingControl::HomeItem
            {
                self.activate_row(ui, row, usize::from(direction == Direction::Down));
                return Some(true);
            }
        } else if intent == Intent::Move(Direction::Right) {
            if item != data.get_section_index() as usize {
                data.invoke_select(SECTION_ORDER[item]);
            } else if let Some((index, row)) = data
                .get_rows()
                .iter()
                .enumerate()
                .find(|(_, row)| focus_count(&data, row) != 0)
            {
                self.move_to(ui, row_id(index), saved_choice(&row).unwrap_or_default());
            }
            return Some(true);
        }
        None
    }

    fn leave(&self) {
        read_aloud::leave(&self.hub.ctx);
        if let Some(ui) = self.hub.ctx.ui.upgrade() {
            self.hub.stop_recording(&ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn long_sliders_move_in_steps_that_land_on_round_values() {
        for (selected, forward, expected) in [
            (40, true, 45),
            (40, false, 35),
            (43, true, 45),
            (43, false, 40),
            (2, false, 0),
            (0, false, 0),
            (98, true, 100),
            (100, true, 100),
        ] {
            assert_eq!(stepped(selected, 101, forward), expected);
        }
    }

    #[test]
    fn short_sliders_move_one_choice_and_stop_at_the_ends() {
        for (selected, forward, expected) in
            [(0, false, 0), (0, true, 1), (3, false, 2), (5, true, 5)]
        {
            assert_eq!(stepped(selected, 6, forward), expected);
        }
    }
}
