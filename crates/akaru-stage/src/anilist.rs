use axum::http::{Method, header};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    hall::{Answer, Asked, Hall},
    statistics,
    words::{ANILIST_TOKEN, ANIME, CHAPTERS, EPISODES, HERO, LIGHT_NOVELS, MANGA},
};

const VIEWER: &str = include_str!("../../akaru-anilist/tests/fixtures/viewer.json");
const COLLECTION: &str = include_str!("../../akaru-anilist/tests/fixtures/collection.json");
const WAITING_AKARU: &str = "http://127.0.0.1:43230/anilist";
const MANGA_ID: usize = 50;
pub(crate) const FIRST_NOVEL: usize = 60;
const FIRST_AIRING: i64 = 600;
const LAST_AIRED: i64 = -86_400;
const BETWEEN: i64 = 300;

pub(crate) struct Lists {
    anime: Value,
    manga: Value,
}

impl Lists {
    pub(crate) fn new() -> Self {
        let collection: Value =
            serde_json::from_str(COLLECTION).expect("the saved list is readable");
        let mut anime = collection["data"]["MediaListCollection"]["lists"][0]["entries"][0].clone();

        anime["status"] = json!("CURRENT");
        anime["progress"] = json!(0);
        anime["repeat"] = json!(0);
        anime["media"] = title(1);

        let mut manga = anime.clone();

        manga["id"] = json!(102);
        manga["mediaId"] = json!(MANGA_ID);
        manga["media"] = title(MANGA_ID);

        Self { anime, manga }
    }

    fn entry(&mut self, media: &Value) -> &mut Value {
        if media == &json!(MANGA_ID) {
            &mut self.manga
        } else {
            &mut self.anime
        }
    }
}

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    if asked.host == "s4.anilist.co" {
        let index = asked
            .path
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(usize::from)
            .sum();

        return Answer::picture(hall.props.art(index));
    }

    if asked.host == "anilist.co" && asked.path == "/api/v2/oauth/authorize" {
        return approval(asked.query.get("state"));
    }

    if asked.method != Method::POST || !asked.headers.contains_key(header::CONTENT_TYPE) {
        return Answer::Unknown;
    }

    let request = asked.json();
    let wanted = &request["variables"];
    let mut lists = hall.lists.lock();

    let data = match operation(&request) {
        "GetViewer" => {
            return serde_json::from_str(VIEWER).map_or(Answer::Unknown, Answer::Json);
        }
        "AnimeCollection" => collection("Watching", &lists.anime),
        "MangaCollection" => collection("Reading", &lists.manga),
        "EntryByMedia" => json!({"MediaList": lists.entry(&wanted["mediaId"])}),
        "UpdateMediaListEntryProgress" | "SaveMediaListEntry" => {
            let entry = lists.entry(&wanted["mediaId"]);

            for part in ["progress", "repeat", "status", "completedAt"] {
                if let Some(value) = wanted.get(part) {
                    entry[part] = value.clone();
                }
            }

            json!({"SaveMediaListEntry": entry})
        }
        "TitleInfoById" | "BaseAnimeById" | "BaseMangaById" | "AnimeDetailsById"
        | "MangaDetailsById" | "CompleteAnimeById" | "WatchRelationsById" => {
            json!({"Media": title(wanted["id"].as_u64().unwrap_or(1) as usize)})
        }
        "AnimeAiringSchedule" | "ListRecentAnime" => json!({"Page": airing(FIRST_AIRING)}),
        "ListAnime" => json!({"Page": page(every_anime())}),
        "Discover" => discover(),
        "Schedule" => json!({"p1": airing_within(wanted), "p2": nothing_airing()}),
        "DiscoverSequels" => json!({"Page": page(chosen(&wanted["ids"]))}),
        "ListManga" | "TrendingMangaQuery" => json!({"Page": page(vec![title(MANGA_ID)])}),
        "BrowseQuery" => json!({"Page": page(found(wanted))}),
        "Facets" => facets(),
        "ViewerStats" => statistics::of_the_viewer(),
        "Novels" => rows_of(&request, "row"),
        "Pictures" => rows_of(&request, "page"),
        "ListCardsQuery" => json!({"Page": page(chosen(&wanted["ids"]))}),
        _ => return Answer::Unknown,
    };

    Answer::Json(json!({"data": data}))
}

