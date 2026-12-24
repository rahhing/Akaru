use akaru_stage::{Service, words::EPISODES};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, sign_in},
};
use crate::{DownloadsData, PageKind, VideoData, navigation::Page};

const ALONE: &str = "save";

fn saved_card(live: &Live) -> Option<LogicalPoint> {
    live.placed_named("Delete saved copy")
        .map(|rect| LogicalPoint::new(live.size.width as f32 * 0.4, rect.center().y))
}

fn keeps_an_episode(size: PhysicalSize) {
    let live = Live::new(size);
    let downloads = live.ui.global::<DownloadsData>();
    let video = live.ui.global::<VideoData>();
    let fraction = || {
        downloads
            .get_queue()
            .iter()
            .map(|row| row.progress)
            .fold(0.0, f32::max)
    };

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    live.stage.send_slowly(true);
    live.find_by_scrolling("Download episode");
    live.press_named("Download episode");
    live.until("the ring", || {
        live.offered()
            .iter()
            .any(|name| name.ends_with("% · Open Downloads") && !name.starts_with("0%"))
    });
    live.take("live", "ring");

    live.session.router.open(Page::Home);
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();

    assert!(live.reach("Downloads"));

    live.until("the running download", || {
        live.ui.get_page() == PageKind::Downloads && fraction() > 0.2
    });
    live.rest();
    live.take("live", "downloads");
    live.stage.send_slowly(false);
    live.until("the saved episode", || {
        downloads.get_saved().row_count() == 1
    });
    live.press_named("Saved");
    live.rest();
    live.take("live", "saved");

    live.press_named("Offline mode");
    live.until("offline mode", || {
        downloads.get_offline_mode() && live.app.is_offline_mode()
    });
    live.stage.close(Service::Jellyfin);
    live.stage.forget();

    match live.named("Open") {
        Some(button) => live.press(button.center()),
        None => live.press(saved_card(&live).unwrap()),
    }
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.take("live", "offline-title");
    live.open_named(&format!("Play Episode 1, {}", EPISODES[0]));
    live.until("the saved film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.03
    });
    live.take("live", "offline-player");

    let asked = live.stage.heard(Service::Jellyfin);

    assert!(asked.is_empty(), "{asked:#?}");
}

#[test]
fn a_saved_episode_plays_without_the_server_on_a_phone() {
    if runs_alone(ALONE, "a_saved_episode_plays_without_the_server_on_a_phone") {
        keeps_an_episode(PHONE);
    }
}

#[test]
fn a_saved_episode_plays_without_the_server_on_a_tablet() {
    if runs_alone(
        ALONE,
        "a_saved_episode_plays_without_the_server_on_a_tablet",
    ) {
        keeps_an_episode(TABLET);
    }
}

#[test]
fn a_saved_episode_plays_without_the_server_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_saved_episode_plays_without_the_server_on_a_laid_tablet",
    ) {
        keeps_an_episode(LAID_TABLET);
    }
}
