use akaru_app::SettingsTab;
use akaru_stage::{
    Service,
    words::{SEERR_PASSWORD, SEERR_USER, WISH},
};
use serde_json::json;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone};
use crate::{PageKind, SeerrData, navigation::Page};

const ALONE: &str = "ask";

fn asks_for_a_season(size: PhysicalSize) {
    let live = Live::new(size);
    let seerr = live.ui.global::<SeerrData>();
    let asked = || live.told(Service::Seerr, "/api/v1/request");

    live.stage.welcome(&[Service::Seerr]);
    live.start(Page::Settings(SettingsTab::Requests), PageKind::Settings);
    live.write("Server address", &Service::Seerr.address());
    live.press_named("Check");
    live.until("the ways to sign in", || {
        seerr.get_methods().row_count() > 0
    });
    live.wait(super::MOVEMENT);

    let who = seerr.get_identity_label().to_string();

    live.write(&who, SEERR_USER);
    live.write("Password", SEERR_PASSWORD);
    live.take("live", "seerr-sign-in");
    live.press_named("Connect");
    live.until("the connection", || seerr.get_connected());
    live.rest();
    live.take("live", "seerr");
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Discover"));

    live.rest();
    live.press_named(&live.starting("AniList"));
    live.press_named("Movies & TV");
    live.until("the shelves", || seerr.get_rails().row_count() > 0);
    live.rest();
    live.take("live", "seerr-shelves");
    live.open_named(&live.starting(WISH));
    live.until("the sheet", || {
        seerr.get_sheet_open() && !seerr.get_sheet_loading()
    });
    live.wait(super::MOVEMENT);
    if !seerr.get_sheet_requestable() {
        live.press_named("Season 2");
    }
    live.until("the button", || seerr.get_sheet_requestable());
    live.take("live", "seerr-sheet");
    live.press_named(&seerr.get_sheet_submit_label());
    live.until("the request", || !asked().is_empty());

    let request = &asked()[0].body;

    assert_eq!(request["mediaId"], 1399);
    assert_eq!(request["seasons"], json!([2]));
}

#[test]
fn a_season_is_requested_on_a_phone() {
    if runs_alone(ALONE, "a_season_is_requested_on_a_phone") {
        asks_for_a_season(PHONE);
    }
}

#[test]
fn a_season_is_requested_on_a_tablet() {
    if runs_alone(ALONE, "a_season_is_requested_on_a_tablet") {
        asks_for_a_season(TABLET);
    }
}

#[test]
fn a_season_is_requested_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_season_is_requested_on_a_laid_tablet") {
        asks_for_a_season(LAID_TABLET);
    }
}
