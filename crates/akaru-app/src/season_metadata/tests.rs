use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_anilist::AniList;
use akaru_ids::{CatalogId, Dataset, Entry, EntryKind};
use akaru_metadata::MetadataEndpoints;
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::MemorySecretStore;
use akaru_servers::{Artwork, Endpoint, MediaKind};
use akaru_types::{IdLinks, ImdbId, ServerId, ServerItemId, TmdbKey, TvdbId};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::{
    EpisodeRef, MediaIds, MediaOptions, MediaTarget, PlaybackIdentity, StartConfig, StartupOptions,
    View, media_tests::replay::Replay,
};

fn server_show() -> Item {
    Item {
        key: TitleKey::Server {
            server: ServerId::new("jf"),
            item: ServerItemId::new("show"),
        },
        id: ServerItemId::new("show"),
        title: "Starlight".to_owned(),
        overview: Some("Show summary".to_owned()),
        genres: Vec::new(),
        kind: MediaKind::Series,
        library: None,
        parent: None,
        series: None,
        series_title: None,
        year: Some(2022),
        season: None,
        episode: None,
        duration: None,
        progress: Duration::ZERO,
        played: false,
        last_played: None,
        date_added: None,
        album_title: None,
        ids: IdLinks::default(),
        artwork: Artwork {
            poster: Some("/Items/show/Images/Primary".to_owned()),
            backdrop: Some("/Items/show/Images/Backdrop/0".to_owned()),
            logo: None,
        },
    }
}

#[test]
fn server_item_ignores_inherited_show_art_and_overview() {
    let mut show = server_show();

    let mut season = Item {
        key: TitleKey::Server {
            server: ServerId::new("jf"),
            item: ServerItemId::new("s2"),
        },
        id: ServerItemId::new("s2"),
        title: "Season 2".to_owned(),
        overview: Some("Show summary".to_owned()),
        kind: MediaKind::Season,
        series: Some(ServerItemId::new("show")),
        year: Some(2024),
        season: Some(2),
        artwork: Artwork {
            poster: Some("/Items/s2/Images/Primary".to_owned()),
            backdrop: Some("/Items/show/Images/Backdrop/0".to_owned()),
            logo: None,
        },
        ..show.clone()
    };

    let extracted = server_item_season_metadata(Some(&show), &season, 10);

    assert_eq!(
        extracted.poster.as_deref(),
        Some("/Items/s2/Images/Primary")
    );
    assert_eq!(extracted.backdrop, None);
    assert_eq!(extracted.overview, None);
    assert_eq!(extracted.year, Some(2024));
    assert_eq!(extracted.episode_count, Some(10));

    season.overview = Some("Season two heads north.".to_owned());
    season.artwork.backdrop = Some("/Items/s2/Images/Backdrop/0".to_owned());
    show.artwork.poster = None;

    let distinct = server_item_season_metadata(Some(&show), &season, 10);

    assert_eq!(
        distinct.backdrop.as_deref(),
        Some("/Items/s2/Images/Backdrop/0")
    );
    assert_eq!(
        distinct.overview.as_deref(),
        Some("Season two heads north.")
    );
}

#[test]
fn merge_respects_source_order_and_replaces_generic_season_title() {
    let mut target = SeasonMetadata {
        title: Some("Season 2".to_owned()),
        poster: Some("/server/poster.jpg".to_owned()),
        year: Some(2024),
        ..SeasonMetadata::default()
    };
    let tmdb = SeasonMetadata {
        title: Some("The Storm Gate".to_owned()),
        overview: Some("TMDB overview".to_owned()),
        poster: Some("https://image.tmdb.org/t/p/w500/tmdb.jpg".to_owned()),
        air_date: Some("2024-04-06".to_owned()),
        episode_count: Some(12),
        ..SeasonMetadata::default()
    };
    let anilist = SeasonMetadata {
        title: Some("AniList Season 2".to_owned()),
        overview: Some("AniList overview".to_owned()),
        backdrop: Some("https://s4.anilist.co/banner.jpg".to_owned()),
        ..SeasonMetadata::default()
    };

    merge_season_metadata(&mut target, &tmdb, Some(2));
    merge_season_metadata(&mut target, &anilist, Some(2));

    assert_eq!(target.title.as_deref(), Some("The Storm Gate"));
    assert_eq!(target.poster.as_deref(), Some("/server/poster.jpg"));
    assert_eq!(target.overview.as_deref(), Some("TMDB overview"));
    assert_eq!(
        target.backdrop.as_deref(),
        Some("https://s4.anilist.co/banner.jpg")
    );
    assert_eq!(target.year, Some(2024));
    assert_eq!(target.air_date.as_deref(), Some("2024-04-06"));
    assert_eq!(target.episode_count, Some(12));
}

