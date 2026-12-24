use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use akaru_app::{App, MemorySecretStore};
use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use slint::{ComponentHandle, PhysicalSize};
use tokio::net::TcpListener;
use url::Url;

use super::{
    Live, PHONE, TABLET, config, runs_alone,
    theatre::{EPISODES, FILM, LENGTH, SERIES, gallery, make_clip, part_of},
    watch::{open_series, play},
};
use crate::{PageKind, SignInData, SignInStep, VideoData, browser, navigation::Page, ui_runtime};

const ALONE: &str = "plex";
const SERVER: &str = "Screening Room";
const ACCOUNT_TOKEN: &str = "test-token";
const SERVER_TOKEN: &str = "test-server-token";
const MILLIS: u64 = LENGTH * 1000;

struct House {
    address: String,
    clip: Bytes,
    art: Vec<Bytes>,
    asked: AtomicU32,
    timeline: Mutex<Vec<BTreeMap<String, String>>>,
    unknown: Mutex<Vec<String>>,
}

fn part(id: &str) -> Value {
    json!([{
        "id": 11, "bitrate": 8000, "width": 1280, "height": 720, "container": "mkv",
        "videoCodec": "h264", "audioCodec": "flac",
        "Part": [{
            "id": 55, "key": format!("/library/parts/{id}/1/file.mkv"), "duration": MILLIS,
            "container": "mkv",
            "Stream": [
                {"streamType": 1, "id": 70, "index": 0, "codec": "h264", "width": 1280, "height": 720},
                {"streamType": 2, "id": 71, "index": 1, "codec": "flac", "languageCode": "jpn", "selected": true},
                {"streamType": 2, "id": 72, "index": 2, "codec": "flac", "languageCode": "eng"},
                {"streamType": 3, "id": 73, "index": 3, "codec": "srt", "languageCode": "eng"},
                {"streamType": 3, "id": 74, "index": 4, "codec": "srt", "languageCode": "deu"},
            ],
        }],
    }])
}

fn film() -> Value {
    json!({
        "ratingKey": "9", "type": "movie", "title": FILM, "year": 2025, "duration": MILLIS,
        "librarySectionID": 1, "thumb": "/library/metadata/9/thumb/1",
        "art": "/library/metadata/9/art/1", "Media": part("9"),
    })
}

fn series() -> Value {
    json!({
        "ratingKey": "20", "type": "show", "title": SERIES, "year": 2025, "librarySectionID": 2,
        "summary": "The people of a small harbour keep the lamps burning.",
        "childCount": 1, "leafCount": EPISODES.len(), "viewedLeafCount": 0,
        "thumb": "/library/metadata/20/thumb/1", "art": "/library/metadata/20/art/1",
    })
}

fn season() -> Value {
    json!({
        "ratingKey": "21", "type": "season", "title": "Season 1", "index": 1,
        "parentRatingKey": "20", "parentTitle": SERIES, "leafCount": EPISODES.len(),
        "thumb": "/library/metadata/21/thumb/1",
    })
}

fn episode(index: usize) -> Value {
    let id = (30 + index).to_string();

    json!({
        "ratingKey": id, "type": "episode", "title": EPISODES[index], "index": index + 1,
        "parentIndex": 1, "parentRatingKey": "21", "grandparentRatingKey": "20",
        "grandparentTitle": SERIES, "duration": MILLIS, "librarySectionID": 2,
        "thumb": format!("/library/metadata/{id}/thumb/1"),
        "Marker": [{"type": "intro", "startTimeOffset": 0, "endTimeOffset": 12_000}],
        "Media": part(&id),
    })
}

fn listed(rows: Vec<Value>) -> Value {
    json!({"MediaContainer": {
        "size": rows.len(), "totalSize": rows.len(), "offset": 0, "Metadata": rows,
    }})
}

fn title(id: &str) -> Option<Value> {
    match id {
        "9" => Some(film()),
        "20" => Some(series()),
        "21" => Some(season()),
        _ => id
            .parse::<usize>()
            .ok()?
            .checked_sub(30)
            .filter(|index| *index < EPISODES.len())
            .map(episode),
    }
}

fn library(parts: &[&str], page: usize) -> Option<Value> {
    let episodes = || (0..EPISODES.len()).map(episode).collect();
    let rows = match parts {
        ["sections"] => {
            return Some(json!({"MediaContainer": {"Directory": [
                {"key": "1", "title": "Films", "type": "movie"},
                {"key": "2", "title": "Series", "type": "show"},
            ]}}));
        }
        [
            "sections",
            _,
            "categories" | "firstCharacter" | "collections",
        ]
        | ["metadata", _, "related" | "extras" | "similar"] => Vec::new(),
        ["sections", "1", "all"] => vec![film()],
        ["sections", "2", "all"] => vec![series()],
        ["metadata", "20", "children"] => vec![season()],
        ["metadata", "21", "children"] | ["metadata", "20", "allLeaves"] => episodes(),
        ["metadata", id] => vec![title(id)?],
        ["all"] => Vec::new(),
        _ => return None,
    };

    Some(listed(if page == 0 { rows } else { Vec::new() }))
}

fn hubs() -> Value {
    json!({"MediaContainer": {"Hub": [
        {"hubIdentifier": "home.movies.recent", "title": "Recently Added Films", "type": "movie", "Metadata": [film()]},
        {"hubIdentifier": "home.television.recent", "title": "Recently Added Series", "type": "show", "Metadata": [series()]},
    ]}})
}

