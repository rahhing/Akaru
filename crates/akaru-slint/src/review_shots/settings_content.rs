use std::time::Duration;

use akaru_app::settings::BingeSettings;
use slint::{
    ComponentHandle, Model, SharedString, platform::Key,
    private_unstable_api::re_exports::LogicalRect,
};
use tokio::runtime::Runtime;

use super::{
    Pump,
    find::{all_labelled, labelled},
    review_window,
    settings_shots::{dropdown_row, fixture},
};
use crate::{
    AppWindow, FieldFocus, FocusState, Look, SettingControl, SettingRow, SettingsData,
    SettingsPanel, Styles, TabForm, focus,
    keys::Pressed,
    pages::{
        Controller,
        settings::{SettingsController, present},
    },
    styles::STYLES,
};

const PAGE_TOP: f32 = 60.;
const CHOICE_PADDING: f32 = 16.;

fn rows(data: &SettingsData<'_>) -> Vec<SettingRow> {
    data.get_rows().iter().collect()
}

fn found(data: &SettingsData<'_>, pump: &Pump, query: &str) -> Vec<SharedString> {
    data.invoke_search_changed(query.into());
    pump.step();
    rows(data).into_iter().map(|row| row.id).collect()
}

#[test]
fn settings_search_understands_everyday_words() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    for (query, expected) in [
        ("dark mode", "appearance.theme"),
        ("light mode", "appearance.theme"),
        ("animations", "motion.reduce"),
        ("poster size", "appearance.media-card-size"),
        ("sidebar", "navigation.position"),
        ("spoilers", "appearance.hide-spoilers"),
        ("autoplay", "binge.next"),
        ("skip intro", "binge.intro"),
        ("black screen", "player.opengl"),
        ("video quality", "streaming.resolution"),
        ("4k", "streaming.resolution"),
        ("debrid", "streaming.account:0"),
        ("real-debrid", "streaming.account:1"),
        ("trackers", "sources.torrents"),
        ("nyaa", "sources.torrents"),
        ("marketplace", "streaming.extensions"),
        ("text size", "books.size"),
        ("rich presence", "discord"),
        ("cover art", "discord.cover-art"),
        ("subtitles", "shortcut:player.CycleSubtitle"),
        ("disk space", "downloads.free"),
        ("password", "open.accounts"),
        ("hotkeys", "shortcut:spotlight"),
        ("backup", "transfer.export"),
        ("restore", "transfer.import"),
        ("jellyfin", "open.servers"),
        ("remote", "link.remote"),
    ] {
        let hits = found(&data, &pump, query);

        assert!(hits.iter().any(|id| id == expected), "{query}: {hits:?}");
    }
}

#[test]
fn settings_search_puts_named_rows_before_whole_places() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    let backup = found(&data, &pump, "backup");
    let place = found(&data, &pump, "playback");

    assert!(backup.iter().all(|id| id.starts_with("transfer.")));
    assert!(place.iter().any(|id| id == "binge.intro"));
}

#[test]
fn a_found_setting_that_waits_for_a_switch_leads_to_that_switch() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    for (query, child, switch) in [
        ("cover art", "discord.cover-art", "discord"),
        ("remote control", "link.remote", "link.enabled"),
    ] {
        assert!(found(&data, &pump, query).iter().any(|id| id == child));

        data.invoke_action(child.into());
        pump.step();

        assert_eq!(data.get_highlight(), switch);
        assert!(rows(&data).iter().all(|row| row.id != child));
    }
}

fn landmark(ui: &AppWindow, row: &SettingRow) -> String {
    let theme = |group: usize| {
        let themes = ui.global::<SettingsData>().get_themes();
        let group = themes.row_data(group).unwrap();

        group.options.row_data(0).unwrap().name.into()
    };

    match row.kind {
        SettingControl::Styles => {
            let style = ui.global::<Styles>().get_options().row_data(0).unwrap();

            format!("{}, {}", style.name, style.line)
        }
        SettingControl::Themes if row.id == "appearance.theme" => theme(0),
        SettingControl::Themes => theme(1),
        SettingControl::Position => "Match the style".to_owned(),
        SettingControl::Accents => "Follow artwork colours".to_owned(),
        SettingControl::HomeItem => format!("Show {}", row.label),
        _ => row.label.to_string(),
    }
}

