use std::{fs, path::Path, sync::Arc, time::Duration};

use akaru_library::CandidateFormat;
use akaru_secrets::MemorySecretStore;
use serde_json::{Value, json};

use super::{RankedHit, merge};
use crate::{
    AniListId, AniListKind, App, ArtworkSet, Candidate, Card, MediaBrowserKind, Route,
    SearchFilters, SearchHit, SearchScope, SearchSource, ServerId, ServerTitleView, StartConfig,
    TitleKey, TitleKind, ViewUpdate, media::MediaOptions, media_tests::replay::Replay,
};

const DISCOVERED: AniListId = AniListId::new(123);

fn discovered() -> Card {
    Card {
        key: TitleKey::AniList(DISCOVERED),
        title: "Northern Signal".into(),
        kind: TitleKind::Anime,
        year: 2026,
        score: None,
        artwork: ArtworkSet {
            poster: None,
            backdrop: None,
            logo: None,
        },
        genres: Vec::new(),
        episode_count: 12,
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        server_copy: None,
        episode: None,
    }
}

async fn offline(path: &Path) -> App {
    let app = App::start(
        StartConfig {
            database_path: path.join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .await
    .unwrap();

    app.set_offline_mode(true).unwrap();
    app
}

async fn episodes_shown_after_opening(app: &App) -> usize {
    let ServerTitleView { title, seasons } = app
        .anilist_search_title_with_preview(
            DISCOVERED,
            AniListKind::Anime,
            Some((discovered(), String::new())),
        )
        .await
        .unwrap();

    drop(seasons);

    let mut shown = title.episodes.subscribe().unwrap();

    let update = tokio::time::timeout(Duration::from_secs(5), shown.recv())
        .await
        .unwrap();

    match update {
        Some(ViewUpdate::Snapshot(episodes)) => episodes.len(),
        other => panic!("no episodes arrived: {}", other.is_some()),
    }
}

#[tokio::test]
async fn a_discovered_title_keeps_its_episodes_once_its_seasons_are_read() {
    let directory = tempfile::tempdir().unwrap();
    let app = offline(directory.path()).await;

    assert_eq!(episodes_shown_after_opening(&app).await, 12);
}

#[tokio::test]
async fn a_discovered_title_that_is_in_the_library_shows_its_episodes() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let app = offline(directory.path()).await;
    let mut candidate = Candidate::new(TitleKey::AniList(DISCOVERED), "Northern Signal");

    candidate.format = CandidateFormat::Tv;
    candidate.season = Some(1);
    candidate.episode_count = Some(12);
    app.replace_library_candidates(vec![candidate]);
    fs::create_dir(&media).unwrap();
    fs::write(media.join("Northern Signal - 01 [1080p H264].mkv"), []).unwrap();
    app.add_library_root(media).await.unwrap();

    assert!(
        app.catalog_title(TitleKey::AniList(DISCOVERED))
            .await
            .is_ok()
    );
    assert_eq!(episodes_shown_after_opening(&app).await, 12);
}

fn server(id: &str, hits: Value, status: u16) -> Replay {
    let sign_in: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/servers/jellyfin/sign-in.json"
    ))
    .unwrap();
    let mut discovery = sign_in[0].clone();
    let mut search = json!({
        "method": "GET",
        "path": "/Items",
        "headers": {"x-emby-token": "test-token"},
        "query": {"SearchTerm": "The Orbit", "IncludeItemTypes": "Movie,Series", "Limit": "48"},
        "status": status
    });

    discovery["response"]["Id"] = json!(id);
    discovery["response"]["ServerName"] = json!(id);

    if status == 200 {
        search["response"] = json!({"Items": hits});
    }

    Replay::start(&serde_json::to_string(&[discovery, sign_in[1].clone(), search]).unwrap())
}