fn plex_options(server: &Replay, provider: &Replay) -> (Replay, MediaOptions) {
    let mut account_steps: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/servers/plex/sign-in.json"
    ))
    .unwrap();

    account_steps[3]["response"][1]["connections"] = json!([
        {"uri": server.base.as_str(), "address": "127.0.0.1", "local": true, "relay": false}
    ]);

    let account = Replay::start(&serde_json::to_string(&account_steps).unwrap());
    let endpoint = Endpoint::lan_http(account.base.join("/api/v2").unwrap());

    let options = MediaOptions {
        plex_metadata: Some(Endpoint::lan_http(provider.base.clone())),
        plex: Some((
            endpoint.clone(),
            endpoint,
            account.base.join("/auth").unwrap(),
        )),
        ..Default::default()
    };

    (account, options)
}

async fn connect_plex(app: &App) -> ServerId {
    let sign_in = app.start_plex_sign_in().await.unwrap();
    let crate::SignInState::PlexPin { id, .. } = sign_in else {
        panic!("expected plex pin");
    };

    let _ = app.poll_sign_in(id.clone()).await.unwrap();
    let crate::SignInState::ChoosePlexServer { resources, .. } =
        app.poll_sign_in(id.clone()).await.unwrap()
    else {
        panic!("expected server list");
    };
    let connected = app
        .select_plex_server(id, resources[0].id.clone(), true)
        .await
        .unwrap();

    connected.id
}