fn every_found_setting_is_brought_into_view(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let controller = SettingsController::open(&ui, &hub);
    let sidebar = labelled(&ui, "Search settings").max_x();
    let mut names = Vec::new();
    let mut lost = Vec::new();

    for panel in [
        SettingsPanel::Appearance,
        SettingsPanel::Home,
        SettingsPanel::Library,
        SettingsPanel::Player,
        SettingsPanel::Reading,
        SettingsPanel::Streaming,
        SettingsPanel::Sharing,
        SettingsPanel::Shortcuts,
        SettingsPanel::About,
    ] {
        data.invoke_select(panel);
        pump.run_for(Duration::from_millis(40));

        let name = data.get_heading();

        assert!(!names.contains(&name), "{name} is read twice");

        names.push(name);
    }

    for name in names {
        for id in found(&data, &pump, &name) {
            data.invoke_search_changed(name.clone());
            pump.step();
            data.invoke_action(id.clone());
            pump.run_for(Duration::from_millis(120));

            let marked = data.get_highlight();
            let rows = rows(&data);

            let Some(index) = rows.iter().position(|row| row.id == marked) else {
                lost.push(format!("{id} marks {marked:?}, which is not shown"));
                continue;
            };

            let places = all_labelled(&ui, &landmark(&ui, &rows[index]));
            let visible = places.iter().any(|place| {
                place.min_x() > sidebar && place.min_y() > PAGE_TOP && place.max_y() < height as f32
            });
            let (row, _) = place_of_focus(&controller);

            if !visible {
                lost.push(format!("{id} is out of view at {places:?}"));
            }
            if rows[index].kind != SettingControl::Information && row != index as i32 + 1 {
                lost.push(format!("{id} is row {}, the keys are on {row}", index + 1));
            }
        }
    }

    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn every_found_setting_is_brought_into_view_in_a_wide_window() {
    every_found_setting_is_brought_into_view(1440, 900);
}

#[test]
fn every_found_setting_is_brought_into_view_in_a_small_window() {
    every_found_setting_is_brought_into_view(1024, 640);
}

#[test]
fn a_skip_choice_made_in_the_player_survives_a_change_in_settings() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let profile = app.active_profile().unwrap().id;
    let mut preferences = app.playback_preferences().unwrap();

    hub.show(&ui, SettingsPanel::Player);
    preferences.auto_play_next = true;
    runtime
        .block_on(app.set_playback_preferences(profile, preferences))
        .unwrap();
    data.invoke_change("binge.intro".into(), "true".into());
    pump.run_for(Duration::from_millis(300));

    assert_eq!(
        app.settings().unwrap().player.binge,
        Some(BingeSettings {
            auto_skip_intro: true,
            auto_play_next: true,
            ..Default::default()
        })
    );

    hub.show(&ui, SettingsPanel::Player);

    assert!(
        rows(&data)
            .iter()
            .any(|row| row.id == "binge.next" && row.checked)
    );
}

#[test]
fn link_options_wait_for_the_link_switch() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let options = ["link.library", "link.remote", "link.open"];

    let shown = || {
        options
            .iter()
            .filter(|id| rows(&data).iter().any(|row| row.id == **id))
            .count()
    };

    hub.show(&ui, SettingsPanel::Sharing);

    assert_eq!(shown(), 0);

    data.invoke_change("link.enabled".into(), "true".into());
    pump.run_for(Duration::from_millis(300));

    assert_eq!(shown(), options.len());
}

fn press(ui: &AppWindow, controller: &SettingsController, id: &str, item: usize) {
    let row = rows(&ui.global::<SettingsData>())
        .iter()
        .position(|row| row.id == id)
        .unwrap();
    let target = {
        let focus = controller.focus().borrow();

        akaru_focus::Focus {
            row: focus::row(row as i32 + 1),
            item: focus::key(item),
            ..focus.focus().unwrap()
        }
    };

    assert!(controller.activate(ui, target));
}