fn approval(state: Option<&String>) -> Answer {
    let words = match state {
        Some(state) => format!(
            "<a href=\"{WAITING_AKARU}#access_token={ANILIST_TOKEN}&token_type=Bearer\
             &expires_in=31536000&state={state}\">Approve</a>"
        ),
        None => ANILIST_TOKEN.to_owned(),
    };

    Answer::page("AniList", &words)
}

fn operation(request: &Value) -> &str {
    let named = request["operationName"].as_str();
    let written = || {
        let query = request["query"].as_str()?.trim_start();

        query
            .strip_prefix("query ")?
            .split(|letter: char| !letter.is_alphanumeric())
            .next()
    };

    named.or_else(written).unwrap_or_default()
}

fn discover() -> Value {
    let anime = page(every_anime());
    let manga = page(vec![title(MANGA_ID)]);
    let nothing = nothing_airing();

    json!({
        "trending": anime, "currentSeason": anime, "pastSeason": anime, "upcoming": anime,
        "movies": anime, "manga": manga, "manhwa": manga, "manhua": manga,
        "airing1": airing(FIRST_AIRING), "airing2": nothing, "airing3": nothing,
        "airing4": nothing, "aired": airing(LAST_AIRED),
    })
}

fn collection(name: &str, entry: &Value) -> Value {
    json!({"MediaListCollection": {
        "hasNextChunk": false,
        "lists": [{"name": name, "isCustomList": false, "entries": [entry]}],
    }})
}

fn page(media: Vec<Value>) -> Value {
    json!({
        "pageInfo": {"currentPage": 1, "perPage": 50, "hasNextPage": false},
        "media": media,
    })
}

fn chosen(ids: &Value) -> Vec<Value> {
    match ids.as_array() {
        Some(ids) => ids
            .iter()
            .filter_map(|id| Some(title(id.as_u64()? as usize)))
            .collect(),
        None => every_anime(),
    }
}

fn found(wanted: &Value) -> Vec<Value> {
    let all = match wanted["kind"].as_str() {
        Some("MANGA") => vec![title(MANGA_ID)],
        _ => every_anime(),
    };
    let Some(text) = wanted["search"].as_str().map(str::to_lowercase) else {
        return all;
    };

    all.into_iter()
        .filter(|media| {
            media["title"]["english"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(&text))
        })
        .collect()
}

fn facets() -> Value {
    json!({
        "GenreCollection": ["Action", "Drama", "Mystery"],
        "MediaTagCollection": [{
            "id": 1, "name": "Island", "description": null, "category": "Setting",
            "rank": null, "isGeneralSpoiler": false, "isMediaSpoiler": false, "isAdult": false,
        }],
    })
}

fn rows_of(request: &Value, name: &str) -> Value {
    let query = request["query"].as_str().unwrap_or_default();
    let count = query.matches(": Page(").count() + query.matches(":Page(").count();

    (0..count)
        .map(|row| {
            let novels = (0..LIGHT_NOVELS.len()).map(|index| light_novel(index + row));

            (format!("{name}{row}"), page(novels.collect()))
        })
        .collect()
}

fn every_anime() -> Vec<Value> {
    (1..=ANIME.len()).map(title).collect()
}

fn title(id: usize) -> Value {
    if id == MANGA_ID {
        return manga();
    }
    if (FIRST_NOVEL..FIRST_NOVEL + LIGHT_NOVELS.len()).contains(&id) {
        return light_novel(id - FIRST_NOVEL);
    }

    let mut anime = anime((id.max(1) - 1) % ANIME.len());

    if id == 1 {
        anime["relations"] = json!({"edges": [{"relationType": "SEQUEL", "node": self::anime(1)}]});
        anime["characters"] = json!({"nodes": [], "edges": [
            {"role": "MAIN", "voiceActors": [], "node": {
                "id": 7, "name": {"full": HERO, "native": null, "alternative": []},
                "image": null, "age": "17",
            }},
        ]});
    }

    anime
}

