use akaru_stage::Service;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone, watch::connect};
use crate::{OnboardingData, PageKind, ProfilesData, Styles, navigation::Page};

const ALONE: &str = "begin";
const NAME: &str = "Robin";
const STYLE: &str = "Today";
const STYLE_KEY: &str = "today";

fn sets_up_the_app(size: PhysicalSize) {
    let live = Live::untouched(size);
    let setup = live.ui.global::<OnboardingData>();
    let at = |step: i32| setup.get_step() == step;

    live.stage.welcome(&[Service::Jellyfin]);
    live.start(Page::Home, PageKind::Onboarding);
    live.take("live", "welcome");
    live.press_named("Get started");
    live.until("the name", || at(1));
    live.write("Name", NAME);
    live.take("live", "setup-name");
    live.press_named("Continue");
    live.until("the styles", || at(2));
    live.wait(super::MOVEMENT);
    live.take("live", "setup-style");
    live.open_named(&live.starting(STYLE));
    live.until("the style", || {
        live.ui.global::<Styles>().get_key() == STYLE_KEY
    });
    live.press_named("Continue");
    live.until("AniList", || at(3));
    live.press_named("Skip for now");
    live.until("the media", || at(4));
    live.wait(super::MOVEMENT);

    assert!(live.named("Skip for now").is_some());

    live.press_named("Media server");
    live.until("the servers", || live.ui.get_page() == PageKind::SignIn);
    live.rest();
    connect(&live, Service::Jellyfin);
    live.until("the setup", || {
        live.ui.get_page() == PageKind::Onboarding && setup.get_servers().row_count() == 1
    });
    live.wait(super::MOVEMENT);
    live.take("live", "setup-media");
    live.press_named("Continue");
    live.until("the last step", || at(5));
    live.wait(super::MOVEMENT);
    live.take("live", "setup-end");
    live.press_named("Go to Home");
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();
    live.take("live", "first-home");

    assert_eq!(live.ui.global::<ProfilesData>().get_current().name, NAME);

    live.was_understood_by(Service::Jellyfin);
}

#[test]
fn the_app_is_set_up_on_a_phone() {
    if runs_alone(ALONE, "the_app_is_set_up_on_a_phone") {
        sets_up_the_app(PHONE);
    }
}

#[test]
fn the_app_is_set_up_on_a_tablet() {
    if runs_alone(ALONE, "the_app_is_set_up_on_a_tablet") {
        sets_up_the_app(TABLET);
    }
}

#[test]
fn the_app_is_set_up_on_a_laid_tablet() {
    if runs_alone(ALONE, "the_app_is_set_up_on_a_laid_tablet") {
        sets_up_the_app(LAID_TABLET);
    }
}
