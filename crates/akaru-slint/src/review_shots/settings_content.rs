use std::time::Duration;

use akaru_app::settings::BingeSettings;
use slint::{ComponentHandle, Model};
use tokio::runtime::Runtime;

use super::{review_window, settings_shots::fixture};
use crate::{SettingRow, SettingsData, SettingsPanel};

fn rows(data: &SettingsData<'_>) -> Vec<SettingRow> {
    data.get_rows().iter().collect()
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
