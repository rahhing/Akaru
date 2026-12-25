use std::time::Duration;

use akaru_app::SettingsTab;
use akaru_stage::{
    Service,
    words::{CHANNELS, PROGRAMMES},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{press_control, sign_in},
};
use crate::{LiveTvData, PageKind, SettingsData, VideoData, navigation::Page};

const ALONE: &str = "tune";
const PULL: f32 = 180.0;

fn watches_a_channel(size: PhysicalSize) {
    let live = Live::new(size);
    let guide = live.ui.global::<LiveTvData>();
    let video = live.ui.global::<VideoData>();

    sign_in(&live, Service::Jellyfin);
    live.session
        .router
        .open(Page::Settings(SettingsTab::LiveTv));
    live.rest();

    assert!(live.ui.global::<SettingsData>().get_inside());

    live.press_named("Show Live TV");
    live.until("the switch", || live.ui.get_live_tv_enabled());
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Live TV"));

    live.until("the channels", || {
        guide.get_lineup().row_count() == CHANNELS.len()
    });
    live.rest();
    live.take("live", "live-tv");
    live.press_named(&live.starting(PROGRAMMES[0]));
    live.until("the programme", || guide.get_dialog() > 0);
    live.wait(super::MOVEMENT);
    live.take("live", "programme");
    if size == PHONE {
        let button = live.named("Record").unwrap();

        assert!(
            button.max_y() > size.height as f32 * 3.0 / 4.0,
            "{button:?}"
        );

        live.drag(live.grip(), 0.0, PULL);
    } else {
        live.press_named("Close");
    }
    live.until("the closed sheet", || guide.get_dialog() == 0);
    live.press_named("Channels");
    live.until("the list of channels", || guide.get_tab() == 1);
    live.press_named(&format!("Watch {}", CHANNELS[0]));
    live.until("the channel", || {
        live.ui.get_page() == PageKind::Player && video.get_live() && video.get_status().is_empty()
    });
    live.live(Duration::from_secs(3));
    live.take("live", "channel");
    press_control(&live, "Back");
    live.until("the guide again", || live.ui.get_page() == PageKind::LiveTv);
    live.until("the tuner to be given back", || {
        !live
            .told(Service::Jellyfin, "/LiveStreams/Close")
            .is_empty()
    });

    live.was_understood_by(Service::Jellyfin);
}

#[test]
fn a_channel_plays_on_a_phone() {
    if runs_alone(ALONE, "a_channel_plays_on_a_phone") {
        watches_a_channel(PHONE);
    }
}

#[test]
fn a_channel_plays_on_a_tablet() {
    if runs_alone(ALONE, "a_channel_plays_on_a_tablet") {
        watches_a_channel(TABLET);
    }
}

#[test]
fn a_channel_plays_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_channel_plays_on_a_laid_tablet") {
        watches_a_channel(LAID_TABLET);
    }
}