#[tokio::test]
async fn searches_multiple_mock_servers_and_keeps_ranked_results_when_one_fails() {
    let directory = tempfile::tempdir().unwrap();
    let first = server(
        "alpha",
        json!([
            {"Id": "inside", "Name": "Beyond The Orbit", "Type": "Movie"},
            {"Id": "episode", "Name": "The Orbit", "Type": "Episode"},
            {"Id": "prefix", "Name": "The Orbit Returns", "Type": "Series"},
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"},
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"},
            {"Id": "words", "Name": "Orbit Around The Sun", "Type": "Movie"}
        ]),
        200,
    );
    let second = server(
        "beta",
        json!([
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"}
        ]),
        200,
    );
    let failed = server("gamma", Value::Null, 403);
    let app = App::start_internal(
        StartConfig {
            database_path: directory.path().join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await
    .unwrap();

    let mut ids = Vec::new();

    for server in [&first, &second, &failed] {
        let summary = app
            .sign_in_with_password(
                MediaBrowserKind::Jellyfin,
                vec![server.base.to_string()],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();

        ids.push(summary.id);
    }

    let response = app
        .search(
            SearchFilters {
                query: "  The Orbit  ".to_owned(),
                ..Default::default()
            },
            SearchScope::Servers,
        )
        .await
        .unwrap();
    let titles = response
        .groups
        .iter()
        .map(|group| group.hits.iter().map(SearchHit::title).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let first_matches = &response.groups[0];

    assert_eq!(
        titles,
        [
            vec![
                "The Orbit",
                "The Orbit Returns",
                "Beyond The Orbit",
                "Orbit Around The Sun"
            ],
            vec!["The Orbit"]
        ]
    );
    assert!(matches!(&first_matches.source, SearchSource::Server { id, .. } if id == &ids[0]));
    assert!(matches!(&response.groups[1].source, SearchSource::Server { id, .. } if id == &ids[1]));
    assert_eq!(response.failures.len(), 1);
    assert!(
        matches!(&response.failures[0].source, SearchSource::Server { id, .. } if id == &ids[2])
    );
    assert!(matches!(
        &first_matches.hits[0],
        SearchHit::Title { route: Route::Title { key: TitleKey::Server { server, item }, .. }, .. }
            if server == &ids[0] && item.as_str() == "exact"
    ));

    app.shutdown().await;
    first.finish();
    second.finish();
    failed.finish();
}

#[test]
fn merges_sources_in_order_and_uses_normalized_aliases() {
    let hit = |name: &str, alias: &str| RankedHit {
        hit: SearchHit::Extension {
            id: name.to_owned(),
            name: name.to_owned(),
            kind: "Fixture".to_owned(),
        },
        aliases: vec![alias.to_owned()],
        rank: None,
    };
    let source = SearchSource::Server {
        id: ServerId::new("one"),
        name: "One".to_owned(),
    };
    let hits = vec![hit("The Orbit Returns", ""), hit("L’Orbite", "THE–ORBIT")];

    let response = merge(
        "the orbit",
        vec![
            (SearchSource::InstalledExtensions, Ok(hits)),
            (source.clone(), Ok(vec![hit("The Orbit Returns", "")])),
        ],
    );
    let titles = response.groups[1]
        .hits
        .iter()
        .map(SearchHit::title)
        .collect::<Vec<_>>();

    assert_eq!(response.groups[0].source, source);
    assert_eq!(titles, ["L’Orbite", "The Orbit Returns"]);
}

#[test]
fn ranked_search_maps_the_complete_anilist_filter_and_keeps_best_match_when_typing() {
    use akaru_anilist::{MediaFormat, MediaKind, MediaSeason, MediaSort, MediaStatus};

    let filters = SearchFilters {
        genres: vec!["Adventure".to_owned()],
        tag: Some("Swordplay".to_owned()),
        format: Some(MediaFormat::Tv),
        season: Some(MediaSeason::Fall),
        release: Some(MediaStatus::Finished),
        year: Some(2023),
        include_adult: Some(false),
        minimum_score: Some(80),
        ..Default::default()
    };
    let default = super::browse_filter(&filters, MediaKind::Anime, true);

    assert_eq!(default.search, None);
    assert_eq!(default.sort, [MediaSort::ScoreDesc]);
    assert_eq!(default.formats, [MediaFormat::Tv]);
    assert_eq!(default.season, Some(MediaSeason::Fall));
    assert_eq!(default.year, Some(2023));
    assert_eq!(default.statuses, [MediaStatus::Finished]);
    assert_eq!(default.tags, ["Swordplay"]);
    assert_eq!(default.genres, ["Adventure"]);
    assert_eq!(default.minimum_score, Some(80));
    assert!(!default.is_adult);

    let query = SearchFilters {
        query: "  Frieren  ".to_owned(),
        ..filters
    };
    let search = super::browse_filter(&query, MediaKind::Anime, true);

    assert_eq!(search.search.as_deref(), Some("Frieren"));
    assert_eq!(search.sort, [MediaSort::SearchMatch]);
}

#[test]
fn ranking_reuses_scratch_without_changing_unicode_or_alias_priority() {
    let mut scratch = String::new();
    let examples = [
        ("ΟΣ", "Φως", "ΟΣ", 0),
        ("L’ORBIT", "L’Orbite", "Science fiction", 1),
        ("SWORD ART", "Art of the Sword", "", 2),
        ("WORD", "Swords", "", 3),
        ("Voyage", "Different title", "", 4),
        ("---", "Different title", "", 4),
    ];

    for (query, name, alias, expected) in examples {
        assert_eq!(
            super::rank(&super::normalize(query), name, [alias], &mut scratch),
            expected,
            "{query:?} in {name:?}",
        );
    }

    assert_eq!(super::normalize("ΟΣ"), "ος");
}

#[test]
fn merge_keeps_the_best_duplicate_and_fills_the_result_limit() {
    let hit = |id: String, name: String| RankedHit {
        hit: SearchHit::Extension {
            id,
            name,
            kind: "Fixture".to_owned(),
        },
        aliases: Vec::new(),
        rank: None,
    };
    let mut hits = (0..100)
        .map(|n| hit(n.to_string(), format!("Title {n}")))
        .collect::<Vec<_>>();

    hits.push(hit("0".to_owned(), "Query".to_owned()));

    let response = merge("query", vec![(SearchSource::InstalledExtensions, Ok(hits))]);
    let hits = &response.groups[0].hits;

    assert_eq!(hits.len(), 48);
    assert_eq!(hits[0].title(), "Query");
    assert_eq!(hits[1].title(), "Title 1");
    assert_eq!(hits[47].title(), "Title 47");
}
