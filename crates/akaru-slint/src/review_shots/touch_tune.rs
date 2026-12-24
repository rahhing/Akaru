use std::time::Duration;

use akaru_app::SettingsTab;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone,
    theatre::{CHANNELS, PROGRAMMES},
    watch::sign_in,
};
use crate::{LiveTvData, PageKind, SettingsData, VideoData, navigation::Page};

const ALONE: &str = "tune";

fn watches_a_channel(size: PhysicalSize) {
    let live = Live::new(size);
    let theatre = live.theatre();
    let guide = live.ui.global::<LiveTvData>();
    let video = live.ui.global::<VideoData>();

    sign_in(&live, &theatre);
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
    live.press_named("Close");
    live.until("the closed sheet", || guide.get_dialog() == 0);
    live.press_named("Channels");
    live.until("the list of channels", || guide.get_tab() == 1);
    live.press_named(&format!("Watch {}", CHANNELS[0]));
    live.until("the channel", || {
        live.ui.get_page() == PageKind::Player && video.get_live() && video.get_status().is_empty()
    });
    live.live(Duration::from_secs(3));
    live.take("live", "channel");
    live.press_named("Back");
    live.until("the guide again", || live.ui.get_page() == PageKind::LiveTv);
    live.until("the tuner to be given back", || {
        theatre
            .reports()
            .iter()
            .any(|report| report.path == "/LiveStreams/Close")
    });

    assert!(theatre.unknown().is_empty(), "{:#?}", theatre.unknown());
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