#[tokio::test]
async fn plex_season_enrichment_fetches_season_item_and_caches_it() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());
    let playback: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/servers/plex/playback.json"
    ))
    .unwrap();
    let root = json!({
        "method": "GET",
        "path": "/",
        "headers": {"x-plex-token": "test-server-token"},
        "response": {"MediaContainer": {"machineIdentifier": "plex-server"}}
    });
    let show = json!({
        "method": "GET",
        "path": "/library/metadata/show",
        "response": {"MediaContainer": {"Metadata": [{
            "ratingKey": "show", "type": "show", "title": "Northern Wind",
            "guid": "plex://show/0123456789abcdef01234567",
            "summary": "Show summary", "thumb": "/library/metadata/show/thumb/1"
        }]}}
    });
    let show_children = json!({
        "method": "GET",
        "path": "/library/metadata/show/children",
        "response": {"MediaContainer": {"Metadata": [
            {"ratingKey": "s1", "type": "season", "title": "Season 1", "index": 1},
            {"ratingKey": "s2", "type": "season", "title": "Season 2", "index": 2}
        ]}}
    });
    let s1_episodes = json!({
        "method": "GET",
        "path": "/library/metadata/s1/children",
        "response": {"MediaContainer": {"Metadata": [
            {"ratingKey": "e1", "type": "episode", "title": "Ep 1", "index": 1, "parentIndex": 1}
        ]}}
    });
    let s2_episodes = json!({
        "method": "GET",
        "path": "/library/metadata/s2/children",
        "response": {"MediaContainer": {"Metadata": [
            {"ratingKey": "e2", "type": "episode", "title": "Ep 2", "index": 1, "parentIndex": 2}
        ]}}
    });
    let s1_detail = json!({
        "method": "GET",
        "path": "/library/metadata/s1",
        "response": {"MediaContainer": {"Metadata": [{
            "ratingKey": "s1", "parentRatingKey": "show", "type": "season",
            "title": "Season 1", "index": 1,
            "thumb": "/library/metadata/s1/thumb/10",
            "summary": "Season 1 summary", "year": 2022
        }]}}
    });
    let s2_detail = json!({
        "method": "GET",
        "path": "/library/metadata/s2",
        "response": {"MediaContainer": {"Metadata": [{
            "ratingKey": "s2", "parentRatingKey": "show", "type": "season",
            "title": "The Storm Gate", "index": 2,
            "thumb": "/library/metadata/s2/thumb/20",
            "art": "/library/metadata/s2/art/20",
            "summary": "Season 2 crosses the storm gate.", "year": 2024
        }]}}
    });

    let steps = [
        playback[0].clone(),
        root,
        show,
        show_children,
        s1_episodes,
        s2_episodes,
        s1_detail,
        s2_detail,
    ];
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let provider = Replay::start(
        r#"[{
            "method":"GET", "path":"/library/metadata/0123456789abcdef01234567/children",
            "headers":{"x-plex-token":"test-token"},
            "response":{"MediaContainer":{"Metadata":[
                {"type":"season","index":2,"title":"Provider second","summary":"Provider summary",
                 "year":2025,"thumb":"https://images.plex.tv/second.jpg"},
                {"type":"season","index":0,"title":"Specials"},
                {"type":"season","index":1,"title":"Provider first","art":"https://images.plex.tv/first.jpg"}
            ]}}
        }]"#,
    );

    let (account, options) = plex_options(&server, &provider);
    let app = App::start_internal(
        StartConfig {
            database_path: dir.path().join("akaru.redb"),
            synthetic_catalog: false,
        },
        secrets,
        options,
    )
    .await
    .unwrap();
    let show_key = TitleKey::Server {
        server: connect_plex(&app).await,
        item: ServerItemId::new("show"),
    };

    let view = app.server_title(show_key.clone()).await.unwrap();
    let seasons: Vec<_> = view.seasons.snapshot().iter().cloned().collect();

    let enriched = app.enrich_seasons(&show_key, seasons.clone(), false).await;
    let cached = app.enrich_seasons(&show_key, seasons.clone(), false).await;
    let offline = app.enrich_seasons(&show_key, seasons, true).await;

    assert_eq!(enriched[0].name, "Provider first");
    assert_eq!(
        enriched[0].metadata.backdrop.as_deref(),
        Some("https://images.plex.tv/first.jpg")
    );
    assert_eq!(cached[0].metadata, enriched[0].metadata);
    assert_eq!(offline[0].metadata, enriched[0].metadata);
    assert_eq!(enriched[0].metadata.year, Some(2022));
    assert_eq!(
        enriched[1].metadata.title.as_deref(),
        Some("The Storm Gate")
    );
    assert_eq!(
        enriched[1].metadata.poster.as_deref(),
        Some("/library/metadata/s2/thumb/20")
    );
    assert_eq!(
        enriched[1].metadata.backdrop.as_deref(),
        Some("/library/metadata/s2/art/20")
    );
    assert_eq!(
        enriched[1].metadata.overview.as_deref(),
        Some("Season 2 crosses the storm gate.")
    );
    assert_eq!(enriched[1].metadata.year, Some(2024));
    assert_eq!(cached[1].metadata, enriched[1].metadata);

    app.shutdown().await;
    server.finish();
    account.finish();
    provider.finish();
}

