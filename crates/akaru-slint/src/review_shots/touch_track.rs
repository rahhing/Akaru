use std::time::Duration;

use akaru_app::ANILIST_LOOPBACK_URL;
use akaru_stage::{
    Service,
    words::{ANILIST_TOKEN, ANIME, EPISODES},
};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};
use url::Url;

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, play, press_control, sign_in},
};
use crate::{AccountsData, MyListsData, PageKind, VideoData, browser, navigation::Page};

const ALONE: &str = "track";
const TRACKERS: [&str; 4] = ["MyAnimeList", "Trakt", "Simkl", "MDBList"];
const TOLD_BY_SERIES: [&str; 3] = ["api.trakt.tv", "api.simkl.com", "api.mdblist.com"];

fn changes(live: &Live) -> Vec<Value> {
    live.told(Service::AniList, "/")
        .into_iter()
        .filter(|heard| {
            matches!(
                heard.body["operationName"].as_str(),
                Some("SaveMediaListEntry" | "UpdateMediaListEntryProgress")
            )
        })
        .map(|heard| heard.body["variables"].clone())
        .collect()
}

fn open_accounts(live: &Live) {
    live.stage.welcome(&[Service::AniList]);
    live.session.router.open(Page::Accounts);
    live.until("the accounts", || live.ui.get_page() == PageKind::Accounts);
    live.rest();
}

pub(super) fn connect_anilist(live: &Live) {
    let accounts = live.ui.global::<AccountsData>();

    open_accounts(live);
    live.press_named("Paste a token instead");
    live.write("Token", ANILIST_TOKEN);
    live.press_named("Sign in");
    live.until("the AniList account", || accounts.get_signed_in());
    live.rest();
}

fn approve_in_the_browser(live: &Live, link: &str) {
    let browser = reqwest::Client::new();
    let place = akaru_net::place_of(link.parse().unwrap());

    live.session.runtime.block_on(async {
        let page = browser.get(place).send().await.unwrap();
        let page = page.text().await.unwrap();
        let answer = page
            .split('"')
            .find(|part| part.starts_with(ANILIST_LOOPBACK_URL))
            .unwrap();
        let (waiting, words) = answer.split_once('#').unwrap();
        let waiting: Url = waiting.parse().unwrap();
        let told = waiting.join("/anilist/token").unwrap();

        let shown = browser.get(waiting).send().await.unwrap();
        let heard = browser
            .post(told)
            .body(words.to_owned())
            .send()
            .await
            .unwrap();

        assert!(shown.status().is_success());
        assert!(heard.status().is_success());
    });
}

fn connects_through_the_browser(size: PhysicalSize) {
    let live = Live::new(size);
    let accounts = live.ui.global::<AccountsData>();
    let asked = || browser::OPENED.lock().first().cloned();

    open_accounts(&live);
    live.press_named("Connect AniList");
    live.until("the page of AniList", || asked().is_some());
    live.rest();
    live.take("live", "anilist-waiting");

    approve_in_the_browser(&live, &asked().unwrap());
    live.until("the AniList account", || accounts.get_signed_in());
    live.rest();
    live.take("live", "anilist-connected");

    live.was_understood_by(Service::AniList);
}

fn edits_an_entry(size: PhysicalSize) {
    let live = Live::new(size);
    let lists = live.ui.global::<MyListsData>();

    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("My lists"));

    live.rest();
    live.take("live", "my-lists");
    live.until("the entry", || live.named(ANIME[0]).is_some());
    live.hold(
        live.named(ANIME[0]).unwrap().center(),
        Duration::from_millis(650),
    );
    live.press_named("List options…");
    live.until("the menu", || lists.get_menu_open());
    live.press_named("Edit list entry");
    live.until("the editor", || lists.get_editing());
    live.wait(super::MOVEMENT);
    live.take("live", "list-editor");
    live.write("Finish date", "2026-12-24");
    live.press_named("Save changes");
    live.until("the change on AniList", || !changes(&live).is_empty());
    live.until("the closed editor", || !lists.get_editing());

    let change = changes(&live)[0].clone();

    assert_eq!(change["mediaId"], json!(1));
    assert_eq!(change["completedAt"]["day"], json!(24));
}

