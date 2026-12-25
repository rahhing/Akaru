use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};

use crate::{
    hall::{Answer, Asked, Hall},
    words::{OVERVIEW, POPULAR_FILMS, POPULAR_SERIES},
};

const SEASON: usize = 2;
const FIRST_FILM: usize = 50;

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    match asked.parts().as_slice() {
        ["catalog", "series", "top.json"] => listed(&POPULAR_SERIES, 0, with_episodes),
        ["catalog", "movie", "top.json"] | ["catalog", "movie", "year", _] => {
            listed(&POPULAR_FILMS, FIRST_FILM, with_a_release)
        }
        ["art", name] => match name.trim_end_matches(".jpg").parse() {
            Ok(index) => Answer::picture(hall.props.art(index)),
            Err(_) => Answer::Unknown,
        },
        _ => Answer::Unknown,
    }
}

fn listed(names: &[&str], first: usize, when: fn(usize, Value) -> Value) -> Answer {
    let titles: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| when(index, title(first + index, name)))
        .collect();

    Answer::Json(json!({"metas": titles}))
}

fn title(id: usize, name: &str) -> Value {
    let art = format!("https://popular.example/art/{id}.jpg");

    json!({
        "id": format!("tt9{id:06}"), "name": name, "description": OVERVIEW,
        "genres": ["Drama"], "country": "Iceland", "imdbRating": "8.4",
        "popularity": 100 - id, "poster": art, "background": art,
    })
}

fn with_episodes(index: usize, mut title: Value) -> Value {
    title["videos"] = (0..3)
        .map(|later| {
            json!({
                "season": SEASON, "episode": later + 1, "name": format!("Watch {}", later + 1),
                "released": in_hours(later * 24 + index + 1), "thumbnail": title["poster"],
            })
        })
        .collect();

    title
}

fn with_a_release(index: usize, mut title: Value) -> Value {
    title["released"] = json!(in_hours(index * 24 + 1));

    title
}

fn in_hours(hours: usize) -> String {
    (Timestamp::now() + (hours as i64).hours()).to_string()
}
