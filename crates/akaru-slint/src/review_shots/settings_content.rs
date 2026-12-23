use std::time::Duration;

use akaru_app::settings::BingeSettings;
use slint::{ComponentHandle, Model, SharedString};
use tokio::runtime::Runtime;

use super::{Pump, review_window, settings_shots::fixture};
use crate::{SettingRow, SettingsData, SettingsPanel};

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
    let torrents = found(&data, &pump, "torrent");

    assert!(backup.iter().all(|id| id.starts_with("transfer.")));
    assert!(place.iter().any(|id| id == "binge.intro"));
    assert!(!torrents.iter().any(|id| id == "streaming.show-torrents"));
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

#[test]
fn every_found_setting_opens_on_a_marked_row() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let mut names = Vec::new();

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
        names.push(data.get_heading());
    }

    for name in names {
        for id in found(&data, &pump, &name) {
            data.invoke_search_changed(name.clone());
            data.invoke_action(id.clone());

            let highlight = data.get_highlight();

            assert!(
                rows(&data).iter().any(|row| row.id == highlight),
                "{id} opened on {highlight:?}"
            );
        }
    }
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