#[test]
fn colour_fields_and_long_lists_open_without_a_pointer() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    data.invoke_change("more:theme".into(), "true".into());
    pump.run_for(Duration::from_millis(100));

    let controller = SettingsController::open(&ui, &hub);

    ui.global::<FocusState>().set_visible(true);
    controller.focus().borrow().sync(&ui);
    press(&ui, &controller, "appearance.custom-accent", 0);
    pump.step();

    assert!(ui.global::<FieldFocus>().get_editing());
    assert_eq!(data.get_opening(), "");

    data.set_accent_input("#336699".into());
    press(&ui, &controller, "appearance.custom-accent", 1);
    pump.run_for(Duration::from_millis(200));

    assert_eq!(
        app.settings().unwrap().appearance.accent,
        Some(akaru_app::settings::Rgb(0x33, 0x66, 0x99))
    );

    press(&ui, &controller, "appearance.custom-accent", 2);

    assert!(data.get_accent_picker_open());

    present(&ui, SettingsPanel::Sources, vec![dropdown_row()]);
    controller.rebuild(&ui);
    pump.step();
    press(&ui, &controller, "streaming.torrent-provider", 0);
    pump.step();

    assert_eq!(data.get_opening(), "");
}

fn place_of_focus(controller: &SettingsController) -> (i32, usize) {
    let focus = controller.focus().borrow().focus().unwrap();

    (focus.row.0 as i32, focus::item_index(focus))
}

fn steer(ui: &AppWindow, controller: &SettingsController, key: Key) {
    let pressed = Pressed::plain(SharedString::from(key));

    if controller.key(ui, &pressed).is_none() {
        controller.focus().borrow_mut().handle(ui, &pressed);
    }
}

#[test]
fn styles_come_first_and_are_walked_and_chosen_as_a_grid() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    hub.show(&ui, SettingsPanel::Appearance);
    pump.step();

    let first = rows(&data).remove(0);
    let styles = ui.global::<Styles>();
    let columns = styles.get_columns() as usize;

    assert_eq!(first.id, "appearance.style");
    assert_eq!(first.options.row_count(), STYLES.len());

    let controller = SettingsController::open(&ui, &hub);

    ui.global::<FocusState>().set_visible(true);
    steer(&ui, &controller, Key::RightArrow);

    assert_eq!(place_of_focus(&controller), (1, 0));

    steer(&ui, &controller, Key::RightArrow);
    steer(&ui, &controller, Key::DownArrow);

    assert_eq!(place_of_focus(&controller), (1, columns + 1));

    steer(&ui, &controller, Key::LeftArrow);

    assert_eq!(place_of_focus(&controller), (1, columns));

    press(&ui, &controller, "appearance.style", columns);
    pump.run_for(Duration::from_millis(200));

    assert_eq!(
        app.settings().unwrap().appearance.style,
        STYLES[columns].key
    );
    assert_eq!(styles.get_key(), STYLES[columns].key);

    steer(&ui, &controller, Key::LeftArrow);

    assert_eq!(place_of_focus(&controller).0, 0);
}

#[test]
fn underlined_choices_are_as_wide_as_their_names_and_end_with_the_switches() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(&ui, &runtime, directory.path());
    let largest = |label: &str, side: fn(&LogicalRect) -> f32| {
        all_labelled(&ui, label).iter().map(side).fold(0., f32::max)
    };

    hub.show(&ui, SettingsPanel::Player);

    for form in [TabForm::Line, TabForm::Word] {
        ui.global::<Look>().set_tabs(form);
        pump.run_for(Duration::from_millis(200));

        let long = largest("Match the style", LogicalRect::width);
        let short = largest("Islands", LogicalRect::width);
        let last = largest("Big type", LogicalRect::max_x);
        let switch = largest("Pause screen", LogicalRect::max_x);

        assert!(long > short + 20., "{form:?}: {long} and {short}");
        assert!(
            (last - CHOICE_PADDING - switch).abs() < 4.,
            "{form:?}: {last} and {switch}"
        );
    }
}