fn cover(id: usize) -> Value {
    let place = format!("https://s4.anilist.co/covers/{id}.jpg");

    json!({"extraLarge": place, "large": place, "medium": place, "color": null})
}

fn anime(index: usize) -> Value {
    let id = index + 1;

    json!({
        "id": id, "idMal": index + 9, "type": "ANIME", "format": "TV",
        "status": if index == 0 { "FINISHED" } else { "RELEASING" },
        "title": names(ANIME[index]), "description": "A made-up series for a test.",
        "episodes": if index == 0 { EPISODES.len() } else { 12 },
        "duration": if index == 0 { 1 } else { 24 }, "chapters": null, "volumes": null,
        "genres": ["Drama", "Mystery"], "season": "WINTER", "seasonYear": 2026,
        "startDate": {"year": 2026, "month": 1, "day": 2},
        "endDate": {"year": 2026, "month": 3, "day": 2},
        "weightedScore": 80 + index, "meanScore": 80 + index, "popularity": 90_000 - index,
        "countryOfOrigin": "JP", "isAdult": false,
        "isFavourite": false, "nextAiringEpisode": null, "coverImage": cover(id),
        "bannerImage": format!("https://s4.anilist.co/banners/{id}.jpg"), "synonyms": [],
        "tags": [], "trailer": null, "relations": {"edges": []},
        "studios": {"nodes": [], "edges": []}, "externalLinks": [], "streamingEpisodes": [],
        "siteUrl": null, "characters": {"edges": [], "nodes": []},
        "staff": {"edges": [], "nodes": []}, "recommendations": {"edges": [], "nodes": []},
        "stats": {"scoreDistribution": [], "statusDistribution": []}, "rankings": [],
    })
}

fn manga() -> Value {
    let mut manga = anime(0);

    manga["id"] = json!(MANGA_ID);
    manga["idMal"] = Value::Null;
    manga["type"] = json!("MANGA");
    manga["format"] = json!("MANGA");
    manga["title"] = names(MANGA);
    manga["description"] = json!("A made-up manga for a test.");
    manga["chapters"] = json!(CHAPTERS);
    manga["volumes"] = json!(1);
    manga["coverImage"] = cover(3);
    for absent in ["episodes", "duration", "season", "seasonYear"] {
        manga[absent] = Value::Null;
    }

    manga
}

fn light_novel(index: usize) -> Value {
    let index = index % LIGHT_NOVELS.len();
    let id = FIRST_NOVEL + index;
    let mut novel = manga();

    novel["id"] = json!(id);
    novel["format"] = json!("NOVEL");
    novel["title"] = names(LIGHT_NOVELS[index]);
    novel["description"] = json!("A made-up light novel for a test.");
    novel["coverImage"] = cover(id);
    novel["bannerImage"] = json!(format!("https://s4.anilist.co/banners/{id}.jpg"));
    novel["relations"] = json!({"edges": [
        {"relationType": "ADAPTATION", "node": anime(index % ANIME.len())},
    ]});

    novel
}

fn names(name: &str) -> Value {
    json!({"romaji": name, "english": name, "native": null, "userPreferred": name})
}

fn nothing_airing() -> Value {
    json!({"airingSchedules": []})
}

fn airing_within(week: &Value) -> Value {
    let (Some(since), Some(until)) = (week["since"].as_i64(), week["until"].as_i64()) else {
        return nothing_airing();
    };
    let mut airing = airing(FIRST_AIRING);

    if let Some(rows) = airing["airingSchedules"].as_array_mut() {
        rows.retain(|row| {
            row["airingAt"]
                .as_i64()
                .is_some_and(|at| (since..until).contains(&at))
        });
    }

    airing
}

fn airing(first: i64) -> Value {
    let now = Timestamp::now().as_second();

    let rows: Vec<_> = (0..ANIME.len())
        .map(|index| {
            json!({
                "id": index + 70, "airingAt": now + first + BETWEEN * index as i64,
                "episode": index + 2, "mediaId": index + 1, "media": anime(index),
            })
        })
        .collect();

    json!({
        "pageInfo": {"currentPage": 1, "perPage": 50, "hasNextPage": false},
        "airingSchedules": rows,
    })
}
