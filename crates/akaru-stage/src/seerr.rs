use axum::{
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde_json::{Value, json};

use crate::{
    hall::{Answer, Asked},
    words::{SEERR_PASSWORD, SEERR_USER, WISH},
};

const COOKIE: &str = "connect.sid=made-up-session; Path=/";
const SHOW_ID: u32 = 1399;

pub(crate) fn answer(asked: &Asked) -> Answer {
    let Some(place) = asked.path.strip_prefix("/api/v1") else {
        return Answer::Unknown;
    };
    let service = json!({
        "id": 0, "name": "Shows", "is4k": false, "isDefault": true,
        "activeDirectory": "/shows", "activeProfileId": 4,
    });

    Answer::Json(match (asked.method.as_str(), place) {
        ("GET", "/settings/public") => json!({
            "initialized": true, "applicationTitle": "Requests", "localLogin": true,
            "mediaServerLogin": false, "mediaServerType": 2, "partialRequestsEnabled": true,
        }),
        ("POST", "/auth/local") => {
            if asked.json() != json!({"email": SEERR_USER, "password": SEERR_PASSWORD}) {
                return Answer::Refused;
            }

            return Answer::Sent(
                (StatusCode::OK, [(header::SET_COOKIE, COOKIE)], "{}").into_response(),
            );
        }
        ("GET", "/auth/me") => json!({"id": 1, "displayName": "Viewer", "permissions": 2}),
        ("GET", place) if place.starts_with("/discover/") => {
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
            json!({"id": 9, "status": 1, "is4k": false, "seasons": [{"seasonNumber": 2}]})
        }
        _ => return Answer::Unknown,
    })
}

fn summary() -> Value {
    json!({
        "id": SHOW_ID,
        "mediaType": "tv",
        "name": WISH,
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
        "tmdbId": SHOW_ID,
        "status": 4,
        "seasons": [{"seasonNumber": 1, "status": 5}],
        "requests": [],
    });
    show
}