async fn metadata_fixture(
    dir: &tempfile::TempDir,
    tmdb_hits: Arc<AtomicUsize>,
    anilist_hits: Arc<AtomicUsize>,
    media: MediaOptions,
) -> (App, tokio::task::JoinHandle<()>) {
    let router = Router::new()
        .route(
            "/zip/mappings",
            get(|| async {
                Json(json!({
                    "mappings": {"anilist_id": 202, "thetvdb_id": 77, "type": "TV"},
                    "episodes": {"1": {"tvdbShowId": 77, "seasonNumber": 2, "episodeNumber": 1}}
                }))
            }),
        )
        .route(
            "/tmdb/tv/88/season/2",
            get(|| async { Json(json!({ "poster_path": "/show.jpg", "episodes": [] })) }),
        )
        .route(
            "/tmdb/tv/99/season/2",
            get({
                let tmdb_hits = Arc::clone(&tmdb_hits);
                move || {
                    tmdb_hits.fetch_add(1, Ordering::SeqCst);
                    async {
                        Json(json!({
                            "name": "The Storm Gate",
                            "overview": "TMDB season 2 overview.",
                            "air_date": "2024-04-06",
                            "poster_path": "/storm-gate.jpg",
                            "episodes": [{"episode_number": 1}, {"episode_number": 2}]
                        }))
                    }
                }
            }),
        )
        .route(
            "/tmdb/tv/99/season/1",
            get(|| async {
                Json(json!({
                    "name": "Season 1",
                    "overview": "TMDB season 1 overview.",
                    "air_date": "2022-01-10",
                    "poster_path": "/s1.jpg",
                    "episodes": [{"episode_number": 1}]
                }))
            }),
        )
        .route(
            "/anilist",
            post(
                |State(hits): State<Arc<AtomicUsize>>, Json(body): Json<Value>| async move {
                    hits.fetch_add(1, Ordering::SeqCst);

                    let id = body["variables"]["id"].as_i64().unwrap_or_default();

                    if body["operationName"] == "WatchRelationsById" {
                        let mut response: Value = serde_json::from_str(include_str!(
                            "../../../akaru-anilist/tests/fixtures/public-anime.json"
                        ))
                        .unwrap();

                        let media = &mut response["data"]["Media"];

                        media["id"] = json!(id);
                        media["episodes"] = json!(1);
                        media["relations"] = json!({"edges": []});
                        return Json(response);
                    }

                    let (title, cover, banner, desc, year, count) = if id == 202 {
                        (
                            "Split Anime: Arc Two",
                            "https://s4.anilist.co/arc2-cover.jpg",
                            "https://s4.anilist.co/arc2-banner.jpg",
                            "AniList arc two description.",
                            2024,
                            12,
                        )
                    } else {
                        (
                            "Split Anime",
                            "https://s4.anilist.co/arc1-cover.jpg",
                            "https://s4.anilist.co/arc1-banner.jpg",
                            "AniList arc one description.",
                            2022,
                            24,
                        )
                    };
                    Json(json!({
                        "data": {
                            "Media": {
                                "id": id,
                                "title": {
                                    "english": title,
                                    "romaji": title,
                                    "native": null,
                                    "userPreferred": title
                                },
                                "format": "TV",
                                "coverImage": {
                                    "extraLarge": cover,
                                    "large": null,
                                    "medium": null,
                                    "color": null
                                },
                                "bannerImage": banner,
                                "episodes": count,
                                "chapters": null,
                                "volumes": null,
                                "genres": [],
                                "seasonYear": year,
                                "startDate": {"year": year, "month": 4, "day": 1},
                                "season": "SPRING",
                                "weightedScore": null,
                                "isAdult": false,
                                "countryOfOrigin": "JP",
                                "description": desc,
                                "synonyms": [],
                                "studios": null,
                                "trailer": null,
                                "rankings": [],
                                "characters": null
                            }
                        }
                    }))
                },
            ),
        )
        .with_state(anilist_hits);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server_task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let dataset = Dataset::new(
        vec![
            Entry {
                ids: vec![CatalogId::AniList(101), CatalogId::TmdbSeries(99)],
                kind: EntryKind::Tv,
                tmdb_season: Some(1),
                ..Entry::default()
            },
            Entry {
                ids: vec![
                    CatalogId::AniList(202),
                    CatalogId::TmdbSeries(99),
                    CatalogId::TvdbSeries(55),
                    CatalogId::Imdb("tt1234567".into()),
                ],
                kind: EntryKind::Tv,
                tmdb_season: Some(2),
                ..Entry::default()
            },
            Entry {
                ids: vec![CatalogId::AniList(303), CatalogId::TvdbMovie(42)],
                kind: EntryKind::Movie,
                ..Entry::default()
            },
        ],
        Vec::new(),
    );
    let endpoints = MetadataEndpoints {
        tmdb: format!("{base}/tmdb/"),
        ani_zip: format!("{base}/zip/"),
        ..MetadataEndpoints::default()
    };

    let app = App::start_with_media(
        StartConfig {
            database_path: dir.path().join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        StartupOptions {
            id_mappings: Some(Arc::new(dataset.index())),
            online_metadata: true,
            tmdb_api_key: Some("fixture-key".to_owned()),
            metadata_endpoints: Some(endpoints),
            metadata_address_policy: Some(AddressPolicy::AllowPrivate),
            ..StartupOptions::default()
        },
        media,
    )
    .await
    .unwrap();

    {
        let tracking = app.tracking().unwrap();
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            request_timeout: Duration::from_secs(3),
            ..ClientProfile::default()
        })
        .unwrap();

        let anilist = Arc::new(
            AniList::with_client(
                tracking.profile_id().clone(),
                app.scope.store(),
                Arc::new(MemorySecretStore::default()),
                format!("{base}/anilist"),
                client,
            )
            .unwrap(),
        );

        *tracking.anilist.lock() = Some(anilist);
    }

    (app, server_task)
}

