use serde_json::{Value, json};

const MINUTES_EACH: usize = 260;
const CHAPTERS_EACH: usize = 38;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Anime,
    Manga,
}

pub(crate) fn of_the_viewer() -> Value {
    json!({"Viewer": {"statistics": {
        "anime": total(Kind::Anime, 128),
        "manga": total(Kind::Manga, 42),
    }}})
}

fn total(kind: Kind, count: usize) -> Value {
    let part = |name: &str, value: Value, share: usize| {
        let mut part = measured(kind, count * share / 100);

        part["mediaIds"] = json!([1]);
        part[name] = value;
        part
    };
    let format = if kind == Kind::Anime { "TV" } else { "MANGA" };
    let mut all = measured(kind, count);

    all["standardDeviation"] = json!(9.1);
    all["episodesWatched"] = json!(if kind == Kind::Anime { count * 11 } else { 0 });
    all["volumesRead"] = json!(if kind == Kind::Manga { count * 4 } else { 0 });
    all["genres"] = json!([
        part("genre", json!("Drama"), 50),
        part("genre", json!("Mystery"), 30),
        part("genre", json!("Action"), 20),
    ]);
    all["formats"] = json!([part("format", json!(format), 100)]);
    all["statuses"] = json!([
        part("status", json!("COMPLETED"), 80),
        part("status", json!("CURRENT"), 20),
    ]);
    all["studios"] = json!([]);
    all["scores"] = json!([
        part("score", json!(70), 30),
        part("score", json!(80), 50),
        part("score", json!(90), 20),
    ]);
    all["startYears"] = json!([
        part("startYear", json!(2025), 40),
        part("startYear", json!(2026), 60),
    ]);
    all["releaseYears"] = json!([
        part("releaseYear", json!(2024), 40),
        part("releaseYear", json!(2026), 60),
    ]);

    all
}

fn measured(kind: Kind, count: usize) -> Value {
    let (minutes, chapters) = match kind {
        Kind::Anime => (count * MINUTES_EACH, 0),
        Kind::Manga => (0, count * CHAPTERS_EACH),
    };

    json!({
        "count": count, "meanScore": 78.4, "minutesWatched": minutes, "chaptersRead": chapters,
    })
}
