use std::time::Duration;

use akaru_servers::{Artwork, Hub, HubKind, Item, MediaKind};
use akaru_types::{HubId, IdLinks, ServerId, ServerItemId, TitleKey};
use time::OffsetDateTime;

use super::continue_watching::{
    continue_items, has_catalog_ids, next_items, same_continue_title, superseded,
};

fn episode(id: &str, series: &str, progress: u64, last_played: Option<&str>) -> Item {
    let item = ServerItemId::new(id);

    Item {
        key: TitleKey::Server {
            server: ServerId::new("plex"),
            item: item.clone(),
        },
        id: item,
        title: format!("Episode {id}"),
        overview: None,
        genres: Vec::new(),
        kind: MediaKind::Episode,
        library: None,
        parent: None,
        series: Some(ServerItemId::new(series)),
        series_title: Some(format!("Show {series}")),
        year: None,
        season: Some(1),
        episode: Some(1),
        duration: Some(Duration::from_secs(1440)),
        progress: Duration::from_secs(progress),
        played: false,
        last_played: last_played.map(str::to_owned),
        date_added: None,
        album_title: None,
        ids: IdLinks::default(),
        artwork: Artwork::default(),
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_700_000_400).unwrap()
}

fn hub(kind: HubKind, items: Vec<Item>) -> Hub {
    Hub {
        id: HubId::new(format!("{kind:?}")),
        title: String::new(),
        kind,
        items,
    }
}

#[test]
fn a_plex_show_key_alone_cannot_classify_a_continue_watching_title() {
    let mut ids = IdLinks {
        plex_show_key: Some("0123456789abcdef01234567".to_owned()),
        ..IdLinks::default()
    };

    assert!(!has_catalog_ids(&ids));

    ids.tvdb = Some(akaru_types::TvdbId::new(42));

    assert!(has_catalog_ids(&ids));
}

#[test]
fn in_progress_on_deck_items_continue_and_the_rest_come_next() {
    let hubs = vec![hub(
        HubKind::NextUp,
        vec![
            episode("a2", "a", 0, None),
            episode("b5", "b", 600, Some("1700000100")),
            episode("c1", "c", 0, None),
            episode("d3", "d", 90, Some("1700000200")),
        ],
    )];

    let continuing = continue_items(&hubs, now());
    let next = next_items(&hubs, &continuing);

    let continuing: Vec<_> = continuing.iter().map(|item| item.id.as_str()).collect();
    let next: Vec<_> = next.iter().map(|item| item.id.as_str()).collect();

    assert_eq!(continuing, ["d3", "b5"]);
    assert_eq!(next, ["a2", "c1"]);
}

#[test]
fn a_resume_point_left_behind_by_later_episodes_is_superseded() {
    let numbered = |id: &str, number: u32, progress: u64, played: Option<&str>| {
        let mut item = episode(id, "seraph", progress, played);

        item.episode = Some(number);
        item
    };
    let paused = numbered("9", 9, 840, Some("1700000000"));
    let finale_after = numbered("24", 24, 0, Some("1700900000"));
    let finale_before = numbered("24", 24, 0, Some("1699000000"));
    let special_after = {
        let mut item = numbered("s1", 1, 0, Some("1700900000"));

        item.season = Some(0);
        item
    };
    let undated = numbered("9", 9, 840, None);

    assert!(superseded(&paused, &[paused.clone(), finale_after.clone()]));
    assert!(!superseded(&paused, &[paused.clone(), finale_before]));
    assert!(!superseded(&paused, &[special_after]));
    assert!(!superseded(&paused, &[numbered("10", 10, 0, None)]));
    assert!(!superseded(&undated, &[finale_after]));
}

#[test]
fn an_explicit_lower_episode_rewatch_beats_a_dated_on_deck_fallback() {
    let mut current = episode("9", "show", 900, None);

    current.episode = Some(9);
    current.played = true;

    let mut old = episode("24", "show", 600, Some("1700000200"));

    old.episode = Some(24);
    old.played = true;

    let hubs = [
        hub(HubKind::NextUp, vec![old]),
        hub(HubKind::ContinueWatching, vec![current]),
    ];
    let continuing = continue_items(&hubs, now());

    assert_eq!(continuing.len(), 1);
    assert_eq!(continuing[0].episode, Some(9));
}

#[test]
fn conflicting_cross_provider_ids_preserve_both_resumes() {
    let mut a = episode("a1", "a", 80, None);
    let mut b = episode("b1", "b", 90, None);

    b.key = TitleKey::Server {
        server: ServerId::new("other"),
        item: b.id.clone(),
    };
    a.ids.tvdb = Some(akaru_types::TvdbId::new(10));
    b.ids.tvdb = a.ids.tvdb;
    a.ids.anilist = Some(akaru_types::AniListId::new(1));
    b.ids.anilist = Some(akaru_types::AniListId::new(2));

    assert!(!same_continue_title(&a, &&b));

    b.ids.anilist = a.ids.anilist;

    assert!(same_continue_title(&a, &&b));
}

#[test]
fn a_show_already_continuing_is_not_offered_again_as_next() {
    let hubs = vec![
        hub(
            HubKind::ContinueWatching,
            vec![episode("a2", "a", 0, Some("1700000300"))],
        ),
        hub(
            HubKind::NextUp,
            vec![episode("a3", "a", 0, None), episode("b1", "b", 0, None)],
        ),
    ];

    let continuing = continue_items(&hubs, now());
    let next = next_items(&hubs, &continuing);

    assert_eq!(continuing.len(), 1);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].id.as_str(), "b1");
}

#[test]
fn a_show_watched_lately_continues_with_its_next_episode() {
    let hubs = vec![
        hub(
            HubKind::ContinueWatching,
            vec![episode("film", "f", 600, Some("1700000100"))],
        ),
        hub(
            HubKind::NextUp,
            vec![
                episode("yesterday", "a", 0, Some("1699913600")),
                episode("minutes-ago", "b", 0, Some("2023-11-14T22:19:00Z")),
                episode("last-month", "c", 0, Some("1697400000")),
                episode("undated", "d", 0, None),
            ],
        ),
    ];

    let continuing = continue_items(&hubs, now());
    let next = next_items(&hubs, &continuing);

    let continuing: Vec<_> = continuing.iter().map(|item| item.id.as_str()).collect();
    let next: Vec<_> = next.iter().map(|item| item.id.as_str()).collect();

    assert_eq!(continuing, ["minutes-ago", "film", "yesterday"]);
    assert_eq!(next, ["last-month", "undated"]);
}
