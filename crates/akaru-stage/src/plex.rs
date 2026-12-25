use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use crate::{
    hall::{Answer, Asked, Hall},
    words::{EPISODES, FILM, LATER_EPISODE, SERIES},
};

const ACCOUNT_TOKEN: &str = "test-token";
const SERVER_TOKEN: &str = "test-server-token";
const FIRST_EPISODE: usize = 30;

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    if asked.host == "plex.example" {
        at_home(hall, asked)
    } else {
        account(hall, asked)
    }
}

fn account(hall: &Hall, asked: &Asked) -> Answer {
    match asked.parts().as_slice() {
        ["api", "v2", "pins"] => Answer::Json(json!({"id": "73", "code": "ABCD"})),
        ["api", "v2", "pins", "73"] => {
            let allowed = hall.sign_in_checks.fetch_add(1, Ordering::Relaxed) > 0;

            Answer::Json(json!({"authToken": allowed.then_some(ACCOUNT_TOKEN)}))
        }
        ["api", "v2", "resources"] if asked.said("x-plex-token") != ACCOUNT_TOKEN => {
            Answer::Refused
        }
        ["api", "v2", "resources"] => Answer::Json(json!([{
            "provides": "server", "name": "Screening Room", "clientIdentifier": "plex-server",
            "accessToken": SERVER_TOKEN, "owned": true,
            "connections": [{
                "uri": "https://plex.example", "address": "plex.example", "local": false,
                "relay": false,
            }],
        }])),
        ["auth"] => Answer::Text("You are signed in. Go back to Akaru.".to_owned()),
        _ => Answer::Unknown,
    }
}

fn at_home(hall: &Hall, asked: &Asked) -> Answer {
    let parts = asked.parts();

    if parts == ["identity"] {
        return Answer::Json(json!({"MediaContainer": {
            "machineIdentifier": "plex-server", "version": "1.43.0",
        }}));
    }

    let token = [asked.said("x-plex-token"), asked.said("X-Plex-Token")];

    if !token.contains(&SERVER_TOKEN) {
        return Answer::Refused;
    }

    let millis = hall.props.clip.seconds * 1000;
    let page = asked
        .query
        .get("X-Plex-Container-Start")
        .and_then(|start| start.parse().ok())
        .unwrap_or(0);

    let found = match parts.as_slice() {
        [""] => Some(json!({"MediaContainer": {"machineIdentifier": "plex-server"}})),
        ["hubs"] | ["hubs", "sections", _] => Some(hubs(millis)),
        ["hubs", "metadata", _, "related"] => Some(json!({"MediaContainer": {"Hub": []}})),
        ["playlists"] => Some(listed(Vec::new())),
        [":", "prefs"] => Some(json!({"MediaContainer": {"Setting": []}})),
        [":", "timeline"] => Some(json!({"MediaContainer": {}})),
        [":", "scrobble" | "unscrobble"] => Some(json!({})),
        ["library", "parts", _, "1", "file.mkv"] => {
            return hall.film(asked);
        }
        ["photo", ":", "transcode"] => {
            let wanted = asked.query.get("url").map_or(0, String::len);

            return Answer::picture(hall.props.art(wanted));
        }
        ["library", rest @ ..] => library(rest, page, millis, hall.is_continued()),
        _ => None,
    };

    found.map_or(Answer::Unknown, Answer::Json)
}

fn part(id: &str, millis: u64) -> Value {
    json!([{
        "id": 11, "bitrate": 8000, "width": 1280, "height": 720, "container": "mkv",
        "videoCodec": "h264", "audioCodec": "flac",
        "Part": [{
            "id": 55, "key": format!("/library/parts/{id}/1/file.mkv"), "duration": millis,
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

fn film(millis: u64) -> Value {
    json!({
        "ratingKey": "9", "type": "movie", "title": FILM, "year": 2025, "duration": millis,
        "librarySectionID": 1, "thumb": "/library/metadata/9/thumb/1",
        "art": "/library/metadata/9/art/1", "Media": part("9", millis),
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

fn later_season() -> Value {
    let mut later = season();

    later["ratingKey"] = json!("22");
    later["title"] = json!("Season 2");
    later["index"] = json!(2);
    later["leafCount"] = json!(1);
    later["thumb"] = json!("/library/metadata/22/thumb/1");
    later
}

fn all_seasons(continued: bool) -> Vec<Value> {
    let mut seasons = vec![season()];

    if continued {
        seasons.push(later_season());
    }
    seasons
}

fn later_episode(millis: u64) -> Value {
    let mut later = episode(0, millis);

    later["ratingKey"] = json!("40");
    later["title"] = json!(LATER_EPISODE);
    later["parentIndex"] = json!(2);
    later["parentRatingKey"] = json!("22");
    later["thumb"] = json!("/library/metadata/40/thumb/1");
    later["Media"] = part("40", millis);
    later
}

fn episode(index: usize, millis: u64) -> Value {
    let id = (FIRST_EPISODE + index).to_string();

    json!({
        "ratingKey": id, "type": "episode", "title": EPISODES[index], "index": index + 1,
        "parentIndex": 1, "parentRatingKey": "21", "grandparentRatingKey": "20",
        "grandparentTitle": SERIES, "duration": millis, "librarySectionID": 2,
        "thumb": format!("/library/metadata/{id}/thumb/1"),
        "Marker": [{"type": "intro", "startTimeOffset": 0, "endTimeOffset": millis * 3 / 10}],
        "Media": part(&id, millis),
    })
}

fn listed(rows: Vec<Value>) -> Value {
    json!({"MediaContainer": {
        "size": rows.len(), "totalSize": rows.len(), "offset": 0, "Metadata": rows,
    }})
}

fn title(id: &str, millis: u64) -> Option<Value> {
    match id {
        "9" => Some(film(millis)),
        "20" => Some(series()),
        "21" => Some(season()),
        "22" => Some(later_season()),
        "40" => Some(later_episode(millis)),
        _ => id
            .parse::<usize>()
            .ok()?
            .checked_sub(FIRST_EPISODE)
            .filter(|index| *index < EPISODES.len())
            .map(|index| episode(index, millis)),
    }
}

fn library(parts: &[&str], page: usize, millis: u64, continued: bool) -> Option<Value> {
    let episodes = || {
        (0..EPISODES.len())
            .map(|index| episode(index, millis))
            .collect()
    };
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
        ["sections", "1", "all"] => vec![film(millis)],
        ["sections", "2", "all"] => vec![series()],
        ["metadata", "20", "children"] => all_seasons(continued),
        ["metadata", "21", "children"] | ["metadata", "20", "allLeaves"] => episodes(),
        ["metadata", "22", "children"] => vec![later_episode(millis)],
        ["metadata", id] => vec![title(id, millis)?],
        ["all"] => Vec::new(),
        _ => return None,
    };

    Some(listed(if page == 0 { rows } else { Vec::new() }))
}

fn hubs(millis: u64) -> Value {
    json!({"MediaContainer": {"Hub": [
        {"hubIdentifier": "home.movies.recent", "title": "Recently Added Films", "type": "movie", "Metadata": [film(millis)]},
        {"hubIdentifier": "home.television.recent", "title": "Recently Added Series", "type": "show", "Metadata": [series()]},
    ]}})
}