#[tokio::test]
async fn cached_server_episodes_use_public_series_ids_and_never_server_art() {
    let dir = tempfile::tempdir().unwrap();
    let (app, server_task) = metadata_fixture(
        &dir,
        Default::default(),
        Default::default(),
        MediaOptions::default(),
    )
    .await;
    let (_, profile) = app.media_profile().unwrap();
    let mut show = server_show();

    let episode = Item {
        key: TitleKey::Server {
            server: ServerId::new("jf"),
            item: ServerItemId::new("episode"),
        },
        id: ServerItemId::new("episode"),
        series: Some(show.id.clone()),
        kind: MediaKind::Episode,
        season: Some(2),
        episode: Some(1),
        ..show.clone()
    };
    let key = episode.key.clone();

    show.artwork.poster = Some("https://server.invalid/cover?api_key=secret".into());
    profile.items.write().insert(key.clone(), episode);
    profile.items.write().insert(show.key.clone(), show.clone());

    assert_eq!(app.public_poster(&key, None).await, None);

    show.ids.tmdb = Some(TmdbKey {
        id: 88,
        kind: TmdbKind::Tv,
    });
    profile.items.write().insert(show.key.clone(), show.clone());

    let tmdb = app.public_poster(&key, None).await;

    assert_eq!(
        tmdb.as_deref(),
        Some("https://image.tmdb.org/t/p/w500/show.jpg")
    );

    show.ids.tmdb = Some(TmdbKey {
        id: 99,
        kind: TmdbKind::Tv,
    });
    profile.items.write().insert(show.key.clone(), show);

    let anilist = app.public_poster(&key, None).await;

    assert_eq!(
        anilist.as_deref(),
        Some("https://s4.anilist.co/arc2-cover.jpg")
    );

    app.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn server_posters_resolve_by_season_from_public_ids_and_fall_back_to_public_providers() {
    let dir = tempfile::tempdir().unwrap();
    let (app, server_task) = metadata_fixture(
        &dir,
        Default::default(),
        Default::default(),
        MediaOptions::default(),
    )
    .await;
    let key = TitleKey::Server {
        server: ServerId::new("plex"),
        item: ServerItemId::new("episode"),
    };
    let mut identity = PlaybackIdentity::new(key.clone(), EpisodeRef::Main { number: 1 });
    let tmdb = TmdbKey {
        id: 99,
        kind: TmdbKind::Tv,
    };

    for ids in [
        MediaIds {
            tvdb: Some(TvdbId::new(55)),
            ..Default::default()
        },
        MediaIds {
            tmdb: Some(tmdb),
            ..Default::default()
        },
        MediaIds {
            imdb: Some(ImdbId::new("tt1234567")),
            ..Default::default()
        },
        MediaIds {
            tvdb: Some(TvdbId::new(77)),
            ..Default::default()
        },
    ] {
        identity.history = Some(MediaTarget::episode(ids, 2, 1));

        let poster = app.public_poster(&key, Some(&identity)).await;

        assert_eq!(
            poster.as_deref(),
            Some("https://s4.anilist.co/arc2-cover.jpg"),
            "{:?}",
            identity.history
        );
    }

    identity.history = Some(MediaTarget::episode(MediaIds::default(), 2, 1));

    assert_eq!(app.public_poster(&key, Some(&identity)).await, None);

    app.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn tmdb_and_split_anilist_entries_enrich_and_cache_seasons() {
    let dir = tempfile::tempdir().unwrap();
    let tmdb_calls = Arc::new(AtomicUsize::new(0));
    let anilist_calls = Arc::new(AtomicUsize::new(0));
    let pms = Replay::start(
        r#"[
            {"method":"GET","path":"/identity","response":{"MediaContainer":{"machineIdentifier":"plex-server","version":"1.43.0"}}},
            {"method":"GET","path":"/","response":{"MediaContainer":{"machineIdentifier":"plex-server"}}}
        ]"#,
    );
    let provider = Replay::start(
        r#"[
            {"method":"GET","path":"/library/metadata/matches",
             "query":{"type":"2","guid":"tmdb://99","includeGuids":"1"},
             "headers":{"x-plex-token":"test-token"},
             "response":{"MediaContainer":{"Metadata":[{"type":"show","guid":"plex://show/0123456789abcdef01234567",
                 "Guid":[{"id":"tmdb://99"}]}]}}},
            {"method":"GET","path":"/library/metadata/0123456789abcdef01234567/children","status":404},
            {"method":"GET","path":"/library/metadata/0123456789abcdef01234567/children",
             "response":{"MediaContainer":{"Metadata":[
                {"type":"season","index":2,"title":"Plex arc","summary":"Provider summary","leafCount":10}
             ]}}}
        ]"#,
    );

    let (account, options) = plex_options(&pms, &provider);

    let (app, server_task) =
        metadata_fixture(&dir, tmdb_calls.clone(), anilist_calls.clone(), options).await;
    let server = ServerId::new("plex");

    let make_season = |n: u32| ServerSeason {
        key: TitleKey::Server {
            server: server.clone(),
            item: ServerItemId::new(format!("s{n}")),
        },
        number: Some(n),
        name: format!("Season {n}"),
        metadata: SeasonMetadata::default(),
        episodes: View::new(app.view_scope(&app.scope.current_profile()), Vec::new()),
    };
    let seasons = vec![make_season(1), make_season(2)];
    let key = TitleKey::Tmdb(TmdbKey {
        id: 99,
        kind: TmdbKind::Tv,
    });

    let enriched = app.enrich_seasons(&key, seasons.clone(), false).await;
    let cached = app.enrich_seasons(&key, seasons.clone(), true).await;

    assert_eq!(tmdb_calls.load(Ordering::SeqCst), 1);
    assert_eq!(anilist_calls.load(Ordering::SeqCst), 2);
    assert_eq!(enriched[1].name, "The Storm Gate");
    assert_eq!(
        enriched[1].metadata.poster.as_deref(),
        Some("https://image.tmdb.org/t/p/w500/storm-gate.jpg")
    );
    assert_eq!(
        enriched[1].metadata.backdrop.as_deref(),
        Some("https://s4.anilist.co/arc2-banner.jpg")
    );
    assert_eq!(
        enriched[1].metadata.overview.as_deref(),
        Some("TMDB season 2 overview.")
    );
    assert_eq!(enriched[1].metadata.year, Some(2024));
    assert_eq!(enriched[1].metadata.episode_count, Some(2));
    assert_eq!(cached[1].metadata, enriched[1].metadata);

    connect_plex(&app).await;

    let movie = TitleKey::Tmdb(TmdbKey {
        id: 99,
        kind: TmdbKind::Movie,
    });
    let skipped = app.enrich_seasons(&movie, seasons.clone(), false).await;
    let anime_movie = TitleKey::AniList(AniListId::new(303));

    app.persist_anilist_season(303, &SeasonMetadata::default());

    let skipped_anime = app
        .enrich_seasons(&anime_movie, seasons.clone(), false)
        .await;
    let offline_miss = app.enrich_seasons(&key, seasons.clone(), true).await;
    let failed = app.enrich_seasons(&key, seasons.clone(), false).await;

    assert_ne!(skipped[1].name, "Plex arc");
    assert_ne!(skipped_anime[1].name, "Plex arc");
    assert_eq!(offline_miss[1].metadata, enriched[1].metadata);
    assert_eq!(failed[1].metadata, enriched[1].metadata);

    let anime = TitleKey::AniList(AniListId::new(101));
    let connected = app.enrich_seasons(&anime, seasons.clone(), false).await;
    let online_hit = app.enrich_seasons(&key, seasons.clone(), false).await;
    let offline_hit = app.enrich_seasons(&anime, seasons, true).await;
    let second = &connected[1];

    assert_eq!(second.name, "Plex arc");
    assert_eq!(
        second.metadata.overview.as_deref(),
        Some("Provider summary")
    );
    assert_eq!(second.metadata.episode_count, Some(10));
    assert_eq!(second.metadata.poster, enriched[1].metadata.poster);
    assert_eq!(second.metadata.backdrop, enriched[1].metadata.backdrop);
    assert_eq!(connected[0].metadata, enriched[0].metadata);
    assert_eq!(online_hit[1].metadata, second.metadata);
    assert_eq!(offline_hit[1].metadata, second.metadata);
    assert_eq!(tmdb_calls.load(Ordering::SeqCst), 1);
    assert_eq!(anilist_calls.load(Ordering::SeqCst), 2);

    app.shutdown().await;
    provider.finish();
    account.finish();
    pms.finish();
    server_task.abort();
}