async fn answer(State(house): State<Arc<House>>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let query: BTreeMap<String, String> =
        url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let parts: Vec<_> = path.trim_matches('/').split('/').collect();
    let known = |value: Value| {
        (
            [(header::CONTENT_TYPE, "application/json")],
            value.to_string(),
        )
            .into_response()
    };
    let token = request
        .headers()
        .get("x-plex-token")
        .and_then(|token| token.to_str().ok())
        .or_else(|| query.get("X-Plex-Token").map(String::as_str))
        .unwrap_or_default();

    match parts.as_slice() {
        ["api", "v2", "pins"] => return known(json!({"id": "73", "code": "ABCD"})),
        ["api", "v2", "pins", "73"] => {
            let allowed = house.asked.fetch_add(1, Ordering::Relaxed) > 0;

            return known(json!({"authToken": allowed.then_some(ACCOUNT_TOKEN)}));
        }
        ["api", "v2", "resources"] => {
            assert_eq!(token, ACCOUNT_TOKEN);

            return known(json!([{
                "provides": "server", "name": SERVER, "clientIdentifier": "plex-server",
                "accessToken": SERVER_TOKEN, "owned": true,
                "connections": [{
                    "uri": house.address, "address": "127.0.0.1", "local": true, "relay": false,
                }],
            }]));
        }
        ["identity"] => {
            return known(json!({"MediaContainer": {
                "machineIdentifier": "plex-server", "version": "1.43.0",
            }}));
        }
        _ => {}
    }

    assert_eq!(token, SERVER_TOKEN, "{path} was asked without signing in");

    let page = query
        .get("X-Plex-Container-Start")
        .and_then(|start| start.parse().ok())
        .unwrap_or(0);

    let found = match parts.as_slice() {
        [""] => Some(json!({"MediaContainer": {"machineIdentifier": "plex-server"}})),
        ["hubs"] | ["hubs", "sections", _] => Some(hubs()),
        ["hubs", "metadata", _, "related"] => Some(json!({"MediaContainer": {"Hub": []}})),
        ["playlists"] => Some(listed(Vec::new())),
        [":", "prefs"] => Some(json!({"MediaContainer": {"Setting": []}})),
        [":", "timeline"] => {
            house.timeline.lock().push(query.clone());

            Some(json!({"MediaContainer": {}}))
        }
        [":", "scrobble" | "unscrobble"] => Some(json!({})),
        ["library", "parts", _, "1", "file.mkv"] => {
            return part_of(&request, &house.clip, false);
        }
        ["photo", ":", "transcode"] => {
            let wanted = query.get("url").map_or(0, String::len);

            return (
                [(header::CONTENT_TYPE, "image/jpeg")],
                house.art[wanted % house.art.len()].clone(),
            )
                .into_response();
        }
        ["library", rest @ ..] => library(rest, page),
        _ => None,
    };

    match found {
        Some(value) => known(value),
        None => {
            house
                .unknown
                .lock()
                .push(format!("{} {path}", request.method()));

            StatusCode::NOT_FOUND.into_response()
        }
    }
}

async fn open_house(folder: &std::path::Path) -> Arc<House> {
    let clip = folder.join("clip.mkv");

    make_clip(&clip);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let house = Arc::new(House {
        address: format!("http://{}", listener.local_addr().unwrap()),
        clip: std::fs::read(&clip).unwrap().into(),
        art: gallery(),
        asked: AtomicU32::new(0),
        timeline: Mutex::default(),
        unknown: Mutex::default(),
    });
    let router = Router::new().fallback(answer).with_state(house.clone());

    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    house
}

fn watches_from_plex(size: PhysicalSize) {
    let runtime = ui_runtime().unwrap();
    let folder = tempfile::tempdir().unwrap();

    let house = runtime.block_on(open_house(folder.path()));
    let at = |path: &str| Url::parse(&format!("{}{path}", house.address)).unwrap();
    let app = runtime
        .block_on(App::start_with_plex_at(
            config(folder.path()),
            Arc::new(MemorySecretStore::default()),
            at("/api/v2"),
            at("/auth"),
        ))
        .unwrap();
    let live = Live::with(size, runtime, app, folder);
    let step = || live.ui.global::<SignInData>().get_step();
    let video = live.ui.global::<VideoData>();

    live.start(Page::SignIn, PageKind::SignIn);
    live.press_named("Plex");
    live.until("the link in the browser", || {
        browser::OPENED
            .lock()
            .iter()
            .any(|link| link.contains("code=ABCD"))
    });
    live.take("live", "plex-sign-in");
    live.until("the connection", || step() == SignInStep::Connected);
    live.wait(super::MOVEMENT);
    live.take("live", "plex-connected");
    live.press_named("Continue");
    live.until("Home", || live.ui.get_page() == PageKind::Home);
    live.rest();
    live.take("live", "plex-home");

    open_series(&live);
    live.take("live", "plex-title");
    play(&live, 0);
    live.press_named("Pause");
    live.until("the pause", || video.get_paused());
    live.take("live", "plex-player");
    live.press_named("Skip intro");
    live.until("the end of the opening", || video.get_progress() > 0.28);
    live.press_named("Play");
    live.until("the film to go on", || !video.get_paused());
    live.press_named("Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session
        .runtime
        .block_on(live.session.router.flush_reports());

    let timeline = house.timeline.lock().clone();
    let last = timeline.last().unwrap();

    assert_eq!(last["ratingKey"], "30");
    assert_eq!(last["state"], "stopped");
    assert!(last["time"].parse::<u64>().unwrap() > 11_000);
    assert!(house.unknown.lock().is_empty(), "{:#?}", house.unknown);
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
