use std::{sync::Arc, time::Duration};

use akaru_ids::{CatalogId, Dataset, Entry, EntryKind, Index};
use akaru_stage::{
    Service,
    words::{ANILIST_TOKEN, ANIME, EPISODES},
};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone,
    watch::{open_series, play, sign_in},
};
use crate::{AccountsData, MyListsData, PageKind, VideoData, navigation::Page};

const ALONE: &str = "track";
const TRACKERS: [(&str, &str); 4] = [
    ("api.myanimelist.net", "MyAnimeList"),
    ("api.trakt.tv", "Trakt"),
    ("api.simkl.com", "Simkl"),
    ("api.mdblist.com", "MDBList"),
];

fn catalogue() -> Arc<Index> {
    Arc::new(
        Dataset::new(
            vec![Entry {
                ids: vec![
                    CatalogId::AniList(1),
                    CatalogId::MyAnimeList(9),
                    CatalogId::TvdbSeries(42),
                ],
                kind: EntryKind::Tv,
                tvdb_season: Some(1),
                ..Entry::default()
            }],
            Vec::new(),
        )
        .index(),
    )
}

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

pub(super) fn connect_anilist(live: &Live) {
    let accounts = live.ui.global::<AccountsData>();

    live.stage.welcome(&[Service::AniList]);
    live.session.router.open(Page::Accounts);
    live.until("the accounts", || live.ui.get_page() == PageKind::Accounts);
    live.rest();
    live.press_named("Paste a token instead");
    live.write("Token", ANILIST_TOKEN);
    live.press_named("Sign in");
    live.until("the AniList account", || accounts.get_signed_in());
    live.rest();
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

    live.stage.welcome(&[Service::Trackers]);
    live.app.set_tracking_index(catalogue());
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

    assert_eq!(connected, TRACKERS.map(|(_, name)| name));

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
    live.press_named("Back");
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.until("the change on AniList", || !changes(&live).is_empty());

    for (host, name) in TRACKERS {
        live.until(name, || {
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
