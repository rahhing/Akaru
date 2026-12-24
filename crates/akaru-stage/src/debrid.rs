use std::sync::atomic::Ordering;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    Service,
    hall::{Answer, Asked, Hall},
    words::{DEBRID_KEY, RELEASE},
};

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    if asked.said("authorization") != format!("Bearer {DEBRID_KEY}") {
        return Answer::Refused;
    }

    let Some(place) = asked.path.strip_prefix("/rest/1.0") else {
        return Answer::Unknown;
    };

    Answer::Json(match (asked.method.as_str(), place) {
        ("GET", "/user") => json!({"type": "premium", "expiration": "2030-01-01T00:00:00.000Z"}),
        ("POST", "/torrents/addMagnet") => json!({"id": "TRANSFER", "uri": ""}),
        ("GET", "/torrents/info/TRANSFER") => {
            let ready = hall.transfer_chosen.load(Ordering::Relaxed);

            json!({
                "id": "TRANSFER", "filename": RELEASE, "progress": if ready { 100 } else { 0 },
                "status": if ready { "downloaded" } else { "waiting_files_selection" },
                "files": [{
                    "id": 1, "path": format!("/{RELEASE}"), "bytes": 25_000_000,
                    "selected": u8::from(ready),
                }],
                "links": if ready { vec!["https://debrid.example/d/1"] } else { Vec::new() },
            })
        }
        ("POST", "/torrents/selectFiles/TRANSFER") => {
            hall.transfer_chosen.store(true, Ordering::Relaxed);

            return Answer::Sent(done());
        }
        ("POST", "/unrestrict/link") => {
            json!({"id": "1", "download": format!("{}/clip.mkv", Service::Files.address())})
        }
        _ => return Answer::Unknown,
    })
}

fn done() -> Response {
    StatusCode::NO_CONTENT.into_response()
}
