use serde_json::{Map, Value, json};

use crate::{
    hall::{Answer, Asked},
    words::{ANIME, EPISODES},
};

const TITLES: [(&str, &str); 2] = [("anilist_id", "1"), ("thetvdb_id", "42")];

pub(crate) fn answer(asked: &Asked) -> Answer {
    if asked.path != "/mappings" {
        return Answer::Unknown;
    }

    let is_known = TITLES
        .iter()
        .any(|(name, id)| asked.query.get(*name).is_some_and(|wanted| wanted == id));

    if !is_known {
        return Answer::Absent;
    }

    let episodes: Map<String, Value> = EPISODES
        .iter()
        .zip(1..)
        .map(|(title, number)| {
            (
                number.to_string(),
                json!({
                    "title": {"en": title}, "tvdbShowId": 42,
                    "seasonNumber": 1, "episodeNumber": number,
                }),
            )
        })
        .collect();

    Answer::Json(json!({
        "titles": {"en": ANIME[0]},
        "episodes": episodes,
        "episodeCount": EPISODES.len(),
        "mappings": {"anilist_id": 1, "mal_id": 9, "thetvdb_id": 42, "type": "TV"},
    }))
}
