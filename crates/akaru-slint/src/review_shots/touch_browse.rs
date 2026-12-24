use std::time::{Duration, SystemTime, UNIX_EPOCH};

use akaru_testkit::{Request, Response, Server};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone,
    theatre::{EPISODES, LATER_EPISODE},
    track::{Changes, connect_anilist, first_entry, list_answer},
    watch::{open_series, sign_in},
};
use crate::{PageKind, SpotlightData, TitleData, browser, loader, navigation::Page};

const ALONE: &str = "browse";
const LISTED: &str = "Fixture Anime";
const SEQUEL: &str = "Lanterns at Low Tide";
const HERO: &str = "Isa Holm";
const PLACEHOLDER: &str = "Placeholder title 2";
const LINK: &str = "https://video.example/watch/42";
const NAMES: [&str; 6] = [
    LISTED,
    SEQUEL,
    "The Quiet Meridian",
    "Paper Compass",
    "Snow over Harbour Nine",
    "A Letter to Tomorrow",
];

fn media(index: usize) -> Value {
    json!({
        "id": index + 1, "idMal": index + 900, "type": "ANIME", "format": "TV",
        "status": "RELEASING", "title": {
            "romaji": NAMES[index], "english": NAMES[index], "native": null,
            "userPreferred": NAMES[index],
        },
        "description": "A made-up series for a test.", "episodes": 12, "duration": 24,
        "chapters": null, "volumes": null, "genres": ["Drama", "Mystery"], "season": "WINTER",
        "seasonYear": 2026, "startDate": {"year": 2026, "month": 1, "day": 2}, "endDate": null,
        "weightedScore": 80 + index, "popularity": 900 - index, "isAdult": false,
        "isFavourite": false, "nextAiringEpisode": null, "coverImage": null, "bannerImage": null,
        "synonyms": [], "tags": [], "externalLinks": [], "streamingEpisodes": [],
        "siteUrl": null, "studios": {"nodes": [], "edges": []}, "trailer": null, "rankings": [],
        "relations": {"edges": []}, "characters": {"edges": []},
    })
}

fn first_title() -> Value {
    let mut title = media(0);

    title["relations"] = json!({"edges": [{"relationType": "SEQUEL", "node": media(1)}]});
    title["characters"] = json!({"edges": [
        {"role": "MAIN", "node": {
            "id": 7, "name": {"full": HERO, "native": null, "alternative": []},
            "image": null, "age": "17",
        }},
    ]});
    title
}

fn airing() -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let rows: Vec<_> = (0..NAMES.len())
        .map(|index| {
            json!({
                "id": index + 70, "airingAt": now + 600 + 300 * index as u64,
                "episode": index + 2, "mediaId": index + 1, "media": media(index),
            })
        })
        .collect();

    json!({
        "pageInfo": {"currentPage": 1, "perPage": 50, "hasNextPage": false},
        "airingSchedules": rows,
    })
}

fn anilist_answer(request: &Request, entry: &mut Value, changes: &Changes) -> Response {
    let asked = request.json();
    let name = asked["operationName"].as_str().unwrap_or_default();
    let id = asked["variables"]["id"].as_u64().unwrap_or(1) as usize;
    let title = if id == 1 {
        first_title()
    } else {
        media((id - 1) % NAMES.len())
    };
    let every: Vec<_> = (0..NAMES.len()).map(media).collect();

    let answer = match name {
        "TitleInfoById" | "BaseAnimeById" | "AnimeDetailsById" | "CompleteAnimeById"
        | "WatchRelationsById" => json!({"data": {"Media": title}}),
        "AnimeAiringSchedule" | "ListRecentAnime" => json!({"data": {"Page": airing()}}),
        "ListAnime" | "ListCardsQuery" => json!({"data": {"Page": {
            "pageInfo": {"currentPage": 1, "perPage": 50, "hasNextPage": false},
            "media": every,
        }}}),
        _ => return list_answer(request, entry, changes),
    };

    Response::new(200, answer.to_string())
}

