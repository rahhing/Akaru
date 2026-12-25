use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_library::CandidateFormat;
use serde_json::{Value, json};
use url::Url;

use crate::{
    App, Availability, BingeCountdown, Candidate, CatalogPlayback, CopyLocation, EpisodeRef,
    LibraryQuery, MediaBrowserKind, MediaDuration, MemorySecretStore, NextAction, PlayOptions,
    PlaybackCue, QueueItem, SearchConditions, SearchScope, SearchSlot, ServerId, ServerItemId,
    SourcePin, StartConfig, TitleKey, TmdbKey, TmdbKind, media_tests::replay::Replay,
};

const EMBY_SIGN_IN: &str = include_str!("../../../../fixtures/servers/emby/sign-in-events.json");

fn server(steps: &[Value]) -> Replay {
    let mut auth: Vec<Value> = serde_json::from_str(EMBY_SIGN_IN).unwrap();

    auth[0]["response"]
        .as_object_mut()
        .unwrap()
        .remove("RemoteAddresses");
    auth.truncate(2);
    auth.extend_from_slice(steps);

    Replay::start(&serde_json::to_string(&auth).unwrap())
}

async fn start(path: &Path) -> App {
    App::start(
        StartConfig {
            database_path: path.join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .await
    .unwrap()
}

async fn connect(app: &App, server: &Replay) -> ServerId {
    app.sign_in_with_password(
        MediaBrowserKind::Emby,
        vec![server.base.join("/emby").unwrap().into()],
        "test-user".into(),
        "test-password".into(),
        true,
    )
    .await
    .unwrap()
    .id
}

fn key(server: &ServerId, item: &str) -> TitleKey {
    TitleKey::Server {
        server: server.clone(),
        item: ServerItemId::new(item),
    }
}

#[tokio::test]
async fn tmdb_links_local_and_server_episode_copies_and_pin_controls_playback() {
    let directory = tempfile::tempdir().unwrap();
    let media = directory.path().join("Media");
    let path = media.join("Northern Signal - 01 [1080p H264].mkv");
    let title = TitleKey::Tmdb(TmdbKey {
        kind: TmdbKind::Tv,
        id: 420,
    });
    let show = json!({
        "Id": "show", "Name": "Northern Signal", "Type": "Series",
        "ProviderIds": {"Tmdb": "420"}
    });
    let first = json!({
        "Id": "episode-1", "Name": "Northbound", "Type": "Episode",
        "SeriesId": "show", "ParentIndexNumber": 1, "IndexNumber": 1,
        "RunTimeTicks": 1_000_000_000
    });

    let server = server(&[
        json!({"method":"GET","path":"/emby/Users/viewer/Items/show","response":show}),
        json!({"method":"GET","path":"/emby/Shows/show/Seasons","response":{"TotalRecordCount":0,"Items":[]}}),
        json!({"method":"GET","path":"/emby/Items","query":{"ParentId":"show"},"response":{"TotalRecordCount":1,"Items":[first]}}),
        json!({"method":"GET","path":"/emby/Items","query":{"IncludeItemTypes":"Series","SearchTerm":"Northern Signal"},"response":{"Items":[show]}}),
        json!({"method":"POST","path":"/emby/Items/episode-1/PlaybackInfo","response":{"PlaySessionId":"playback-session","MediaSources":[{"Id":"lan-copy","SupportsDirectPlay":true}]}}),
    ]);
    let app = start(directory.path()).await;

    let lan = connect(&app, &server).await;
    let remote = ServerId::new("remote-fixture");
    let mut candidate = Candidate::new(title.clone(), "Northern Signal");

    candidate.format = CandidateFormat::Tv;
    candidate.season = Some(1);
    candidate.episode_count = Some(1);
    app.replace_library_candidates(vec![candidate]);
    fs::create_dir(&media).unwrap();
    fs::write(&path, []).unwrap();
    app.add_library_root(media.join(".")).await.unwrap();

    let raw = key(&lan, "show");
    let linked = app.catalog_title(raw.clone()).await.unwrap().title;
    let episodes = linked.episodes.snapshot();
    let mut episode = episodes[0].clone();
    let entries = app.library(LibraryQuery::default()).view().snapshot();
    let copies = app.episode_copies(&episode);

    assert_eq!(app.canonical_title(&raw), title);
    assert_eq!(app.server_copy(&title), Some(raw.clone()));
    assert_eq!(app.server_copy(&raw), Some(raw.clone()));
    assert_eq!(app.server_show(&key(&lan, "episode-1")), Some(raw.clone()));
    assert_eq!(app.server_show(&raw), None);
    assert_eq!(
        app.server_copy(&TitleKey::Tmdb(TmdbKey {
            kind: TmdbKind::Tv,
            id: 421,
        })),
        None
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].key, title);
    assert_eq!(linked.card.key, title);
    assert_eq!(episodes.len(), 1);
    assert_eq!(episode.reference, EpisodeRef::Main { number: 1 });
    assert_eq!(episode.title_key, title);
    assert_eq!(copies.len(), 2);
    assert!(matches!(copies[0].availability, Availability::LocalFile(_)));
    assert!(
        matches!(&copies[1].availability, Availability::ServerItem { server, item, .. }
        if server == &lan && item.as_str() == "episode-1")
    );

    episode.availability.insert(
        0,
        Availability::ServerItem {
            server: remote,
            item: ServerItemId::new("episode-1"),
            version: None,
        },
    );

    let copies = app
        .episode_copies(&episode)
        .into_iter()
        .map(|copy| copy.location)
        .collect::<Vec<_>>();
    let CatalogPlayback::Local {
        path: canonical,
        source,
        ..
    } = app
        .prepare_catalog_playback(&episode, None, PlayOptions::default())
        .await
        .unwrap()
    else {
        panic!("the default must pick the local copy");
    };
    let url = Url::parse(&source.parts[0].url).unwrap();

    assert_eq!(
        copies,
        [CopyLocation::Local, CopyLocation::Lan, CopyLocation::Remote]
    );
    assert_eq!(url.scheme(), "file");
    assert_eq!(canonical, path.canonicalize().unwrap());
    assert_eq!(url.to_file_path().unwrap(), canonical);

    app.pin_catalog_source(raw.clone(), Some(SourcePin::Server(lan.clone())))
        .await
        .unwrap();

    let pinned = app.episode_copies(&episode);
    let selected = app
        .prepare_catalog_playback(
            &episode,
            None,
            PlayOptions {
                start: Some(MediaDuration::default()),
                ..PlayOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(pinned[0].location, CopyLocation::Lan);
    assert!(matches!(selected, CatalogPlayback::Server(playback)
        if playback.source.parts[0].url.starts_with(server.base.as_str())));

    app.pin_catalog_source(raw, None).await.unwrap();

    assert_eq!(
        app.episode_copies(&episode)[0].location,
        CopyLocation::Local
    );

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn a_show_is_still_found_after_a_search_that_names_no_ids() {
    let directory = tempfile::tempdir().unwrap();
    let title = TitleKey::Tmdb(TmdbKey {
        kind: TmdbKind::Tv,
        id: 420,
    });
    let known = json!({
        "Id": "show", "Name": "Northern Signal", "Type": "Series",
        "ProviderIds": {"Tmdb": "420"}, "ImageTags": {"Primary": "cover"}
    });
    let found = json!({
        "Id": "show", "Name": "Northern Signal", "Type": "Series",
        "ImageTags": {"Primary": "cover"}
    });

    let server = server(&[
        json!({"method":"GET","path":"/emby/Users/viewer/Items/show","response":known}),
        json!({"method":"GET","path":"/emby/Shows/show/Seasons","response":{"TotalRecordCount":0,"Items":[]}}),
        json!({"method":"GET","path":"/emby/Items","query":{"ParentId":"show"},"response":{"TotalRecordCount":0,"Items":[]}}),
        json!({"method":"GET","path":"/emby/Items","query":{"SearchTerm":"Northern"},"response":{"Items":[found]}}),
    ]);
    let app = start(directory.path()).await;

    let raw = key(&connect(&app, &server).await, "show");
    let asked = SearchConditions::in_scope("Northern", &SearchScope::Servers);

    app.server_title(raw.clone()).await.unwrap();

    assert_eq!(app.server_copy(&title), Some(raw.clone()));

    let hits = app.search_slot(SearchSlot::Servers, &asked, 1).await.hits;

    let library = app.search_slot(SearchSlot::Library, &asked, 1).await.hits;
    let copies = [&hits, &library].map(|hits| {
        let card = hits[0].card().unwrap();

        (card.key.clone(), card.server_copy.clone())
    });

    assert_eq!(app.server_copy(&title), Some(raw.clone()));
    assert_eq!(
        copies,
        [(title.clone(), Some(raw.clone())), (title, Some(raw))]
    );

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn queue_reorders_without_losing_duplicates_and_playlist_replaces_it() {
    let directory = tempfile::tempdir().unwrap();
    let server = server(&[
        json!({"method":"GET","path":"/emby/Items","query":{"IncludeItemTypes":"Playlist"},"response":{"TotalRecordCount":1,"Items":[{"Id":"playlist","Type":"Playlist","Name":"Fixture picks"}]}}),
        json!({"method":"GET","path":"/emby/Playlists/playlist/Items","response":{"TotalRecordCount":4,"Items":[
            {"Id":"film-1","Type":"Movie","Name":"First film"},
            {"Id":"folder","Type":"Folder","Name":"Folder"},
            {"Id":"episode-1","Type":"Episode","Name":"First episode"},
            {"Id":"film-1","Type":"Movie","Name":"First film"}
        ]}}),
    ]);
    let app = start(directory.path()).await;

    let server_id = connect(&app, &server).await;
    let queue_item = |id: &str| QueueItem {
        key: key(&server_id, id),
        title: id.to_owned(),
    };
    let first = queue_item("queued-first");
    let second = queue_item("queued-second");
    let promoted = queue_item("promoted");

    app.add_to_queue(first.clone()).unwrap();
    app.add_to_queue(second.clone()).unwrap();
    app.add_to_queue(first.clone()).unwrap();
    app.play_next(promoted.clone()).unwrap();

    let ordered = app.queued_items().unwrap();

    assert_eq!(ordered, [promoted, first.clone(), second.clone(), first]);

    let sorted = |mut items: Vec<QueueItem>| {
        items.sort_by(|left, right| left.key.cmp(&right.key));

        items
    };
    let expected = sorted(ordered.clone());

    let reordered = (0..16).any(|_| {
        app.shuffle_queue().unwrap();

        let shuffled = app.queued_items().unwrap();
        let changed = shuffled != ordered;

        assert_eq!(sorted(shuffled), expected);

        changed
    });

    assert!(reordered, "shuffling should change the queue order");

    let playlists = app.server_playlists(Some(server_id.clone())).await.unwrap();
    let playlist = playlists[0].key.clone();
    let listed = app.server_playlist_items(playlist.clone()).await.unwrap();
    let playable = listed.iter().map(|item| &item.key).collect::<Vec<_>>();

    assert_eq!(playlists.len(), 1);
    assert_eq!(playlist, key(&server_id, "playlist"));
    assert_eq!(
        playable,
        [
            &key(&server_id, "film-1"),
            &key(&server_id, "episode-1"),
            &key(&server_id, "film-1")
        ]
    );

    let selected = app
        .play_server_playlist(playlist.clone(), false)
        .await
        .unwrap();

    assert_eq!(selected, listed[0]);
    assert_eq!(app.queued_items().unwrap(), listed[1..]);

    app.play_next(second).unwrap();

    let selected = app.play_server_playlist(playlist, true).await.unwrap();
    let mut shuffled = vec![selected];

    shuffled.extend(app.queued_items().unwrap());

    assert_eq!(sorted(shuffled), sorted(listed));

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn binge_prefetch_resolves_the_next_episode_and_auto_next_defaults_to_off() {
    let directory = tempfile::tempdir().unwrap();
    let episode = |number| {
        json!({
            "Id": format!("episode-{number}"), "Name": format!("Episode {number}"), "Type": "Episode",
            "SeriesId": "show", "ParentId": "season-1", "ParentIndexNumber": 1,
            "IndexNumber": number, "RunTimeTicks": 1_000_000_000
        })
    };
    let first = episode(1);
    let second = episode(2);

    let server = server(&[
        json!({"method":"GET","path":"/emby/Users/viewer/Items/episode-1","response":first}),
        json!({"method":"GET","path":"/emby/Users/viewer/Items/show","response":{"Id":"show","Name":"Northern Signal","Type":"Series"}}),
        json!({"method":"POST","path":"/emby/Items/episode-1/PlaybackInfo","response":{"MediaSources":[
            {"Id":"episode-1-copy","SupportsDirectPlay":true,"Chapters":[
                {"Name":"Intro","StartPositionTicks":100_000_000},
                {"Name":"Main","StartPositionTicks":200_000_000}
            ]}
        ]}}),
        json!({"method":"GET","path":"/emby/Shows/season-1/Seasons","response":{"TotalRecordCount":0,"Items":[]}}),
        json!({"method":"GET","path":"/emby/Items","query":{"ParentId":"season-1"},"response":{"TotalRecordCount":3,"Items":[episode(3),second,first]}}),
        json!({"method":"GET","path":"/emby/Users/viewer/Items/episode-2","response":second}),
        json!({"method":"POST","path":"/emby/Items/episode-2/PlaybackInfo","response":{"MediaSources":[
            {"Id":"episode-2-copy","SupportsDirectPlay":true}
        ]}}),
    ]);
    let app = start(directory.path()).await;

    let server_id = connect(&app, &server).await;
    let current = app
        .prepare_playback(key(&server_id, "episode-1"), PlayOptions::default())
        .await
        .unwrap();
    let preferences = app.playback_preferences().unwrap();
    let seconds = Duration::from_secs;
    let total = seconds(100);
    let now = Instant::now();
    let mut countdown = BingeCountdown::default();

    assert_eq!(
        current.source.cues,
        [PlaybackCue {
            kind: "intro".to_owned(),
            start: MediaDuration::from_millis(10_000),
            end: MediaDuration::from_millis(20_000),
        }]
    );
    assert!(!preferences.auto_play_next);
    assert!(!BingeCountdown::prefetch_at(
        Duration::from_millis(79_999),
        total
    ));
    assert!(BingeCountdown::prefetch_at(seconds(80), total));

    let next = app.resolve_up_next(&current).await.unwrap().unwrap();

    assert_eq!(next.item.key, key(&server_id, "episode-2"));
    assert_eq!(next.item.title, "Episode 2");
    assert_eq!(
        countdown.update(
            now,
            seconds(80),
            total,
            None,
            false,
            preferences.auto_play_next
        ),
        NextAction::Offer
    );
    assert_eq!(
        countdown.update(
            now + seconds(10),
            seconds(90),
            total,
            None,
            false,
            preferences.auto_play_next
        ),
        NextAction::Offer
    );
    assert!(app.claim_up_next(&next).unwrap());

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn keeps_later_server_seasons_when_the_show_has_an_anilist_match() {
    use crate::{
        AniListId, Card, EpisodeCard, ServerSeason, ServerTitleView, TitleKind, TitleView, View,
    };

    let directory = tempfile::tempdir().unwrap();
    let app = start(directory.path()).await;
    let scope = || app.view_scope(&app.scope.current_profile());
    let server = ServerId::new("plex-fixture");
    let title = TitleKey::AniList(AniListId::new(123));
    let show = key(&server, "show");

    let season = |number, id: &str| ServerSeason {
        key: key(&server, &format!("season-{number}")),
        number: Some(number),
        name: format!("Season {number}"),
        metadata: Default::default(),
        episodes: View::new(
            scope(),
            vec![EpisodeCard {
                title_key: show.clone(),
                reference: EpisodeRef::Main { number: 1 },
                season: None,
                title: format!("Episode in season {number}"),
                overview: String::new(),
                thumbnail: None,
                duration: None,
                availability: vec![Availability::ServerItem {
                    server: server.clone(),
                    item: ServerItemId::new(id),
                    version: None,
                }],
            }],
        ),
    };
    let root = |seasons| ServerTitleView {
        title: TitleView {
            card: Card {
                key: show.clone(),
                title: "Fixture".to_owned(),
                kind: TitleKind::Show,
                year: 0,
                score: None,
                artwork: Default::default(),
                genres: Vec::new(),
                episode_count: 0,
                watched: false,
                progress: None,
                playable_sources: Vec::new(),
                server_copy: None,
                episode: None,
            },
            overview: String::new(),
            episodes: View::new(scope(), Vec::new()),
        },
        seasons: View::new(scope(), seasons),
    };

    let single = root(vec![season(1, "s1e1")]);

    assert!(app.graph_seasons(&title, &[single]).is_empty());

    let root = root(vec![season(1, "s1e1"), season(2, "s2e1")]);
    let seasons = app.graph_seasons(&title, &[root]);

    assert_eq!(
        seasons.iter().map(|s| s.number).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );

    let second = seasons[1].episodes.snapshot();

    assert_eq!(second[0].title_key, title);
    assert!(
        matches!(&second[0].availability[..], [Availability::ServerItem { item, .. }] if item.as_str() == "s2e1")
    );
}

#[tokio::test]
async fn watch_order_keeps_provider_season_keys_and_places_specials_after_the_story() {
    let directory = tempfile::tempdir().unwrap();
    let mut steps = vec![
        json!({"method":"GET","path":"/emby/Users/viewer/Items/show","response":{"Id":"show","Type":"Series","Name":"Fixture"}}),
        json!({"method":"GET","path":"/emby/Shows/show/Seasons","response":{"TotalRecordCount":3,"Items":[
 {"Id":"s2","Type":"Season","Name":"Second","IndexNumber":2,"SeriesId":"show"},
 {"Id":"s0","Type":"Season","Name":"Special","IndexNumber":0,"SeriesId":"show"},
 {"Id":"s1","Type":"Season","Name":"First","IndexNumber":1,"SeriesId":"show"}]}}),
    ];

    for season in [2, 0, 1] {
        let parent = format!("s{season}");

        steps.push(json!({"method":"GET","path":format!("/emby/Shows/{parent}/Seasons"),"response":{"Items":[],"TotalRecordCount":0}}));
        steps.push(json!({"method":"GET","path":"/emby/Items","query":{"ParentId":parent},"response":{"TotalRecordCount":1,"Items":[{"Id":format!("e{season}"),"Name":"Episode","Type":"Episode","SeriesId":"show","ParentId":parent,"IndexNumber":1,"ParentIndexNumber":season,"UserData":{"Played":season==1}}]}}));
    }

    let replay = server(&steps);
    let app = start(directory.path()).await;

    let server = connect(&app, &replay).await;
    let root = key(&server, "show");

    app.catalog_title(root.clone()).await.unwrap();

    assert!(app.supports_watch_order(&root));

    let tree = app.watch_order(&root).await.unwrap();

    assert!(tree.library_only);
    assert_eq!(tree.title, "Fixture");
    assert_eq!(
        tree.entries
            .iter()
            .map(|n| n.key.clone())
            .collect::<Vec<_>>(),
        [key(&server, "s1"), key(&server, "s2"), key(&server, "s0")]
    );
    assert_eq!(
        tree.entries.iter().map(|n| n.step).collect::<Vec<_>>(),
        [Some(1), Some(2), None]
    );

    let first = tree.entries[0].library.as_ref().unwrap();

    assert_eq!((first.watched, first.total), (1, 1));
    assert_eq!(first.label, "Season 1 · Episode 1");
    assert_eq!(tree.entries[2].relation, "Specials");
    assert_eq!(tree.entries[2].after, Some(2));
    assert_eq!(tree.up_next(), Some(1));
    assert!(tree.entries.iter().all(|n| n.release.is_empty()));

    app.shutdown().await;
}
