use jiff::{Timestamp, ToSpan};
use serde_json::json;

use crate::{
    hall::{Answer, Asked},
    words::{ANIME, EPISODES},
};

pub(crate) fn answer(asked: &Asked) -> Answer {
    let now = Timestamp::now();

    match asked.parts().last() {
        Some(&"dub-schedule.json") => Answer::Json(json!([{
            "id": 1, "idMal": 9, "format": "TV", "episodes": EPISODES.len(),
            "title": {"romaji": ANIME[0], "english": ANIME[0], "native": null},
            "airingSchedule": {"nodes": [
                {"episode": 2, "airingAt": (now + 2.hours()).as_second()},
            ]},
        }])),
        Some(&"dub-episode-feed.json") => Answer::Json(json!([{
            "id": 1, "idMal": 9, "format": "TV",
            "episode": {"aired": 1, "airedAt": (now - 2.hours()).to_string()},
        }])),
        _ => Answer::Unknown,
    }
}