fn turns_the_seasons(size: PhysicalSize) {
    let live = Live::new(size);
    let theatre = live.theatre();
    let page = live.ui.global::<TitleData>();
    let first = || {
        page.get_episodes()
            .iter()
            .next()
            .map(|episode| episode.title.to_string())
            .unwrap_or_default()
    };

    theatre.add_a_season();
    sign_in(&live, &theatre);
    open_series(&live);
    live.press_named(&live.starting("Season 2"));
    live.until("the second season", || first() == LATER_EPISODE);
    live.rest();
    live.take("live", "second-season");
    live.press_named(&live.starting("Season 1"));
    live.until("the first season", || first() == EPISODES[0]);

    assert!(theatre.unknown().is_empty(), "{:#?}", theatre.unknown());
}

fn follows_the_feeds(size: PhysicalSize) {
    let live = Live::new(size);
    let spotlight = live.ui.global::<SpotlightData>();
    let shown = |name: &str| live.offered().iter().any(|offer| offer.contains(name));

    let list = live.session.runtime.block_on({
        let mut entry = first_entry();

        Server::start(move |request| anilist_answer(request, &mut entry, &Changes::default()))
    });

    live.app
        .tracking()
        .unwrap()
        .keep_anilist_at(list.base.clone())
        .unwrap();
    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    live.session.router.open(Page::Home);
    live.rest();
    live.take("live", "anilist-home");

    assert!(live.reach("Schedule"));

    live.until("the schedule", || live.ui.get_page() == PageKind::Schedule);
    live.rest();
    live.press_named("Following");
    live.until("the followed titles", || shown(LISTED));
    live.rest();
    live.take("live", "schedule-following");
    live.press_named(&live.containing(LISTED));
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.press_named("Related");
    live.until("the related titles", || shown(SEQUEL));
    live.rest();
    live.take("live", "related");
    live.press_named("Characters");
    live.until("the characters", || live.placed_named(HERO).is_some());
    live.rest();
    live.take("live", "characters");

    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Discover"));

    live.session.shell.load_discover(
        live.session.runtime.handle(),
        loader::Source::Offline,
        false,
    );
    live.until("the feeds", || live.named(PLACEHOLDER).is_some());
    live.rest();
    live.take("live", "discover");
    live.press_named("Manga");
    live.rest();
    live.take("live", "discover-manga");
    live.press_named("Anime");
    live.rest();
    live.open_named(PLACEHOLDER);
    live.until("a title of Discover", || {
        live.ui.get_page() == PageKind::Title
    });
    live.session.router.open(Page::Home);
    live.rest();

    live.press_named("Search");
    live.until("Spotlight", || spotlight.get_open());
    live.rest();
    live.write(&live.written_fields()[0], LINK);
    live.until("the answer", || live.named("Open in browser").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "pasted-link");
    live.press_named("Open in browser");
    live.live(Duration::from_millis(200));

    assert_eq!(browser::OPENED.lock().as_slice(), [LINK]);
}

#[test]
fn seasons_answer_on_a_phone() {
    if runs_alone(ALONE, "seasons_answer_on_a_phone") {
        turns_the_seasons(PHONE);
    }
}

#[test]
fn seasons_answer_on_a_tablet() {
    if runs_alone(ALONE, "seasons_answer_on_a_tablet") {
        turns_the_seasons(TABLET);
    }
}

#[test]
fn feeds_and_links_open_on_a_phone() {
    if runs_alone(ALONE, "feeds_and_links_open_on_a_phone") {
        follows_the_feeds(PHONE);
    }
}

#[test]
fn feeds_and_links_open_on_a_tablet() {
    if runs_alone(ALONE, "feeds_and_links_open_on_a_tablet") {
        follows_the_feeds(TABLET);
    }
}
