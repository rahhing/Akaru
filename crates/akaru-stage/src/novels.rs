use serde_json::{Value, json};

use crate::{
    Service,
    anilist::FIRST_NOVEL,
    hall::{Answer, Asked, Hall},
    words::WEB_NOVELS,
};

const FIRST: usize = 900;

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    let numbered = |id: &str| id.parse::<usize>().ok()?.checked_sub(FIRST);

    Answer::Json(match asked.parts().as_slice() {
        ["covers", file] => {
            let index = file.split_once('-').and_then(|(id, _)| numbered(id));

            return Answer::picture(hall.props.art(index.unwrap_or(0)));
        }
        ["v2", "series", "search"] => json!({
            "pagination": {"next": null},
            "data": found(asked.query.get("q").map_or("", String::as_str)),
        }),
        ["v2", "series", "batch"] => json!({"pagination": {"next": null}, "data": found("")}),
        ["v2", "series", id, "similar"] => {
            let own = numbered(id);
            let others = (0..WEB_NOVELS.len()).filter(|index| Some(*index) != own);

            json!({"data": others.map(|index| json!({"series": novel(index)})).collect::<Value>()})
        }
        ["v2", "series", id] => match numbered(id).filter(|index| *index < WEB_NOVELS.len()) {
            Some(index) => json!({"data": novel(index)}),
            None => return Answer::Absent,
        },
        _ => return Answer::Unknown,
    })
}

fn found(text: &str) -> Value {
    let text = text.to_lowercase();

    every_novel()
        .filter(|novel| {
            novel["titles"][0]["title"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(&text))
        })
        .collect()
}

fn every_novel() -> impl Iterator<Item = Value> {
    (0..WEB_NOVELS.len()).map(novel)
}

fn novel(index: usize) -> Value {
    let id = FIRST + index;
    let place = Service::Novels.address();

    json!({
        "id": id, "type": "novel", "content_rating": "safe", "status": "releasing",
        "canonical_url": format!("{place}/{id}"), "authors": ["The Lantern Collective"],
        "description": "A map of the islands that rise after sunset, and the people who draw it.",
        "published": {"start_date": "2025-04-02"}, "original_language": "ko",
        "rating": 88 - index, "rating_count": 4_200, "total_chapters": null,
        "titles": [{"language": "en", "title": WEB_NOVELS[index], "is_primary": true}],
        "cover": {"url_template": format!("{place}/covers/{id}-{{width}}.{{format}}")},
        "source": {"anilist": {"id": FIRST_NOVEL + index}}, "relationships": [],
        "tags": [
            {"id": 36, "name": "Fantasy", "is_genre": true, "weight": "core"},
            {"id": 32, "name": "Mystery", "is_genre": true, "weight": "defining"},
        ],
    })
}
