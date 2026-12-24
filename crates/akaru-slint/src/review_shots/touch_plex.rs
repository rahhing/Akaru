use akaru_stage::Service;
use slint::{ComponentHandle, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, play, press_control},
};
use crate::{PageKind, SignInData, SignInStep, VideoData, browser, navigation::Page};

const ALONE: &str = "plex";
const OPENING: u64 = 11_000;

pub(super) fn sign_in(live: &Live) {
    let step = || live.ui.global::<SignInData>().get_step();

    live.stage.welcome(&[Service::Plex]);
    live.start(Page::SignIn, PageKind::SignIn);
    live.press_named("Plex");
    live.until("the link in the browser", || {
        browser::OPENED
            .lock()
            .iter()
            .any(|link| link.contains("code=ABCD"))
    });
    live.wait(super::MOVEMENT);
    live.take("live", "plex-sign-in");
    live.until("the connection", || step() == SignInStep::Connected);
    live.wait(super::MOVEMENT);
    live.take("live", "plex-connected");
    live.press_named("Continue");
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();
    live.take("live", "plex-home");
}

fn watches_from_plex(size: PhysicalSize) {
    let live = Live::new(size);
    let video = live.ui.global::<VideoData>();

    sign_in(&live);
    open_series(&live);
    live.take("live", "plex-title");
    play(&live, 0);
    press_control(&live, "Pause");
    live.until("the pause", || video.get_paused());
    live.take("live", "plex-player");
    live.press_named("Skip intro");
    live.until("the end of the opening", || video.get_progress() > 0.28);
    press_control(&live, "Play");
    live.until("the film to go on", || !video.get_paused());
    press_control(&live, "Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session
        .runtime
        .block_on(live.session.router.flush_reports());

    let heard = live.stage.heard(Service::Plex);
    let last = heard
        .iter()
        .rfind(|heard| heard.path == "/:/timeline")
        .unwrap();

    assert_eq!(last.query["ratingKey"], "30");
    assert_eq!(last.query["state"], "stopped");
    assert!(last.query["time"].parse::<u64>().unwrap() > OPENING);

    live.was_understood_by(Service::Plex);
}

#[test]
fn an_episode_plays_from_plex_on_a_phone() {
    if runs_alone(ALONE, "an_episode_plays_from_plex_on_a_phone") {
        watches_from_plex(PHONE);
    }
}

#[test]
fn an_episode_plays_from_plex_on_a_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_plex_on_a_tablet") {
        watches_from_plex(TABLET);
    }
}

#[test]
fn an_episode_plays_from_plex_on_a_laid_tablet() {
    if runs_alone(ALONE, "an_episode_plays_from_plex_on_a_laid_tablet") {
        watches_from_plex(LAID_TABLET);
    }
}