fn progress_reaches_every_list(size: PhysicalSize) {
    let live = Live::new(size);
    let accounts = live.ui.global::<AccountsData>();
    let video = live.ui.global::<VideoData>();

    live.stage.welcome(&[Service::Numbers, Service::Trackers]);
    live.app
        .tracking()
        .unwrap()
        .sign_in_to_every_tracker()
        .unwrap();
    sign_in(&live, Service::Jellyfin);
    connect_anilist(&live);
    live.take("live", "accounts");

    let connected: Vec<_> = accounts
        .get_trackers()
        .iter()
        .map(|tracker| tracker.title.to_string())
        .collect();

    assert_eq!(connected, TRACKERS);

    live.session.router.open(Page::Home);
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();
    open_series(&live);
    play(&live, 0);
    video.invoke_seek_to(0.8);
    live.until("the next episode card", || {
        video.get_progress() > 0.86 && !video.get_up_next().is_empty()
    });
    live.press_named("Play now");
    live.until("the second episode", || {
        video.get_episode_title() == EPISODES[1]
    });
    press_control(&live, "Back");
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.until("the change on AniList", || !changes(&live).is_empty());

    for host in TOLD_BY_SERIES {
        live.until(host, || {
            live.stage
                .heard(Service::Trackers)
                .iter()
                .any(|heard| heard.host == host && heard.method != "GET")
        });
    }

    let change = changes(&live)[0].clone();

    assert_eq!(change["mediaId"], json!(1));
    assert_eq!(change["progress"], json!(1));
}

#[test]
fn anilist_is_connected_in_the_browser_on_a_phone() {
    if runs_alone(ALONE, "anilist_is_connected_in_the_browser_on_a_phone") {
        connects_through_the_browser(PHONE);
    }
}

#[test]
fn anilist_is_connected_in_the_browser_on_a_tablet() {
    if runs_alone(ALONE, "anilist_is_connected_in_the_browser_on_a_tablet") {
        connects_through_the_browser(TABLET);
    }
}

#[test]
fn anilist_is_connected_in_the_browser_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "anilist_is_connected_in_the_browser_on_a_laid_tablet",
    ) {
        connects_through_the_browser(LAID_TABLET);
    }
}

#[test]
fn watching_on_a_phone_reaches_anilist_and_the_trackers() {
    if runs_alone(
        ALONE,
        "watching_on_a_phone_reaches_anilist_and_the_trackers",
    ) {
        progress_reaches_every_list(PHONE);
    }
}

#[test]
fn watching_on_a_tablet_reaches_anilist_and_the_trackers() {
    if runs_alone(
        ALONE,
        "watching_on_a_tablet_reaches_anilist_and_the_trackers",
    ) {
        progress_reaches_every_list(TABLET);
    }
}

#[test]
fn watching_on_a_laid_tablet_reaches_anilist_and_the_trackers() {
    if runs_alone(
        ALONE,
        "watching_on_a_laid_tablet_reaches_anilist_and_the_trackers",
    ) {
        progress_reaches_every_list(LAID_TABLET);
    }
}

#[test]
fn a_list_entry_is_edited_on_a_phone() {
    if runs_alone(ALONE, "a_list_entry_is_edited_on_a_phone") {
        edits_an_entry(PHONE);
    }
}

#[test]
fn a_list_entry_is_edited_on_a_tablet() {
    if runs_alone(ALONE, "a_list_entry_is_edited_on_a_tablet") {
        edits_an_entry(TABLET);
    }
}

#[test]
fn a_list_entry_is_edited_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_list_entry_is_edited_on_a_laid_tablet") {
        edits_an_entry(LAID_TABLET);
    }
}
