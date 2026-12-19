use std::{path::PathBuf, time::Duration};

use akaru_app::{PresencePreferences, ProfileSettings};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel, platform::WindowEvent,
};

use super::{Shots, reading_art, reading_shots::manga_entry, review_window, still};
use crate::{
    ActionItem, DiscordData, EpisodeRow, PageKind, SettingsData, SettingsPanel, ShellLayout,
    TitleData, TitleHeader, WatchOrderData,
    navigation::RAIL_SETTINGS,
    pages::settings::{app_rows, heading},
};

#[test]
#[ignore = "renders both Discord privacy states into AKARU_REVIEW_SHOTS"]
fn review_discord_privacy_desktop() {
    capture_privacy(1440, 900);
}

#[test]
#[ignore = "renders both Discord privacy states into AKARU_REVIEW_SHOTS"]
fn review_discord_privacy_compact() {
    capture_privacy(1024, 640);
}

fn capture_privacy(width: u32, height: u32) {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());

    let (pump, ui, _context) = review_window(width, height);

    let shots = Shots {
        pump,
        ui,
        size: PhysicalSize::new(width, height),
        output,
    };
    let ui = &shots.ui;
    let discord = ui.global::<DiscordData>();

    let capture = |page: &str| {
        for (hidden, state) in [(false, "shared"), (true, "hidden")] {
            discord.set_hidden(hidden);
            shots.advance(Duration::from_secs(1));
            shots.take(&format!("{page}-incognito-{state}-{width}x{height}.png"));

            assert!(shots.pump.pixels.borrow().iter().any(|pixel| pixel.r > 128));
        }
    };

    ui.global::<ShellLayout>().set_reduced_motion(true);
    discord.set_enabled(true);
    ui.set_page(PageKind::Title);

    let title = ui.global::<TitleData>();

    title.set_header(TitleHeader {
        title: "Glass Harbor".into(),
        kind: "Anime".into(),
        format_line: "2025 · Adventure · 12 episodes".into(),
        synopsis: "A young sailor returns to a floating town in search of a missing expedition."
            .into(),
        cover: reading_art(90),
        banner: still(180),
        banner_url: "fixture".into(),
        playable: true,
        play_label: "Play".into(),
        in_library: true,
        ..Default::default()
    });
    title.set_actions(ModelRc::new(VecModel::from(
        [
            (2, "Mark watched"),
            (3, "Add to list"),
            (4, "Download"),
            (31, "Auto download"),
            (7, "Watch together"),
        ]
        .map(|(key, label)| ActionItem {
            key,
            label: label.into(),
            enabled: true,
            ..Default::default()
        })
        .to_vec(),
    )));
    title.set_episodes(ModelRc::new(VecModel::from(
        (1..=6)
            .map(|number| EpisodeRow {
                key: number,
                number,
                title: format!("Episode {number}").into(),
                playable: true,
                length: "24m".into(),
                thumbnail: still(30 * number as u8),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    title.set_can_alert(true);
    ui.global::<WatchOrderData>().set_enabled(true);
    capture("title");

    ui.set_rail_current(9);
    ui.set_menu_current(5);
    manga_entry(&shots, "The Star Cartographer", reading_art(90));
    capture("manga");

    let settings = ui.global::<SettingsData>();
    let (heading, description) = heading(SettingsPanel::App);
    let preferences = PresencePreferences {
        discord: true,
        ..Default::default()
    };
    let rows = app_rows(&ProfileSettings::default(), preferences);

    ui.set_rail_current(RAIL_SETTINGS);
    ui.set_menu_current(-1);
    ui.set_page(PageKind::Settings);
    settings.set_panel(SettingsPanel::App);
    settings.set_heading(heading.into());
    settings.set_description(description.into());
    settings.set_rows(ModelRc::new(VecModel::from(rows)));
    shots.advance(Duration::from_secs(1));
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(width as f32 * 0.7, height as f32 * 0.6),
        delta_x: 0.0,
        delta_y: -1000.0,
    });
    shots.take(&format!("discord-settings-{width}x{height}.png"));
}
