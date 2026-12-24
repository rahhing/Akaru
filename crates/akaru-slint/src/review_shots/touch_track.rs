use std::{sync::Arc, time::Duration};

use akaru_app::TrackerService;
use akaru_ids::{CatalogId, Dataset, Entry, EntryKind, Index};
use akaru_testkit::{Request, Response, Server};
use parking_lot::Mutex;
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone,
    theatre::EPISODES,
    watch::{open_series, play, sign_in},
};
use crate::{AccountsData, MyListsData, PageKind, VideoData, navigation::Page};

const ALONE: &str = "track";
const TOKEN: &str = "stand-in.eyJleHAiOjQxMDI0NDQ4MDB9.signature";
const VIEWER: &str = include_str!("../../../akaru-anilist/tests/fixtures/viewer.json");
const COLLECTION: &str = include_str!("../../../akaru-anilist/tests/fixtures/collection.json");
const TRACKERS: [(TrackerService, &str); 4] = [
    (TrackerService::Mal, "MyAnimeList"),
    (TrackerService::Trakt, "Trakt"),
    (TrackerService::Simkl, "Simkl"),
    (TrackerService::Mdblist, "MDBList"),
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

pub(super) type Changes = Arc<Mutex<Vec<Value>>>;

pub(super) fn first_entry() -> Value {
    let collection: Value = serde_json::from_str(COLLECTION).unwrap();
    let mut entry = collection["data"]["MediaListCollection"]["lists"][0]["entries"][0].clone();

    entry["status"] = json!("CURRENT");
    entry["progress"] = json!(0);
    entry["repeat"] = json!(0);
    entry["media"]["episodes"] = json!(EPISODES.len());
    entry
}

pub(super) fn list_answer(request: &Request, entry: &mut Value, changes: &Changes) -> Response {
    let request = request.json();
    let list = |entries: Value| {
        json!({"data": {"MediaListCollection": {
            "hasNextChunk": false,
            "lists": [{"name": "Watching", "isCustomList": false, "entries": entries}],
        }}})
    };

    let answer = match request["operationName"].as_str().unwrap_or_default() {
        "GetViewer" => serde_json::from_str(VIEWER).unwrap(),
        "AnimeCollection" => list(json!([entry])),
        "MangaCollection" => list(json!([])),
        "EntryByMedia" => json!({"data": {"MediaList": entry}}),
        "UpdateMediaListEntryProgress" | "SaveMediaListEntry" => {
            let change = request["variables"].clone();

            for part in ["progress", "repeat", "status"] {
                if let Some(value) = change.get(part) {
                    entry[part] = value.clone();
                }
            }
            changes.lock().push(change);

            json!({"data": {"SaveMediaListEntry": entry}})
        }
        _ => return Response::new(503, "{}"),
    };

    Response::new(200, answer.to_string())
}

fn tracker_answer(request: &Request) -> Response {
    let progress = json!({
        "id": 9,
        "title": "Harbour Lights",
        "num_episodes": EPISODES.len(),
        "my_list_status": {"status": "watching", "num_episodes_watched": 0},
    });

    match request.target.as_str() {
        target if target.starts_with("/mal/anime/9") => Response::new(200, progress.to_string()),
        target if target.contains("/users/") => Response::new(200, r#"{"data": [], "paging": {}}"#),
        _ => Response::new(200, "{}"),
    }
}

pub(super) fn connect_anilist(live: &Live) {
    let accounts = live.ui.global::<AccountsData>();

    live.session.router.open(Page::Accounts);
    live.until("the accounts", || live.ui.get_page() == PageKind::Accounts);
    live.rest();
    live.press_named("Paste a token instead");
    live.write("Token", TOKEN);
    live.press_named("Sign in");
    live.until("the AniList account", || accounts.get_signed_in());
    live.rest();
}

fn edits_an_entry(size: PhysicalSize) {
    let live = Live::new(size);
    let lists = live.ui.global::<MyListsData>();
    let changes = Changes::default();

    let list = live.session.runtime.block_on({
        let saved = changes.clone();
        let mut entry = first_entry();

        Server::start(move |request| list_answer(request, &mut entry, &saved))
    });

    live.app
        .tracking()
        .unwrap()
        .keep_anilist_at(list.base.clone())
        .unwrap();
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("My lists"));

    live.rest();
    live.take("live", "my-lists");
    live.until("the entry", || live.named("Fixture Anime").is_some());
    live.hold(
        live.named("Fixture Anime").unwrap().center(),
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
    live.until("the change on AniList", || !changes.lock().is_empty());
    live.until("the closed editor", || !lists.get_editing());

    let change = changes.lock()[0].clone();

    assert_eq!(change["mediaId"], json!(1));
    assert_eq!(change["completedAt"]["day"], json!(24));
}

fn progress_reaches_every_list(size: PhysicalSize) {
    let live = Live::new(size);
    let theatre = live.theatre();
    let accounts = live.ui.global::<AccountsData>();
    let video = live.ui.global::<VideoData>();
    let tracking = live.app.tracking().unwrap();
    let changes = Changes::default();

    let (list, trackers) = live.session.runtime.block_on(async {
        let saved = changes.clone();
        let mut entry = first_entry();

        let list = Server::start(move |request| list_answer(request, &mut entry, &saved)).await;
        let trackers = Server::start(tracker_answer).await;

        (list, trackers)
    });

    live.app.set_tracking_index(catalogue());
    tracking.keep_anilist_at(list.base.clone()).unwrap();
    for (service, _) in TRACKERS {
        let place = format!("{}{service:?}/", trackers.base).to_lowercase();

        tracking.keep_tracker_at(service, &place).unwrap();
    }

    sign_in(&live, &theatre);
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
    live.until("the change on AniList", || !changes.lock().is_empty());

    let heard = |place: &str| {
        trackers.requests().iter().any(|request| {
            let place = format!("/{place}/").to_lowercase();

            request.target.starts_with(&place) && request.method != "GET"
        })
    };

    for (service, name) in TRACKERS {
        live.until(name, || heard(&format!("{service:?}")));
    }

    let change = changes.lock()[0].clone();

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
