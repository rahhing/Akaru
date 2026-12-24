use std::sync::Arc;

use akaru_app::SettingsTab;
use akaru_testkit::{Request, Response, Server};
use parking_lot::Mutex;
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, TABLET, runs_alone};
use crate::{PageKind, SeerrData, navigation::Page};

const ALONE: &str = "ask";
const WHO: &str = "viewer@example.invalid";
const SECRET: &str = "made-up";
const SHOW: &str = "Northern Line";
const COOKIE: &str = "connect.sid=made-up-session";

fn summary() -> Value {
    json!({
        "id": 1399,
        "mediaType": "tv",
        "name": SHOW,
        "firstAirDate": "2025-04-17",
        "overview": "A night train that never reaches the last station.",
        "voteAverage": 8.4,
    })
}

fn details() -> Value {
    let mut show = summary();

    show["seasons"] = json!([
        {"seasonNumber": 1, "name": "Season 1", "episodeCount": 10},
        {"seasonNumber": 2, "name": "Season 2", "episodeCount": 8},
    ]);
    show["mediaInfo"] = json!({
        "tmdbId": 1399,
        "status": 4,
        "seasons": [{"seasonNumber": 1, "status": 5}],
        "requests": [],
    });
    show
}

fn answer(request: &Request, asked: &Mutex<Vec<Value>>) -> Response {
    let path = request
        .target
        .split('?')
        .next()
        .unwrap()
        .trim_start_matches("/api/v1");
    let service = json!({
        "id": 0, "name": "Shows", "is4k": false, "isDefault": true,
        "activeDirectory": "/shows", "activeProfileId": 4,
    });

    let found = match (request.method.as_str(), path) {
        ("GET", "/settings/public") => json!({
            "initialized": true, "applicationTitle": "Requests", "localLogin": true,
            "mediaServerLogin": false, "mediaServerType": 2, "partialRequestsEnabled": true,
        }),
        ("POST", "/auth/local") => {
            assert_eq!(request.json(), json!({"email": WHO, "password": SECRET}));

            return Response::new(200, "{}").with_header("set-cookie", format!("{COOKIE}; Path=/"));
        }
        ("GET", "/auth/me") => json!({"id": 1, "displayName": "Viewer", "permissions": 2}),
        ("GET", path) if path.starts_with("/discover/") => {
            json!({"page": 1, "totalPages": 1, "results": [summary()]})
        }
        ("GET", "/tv/1399") => details(),
        ("GET", "/service/sonarr") => json!([service]),
        ("GET", "/service/sonarr/0") => json!({
            "server": service,
            "profiles": [{"id": 4, "name": "HD"}, {"id": 6, "name": "Highest quality"}],
            "rootFolders": [{"id": 1, "path": "/shows"}],
            "tags": [],
        }),
        ("GET", "/user/1/requests") => json!({
            "pageInfo": {"page": 1, "pages": 1, "results": 0}, "results": [],
        }),
        ("POST", "/request") => {
            asked.lock().push(request.json());
            json!({"id": 9, "status": 1, "is4k": false, "seasons": [{"seasonNumber": 2}]})
        }
        _ => return Response::new(404, "{}"),
    };

    Response::new(200, found.to_string())
}

fn asks_for_a_season(size: PhysicalSize) {
    let live = Live::new(size);
    let seerr = live.ui.global::<SeerrData>();
    let asked = Arc::new(Mutex::new(Vec::new()));

    let desk = live.session.runtime.block_on({
        let asked = asked.clone();

        Server::start(move |request| answer(request, &asked))
    });

    live.start(Page::Settings(SettingsTab::Requests), PageKind::Settings);
    live.write("Server address", desk.base.trim_end_matches('/'));
    live.press_named("Check");
    live.until("the ways to sign in", || {
        seerr.get_methods().row_count() > 0
    });
    live.wait(super::MOVEMENT);

    let who = seerr.get_identity_label().to_string();

    live.write(&who, WHO);
    live.write("Password", SECRET);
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
    live.open_named(&live.starting(SHOW));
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
    live.until("the request", || !asked.lock().is_empty());

    let request = asked.lock()[0].clone();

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
