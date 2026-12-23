mod plex_watch;

#[path = "../../../fixtures/servers/replay.rs"]
pub(super) mod replay;

use std::{path::Path, sync::Arc, time::Duration};

use akaru_ids::{CatalogId, Dataset, Entry};
use akaru_secrets::MemorySecretStore;
use akaru_servers::Endpoint;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::{
    App, CollectionStatus, ConnectionStatus, DomainEvent, HistoryProvider, ImageFit, ImageSize,
    LibraryId, MediaAction, MediaBrowserKind, MediaDuration, MediaError, PlayMethod, PlayOptions,
    PlaybackEvent, PlaybackProgress, RailKind, ServerError, ServerId, ServerLibraryQuery,
    SignInState, StartConfig, TitleKey, TitleKind, VectorDiff, ViewUpdate, media::MediaOptions,
    media_tests::replay::Replay,
};

const PLEX_SIGN_IN: &str = include_str!("../../../fixtures/servers/plex/sign-in.json");
const PLEX_BROWSE: &str = include_str!("../../../fixtures/servers/plex/browse-cache.json");
const PLEX_LOOKUP: &str = include_str!("../../../fixtures/servers/plex/lookup.json");
const PLEX_PLAYBACK: &str = include_str!("../../../fixtures/servers/plex/playback.json");
const PLEX_TIMELINE: &str = include_str!("../../../fixtures/servers/plex/timeline.json");
const JELLYFIN_SIGN_IN: &str = include_str!("../../../fixtures/servers/jellyfin/sign-in.json");
const JELLYFIN_WATCH: &str = include_str!("../../../fixtures/servers/jellyfin/browse-watch.json");
const EMBY_SIGN_IN: &str = include_str!("../../../fixtures/servers/emby/sign-in-events.json");
const EMBY_RESUME: &str = include_str!("../../../fixtures/servers/emby/resume.json");
const EMBY_PLAYBACK: &str = include_str!("../../../fixtures/servers/emby/playback-lookup.json");

fn recording(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap()
}

fn key(server: &ServerId, item: &str) -> TitleKey {
    TitleKey::Server {
        server: server.clone(),
        item: crate::ServerItemId::new(item),
    }
}

async fn start(path: &Path, secrets: Arc<MemorySecretStore>, options: MediaOptions) -> App {
    App::start_internal(
        StartConfig {
            database_path: path.join("akaru.redb"),
            synthetic_catalog: false,
        },
        secrets,
        options,
    )
    .await
    .unwrap()
}

fn png_pixel() -> Vec<u8> {
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

#[tokio::test]
async fn plex_sign_in_home_paging_playback_and_restore_replay() {
    let sign_in_dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());
    let browse = recording(PLEX_BROWSE);
    let lookup = recording(PLEX_LOOKUP);
    let playback = recording(PLEX_PLAYBACK);
    let timeline = recording(PLEX_TIMELINE);
    let mut hub = browse[8].clone();
    let mut section = browse[8].clone();
    let mut first = browse[3].clone();
    let mut second = browse[4].clone();
    let mut pause = timeline[1].clone();

    hub["path"] = json!("/hubs");
    hub["query"]["count"] = json!("24");
    hub["response"]["MediaContainer"]["Hub"].as_array_mut().unwrap().extend([
        json!({"hubIdentifier":"home.continueWatching","title":"Continue Watching","Metadata":[{"ratingKey":"42","title":"Fixture Movie","type":"movie","viewOffset":30000,"duration":60000}]}),
        json!({"hubIdentifier":"home.onDeck","title":"On Deck","Metadata":[{"ratingKey":"43","title":"Fixture Sequel","type":"movie"}]}),
    ]);

    let resume_episode = |id: &str, series: &str, number: u32| {
        json!({
            "ratingKey":id,"grandparentRatingKey":series,"grandparentTitle":series,"parentIndex":1,
            "index":number,"type":"episode","title":format!("Episode {number}"),
            "viewCount":1,"viewOffset":900000,"duration":1500000
        })
    };
    let mut stale = resume_episode("ep9", "show", 9);

    stale["lastViewedAt"] = json!(100);

    let mut completed = resume_episode("completed9", "other-show", 9);

    completed["lastViewedAt"] = json!(110);
    hub["response"]["MediaContainer"]["Hub"][1]["Metadata"]
        .as_array_mut()
        .unwrap()
        .extend([
            resume_episode("ep24", "show", 24),
            stale,
            completed,
            resume_episode("other24", "other-show", 24),
        ]);
    section["query"]["count"] = json!("24");

    let mut global = hub.clone();

    global["response"]["MediaContainer"]["Hub"][1]["Metadata"] = json!([
        {"ratingKey":"44","title":"Other Library","type":"movie","librarySectionID":2,"viewOffset":30000,"duration":60000,"lastViewedAt":200,"Guid":[{"id":"imdb://tt12345"}]},
        {"ratingKey":"42","title":"Fixture Movie","type":"movie","librarySectionID":1,"viewOffset":30000,"duration":60000,"lastViewedAt":100,"Guid":[{"id":"imdb://tt12345"}]},
        {"ratingKey":"45","title":"Unknown Library","type":"movie","viewOffset":30000,"duration":60000},
        {"ratingKey":"46","title":"Unstarted Movie","type":"movie","librarySectionID":1,"duration":60000}
    ]);
    first["query"]["X-Plex-Container-Size"] = json!("1");
    first["response"]["MediaContainer"]["totalSize"] = json!(2);
    second["query"]["X-Plex-Container-Start"] = json!("1");
    second["query"]["X-Plex-Container-Size"] = json!("1");
    second["response"]["MediaContainer"]["totalSize"] = json!(2);
    pause["headers"]["x-plex-token"] = json!("test-server-token");
    pause["query"]["duration"] = json!("60000");
    pause["query"]["time"] = json!("40000");

    let mut denied = second.clone();

    denied["status"] = json!(403);
    denied.as_object_mut().unwrap().remove("response");

    let root = json!({"method":"GET","path":"/","headers":{"x-plex-token":"test-server-token"},"response":{"MediaContainer":{"machineIdentifier":"plex-server"}}});
    let artwork = json!({
        "method":"GET", "path":"/photo/:/transcode", "bytes":png_pixel(),
        "headers":{"x-plex-token":"test-server-token"},
        "query":{"width":"16","height":"16","upscale":"0","minSize":"1"},
        "query_contains":{"url":["X-Plex-Token=test-server-token"]},
    });
    let started = json!({"method":"POST","path":"/:/timeline","query":{"state":"playing","time":"30000","duration":"60000"},"status":200});

    let replay_seek = json!({"method":"POST","path":"/:/timeline","query":{"state":"playing","time":"40000","duration":"60000"},"status":200});
    let replay_hub = json!({"method":"GET","path":"/hubs","response":{"MediaContainer":{"Hub":[{
        "hubIdentifier":"home.continueWatching","Metadata":[{"ratingKey":"42","title":"Fixture Movie","type":"movie","viewOffset":40000,"duration":60000}]
    }]}}});

    let show_history = json!({"method":"GET","path":"/library/metadata/show/children","response":{"MediaContainer":{
        "totalSize":2,
        "Metadata":[
            {"ratingKey":"ep9","grandparentRatingKey":"show","parentIndex":1,"index":9,"type":"episode","title":"Episode 9","viewCount":1,"lastViewedAt":100},
            {"ratingKey":"ep24","grandparentRatingKey":"show","parentIndex":1,"index":24,"type":"episode","title":"Episode 24","viewCount":1}
        ]
    }}});

    let steps = [
        playback[0].clone(),
        root.clone(),
        hub,
        show_history,
        section,
        global,
        browse[1].clone(),
        first,
        denied,
        second,
        lookup[1].clone(),
        artwork,
        playback[1].clone(),
        playback[2].clone(),
        playback[3].clone(),
        json!({"method":"GET","path":"/:/prefs","status":403}),
        started,
        pause,
        replay_seek,
        replay_hub,
        timeline[2].clone(),
        playback[0].clone(),
        root,
    ];
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let mut account_steps = recording(PLEX_SIGN_IN);

    account_steps[3]["response"][1]["connections"] = json!([
        {"uri":server.base.as_str(),"address":"127.0.0.1","local":true,"relay":false}
    ]);

    let account = Replay::start(&serde_json::to_string(&account_steps).unwrap());
    let endpoint = Endpoint::lan_http(account.base.join("/api/v2").unwrap());

    let options = MediaOptions {
        plex: Some((
            endpoint.clone(),
            endpoint,
            account.base.join("/auth").unwrap(),
        )),
        ..Default::default()
    };
    let app = start(sign_in_dir.path(), secrets.clone(), options).await;
    let SignInState::PlexPin { id, code, url } = app.start_plex_sign_in().await.unwrap() else {
        panic!("Plex PIN challenge expected");
    };

    assert_eq!(code, "ABCD");
    assert!(url.contains("code=ABCD"));
    assert!(matches!(
        app.poll_sign_in(id.clone()).await.unwrap(),
        SignInState::Pending { .. }
    ));

    let SignInState::ChoosePlexServer { resources, .. } =
        app.poll_sign_in(id.clone()).await.unwrap()
    else {
        panic!("server selection expected");
    };
    let selected = app
        .select_plex_server(id, resources[0].id.clone(), true)
        .await
        .unwrap();
    let server_id = selected.id.clone();

    assert_eq!(selected.status, ConnectionStatus::Online);
    assert_eq!(selected.version.as_deref(), Some("1.43.0"));

    app.media_profile()
        .unwrap()
        .1
        .record_watch(key(&server_id, "completed9"), true);

    let home = app.server_home(Some(server_id.clone())).await.unwrap();

    let resume = home.continue_watching.view().snapshot();

    assert_eq!(
        resume
            .iter()
            .map(|card| card.key.clone())
            .collect::<Vec<_>>(),
        ["42", "ep24", "other24"].map(|id| key(&server_id, id))
    );
    assert!(resume[1].watched && resume[1].progress.is_some());
    assert_eq!(home.rails[1].kind, RailKind::OnDeck);
    assert_eq!(
        home.rails[1].cards.view().snapshot()[0].title,
        "Fixture Sequel"
    );
    assert_eq!(
        home.rails[2].cards.view().snapshot()[0].title,
        "Fixture Movie"
    );

    let continuing = app
        .server_library_continue(server_id.clone(), LibraryId::new("1"))
        .await
        .unwrap();
    let cards = continuing.view().snapshot();

    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].key, key(&server_id, "42"));

    let libraries = app.server_libraries(server_id.clone()).await.unwrap();
    let collection = app
        .server_library(
            server_id.clone(),
            libraries[0].id.clone(),
            ServerLibraryQuery {
                genre: Some("123".into()),
                page_size: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut updates = collection.subscribe().unwrap();

    assert!(matches!(updates.recv().await, Some(ViewUpdate::Snapshot(cards)) if cards.len() == 1));

    let status = collection.paging_status().unwrap();
    let mut paging_updates = status.subscribe().unwrap();

    collection.set_viewport(0, 0);

    timeout(Duration::from_secs(2), async {
        while !matches!(status.snapshot().front(), Some(CollectionStatus::Failed(reason))
            if matches!(reason.as_ref(), MediaError::Server(ServerError::Status { code: 403 })))
        {
            paging_updates.recv().await.unwrap();
        }
    })
    .await
    .unwrap();

    assert_eq!(collection.view().snapshot().len(), 1);
    assert!(collection.load_more());

    let batch = timeout(Duration::from_secs(2), updates.recv())
        .await
        .unwrap();

    assert!(matches!(batch, Some(ViewUpdate::Diffs(diffs))
        if diffs.iter().any(|diff| matches!(diff, VectorDiff::Append { values } if values[0].title == "Fixture Sequel"))));
    assert!(!collection.load_more());

    let movie = key(&server_id, "42");
    let media_profile = app.media_profile().unwrap().1;

    media_profile.record_watch(movie.clone(), true);

    let mut events = app.subscribe_events();
    let title = app.server_title(movie.clone()).await.unwrap();

    assert_eq!(title.title.card.title, "Fixture Movie");
    assert!(title.seasons.snapshot().is_empty());

    let size = ImageSize {
        width: 16,
        height: 16,
        fit: ImageFit::Cover,
        blurred: true,
    };
    let request = "/library/metadata/42/thumb".to_owned();

    let artwork = app
        .artwork(server_id.clone(), request.clone(), size)
        .await
        .unwrap();

    assert_eq!((artwork.width(), artwork.height()), (16, 16));
    assert!(artwork.file.as_ref().unwrap().is_file());
    assert_eq!(
        app.artwork(server_id.clone(), request, size)
            .await
            .unwrap()
            .rgba(),
        artwork.rgba()
    );

    let playback = app
        .prepare_playback(
            movie.clone(),
            PlayOptions {
                max_bitrate: Some(2_000_000),
                start: Some(MediaDuration::from_millis(30_000)),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(playback.source.method, PlayMethod::Transcode);
    assert_eq!(playback.source.initial_part, 1);
    assert_eq!(playback.source.start_in_part.as_millis(), 5_000);
    assert_eq!(playback.source.parts[1].timeline_offset.as_millis(), 25_000);
    assert!(!playback.source.parts[1].url.contains("test-server-token"));
    assert!(
        playback.source.parts[1]
            .headers
            .iter()
            .any(|header| header.name == "X-Plex-Token" && header.value == "test-server-token")
    );
    assert_eq!(playback.source.cues[0].start.as_millis(), 2_000);

    let progress = |position| PlaybackProgress {
        position: MediaDuration::from_millis(position),
        duration: Some(MediaDuration::from_millis(60_000)),
        ..Default::default()
    };

    playback
        .report(PlaybackEvent::Started, progress(30_000))
        .await
        .unwrap();

    assert!(matches!(
        playback
            .report(PlaybackEvent::Paused, progress(40_000))
            .await,
        Err(MediaError::Server(ServerError::PlaybackTerminated {
            code: 2006
        }))
    ));

    assert!(media_profile.profile.server_resume_cleared(&movie));

    playback
        .report(PlaybackEvent::Seeked, progress(40_000))
        .await
        .unwrap();

    let replay_home = app.server_home(Some(server_id.clone())).await.unwrap();
    let replay_cards = replay_home.continue_watching.view().snapshot();

    assert_eq!(replay_cards.len(), 1);
    assert_eq!(replay_cards[0].key, movie);
    assert!(replay_cards[0].watched);
    assert_eq!(
        replay_cards[0]
            .progress
            .as_ref()
            .unwrap()
            .position
            .as_millis(),
        40_000
    );

    playback
        .report(PlaybackEvent::Completed, progress(60_000))
        .await
        .unwrap();
    playback
        .report(PlaybackEvent::Completed, progress(60_000))
        .await
        .unwrap();

    assert!(media_profile.profile.server_resume_cleared(&movie));
    assert!(
        app.actions(&movie)
            .unwrap()
            .iter()
            .any(|action| matches!(action.action, MediaAction::MarkUnwatched { .. }))
    );

    assert!(
        matches!(events.try_recv(), Ok(DomainEvent::WatchStateChanged { title, watched: true, .. }) if title == movie)
    );

    let first_profile = app.active_profile().unwrap();
    let secondary = app.create_profile("Secondary".into(), None).await.unwrap();

    app.switch_profile(secondary.id.clone(), None)
        .await
        .unwrap();

    assert!(app.restore_servers().await.unwrap().is_empty());
    assert!(matches!(
        playback
            .report(PlaybackEvent::Playing, progress(60_000))
            .await,
        Err(MediaError::Closed(_))
    ));

    app.shutdown().await;
    drop(app);
    account.finish();

    let database = std::fs::read(sign_in_dir.path().join("akaru.redb")).unwrap();
    let placeholder = b"test-server-token";

    assert!(
        !database
            .windows(placeholder.len())
            .any(|bytes| bytes == placeholder)
    );

    let reopened = start(sign_in_dir.path(), secrets, MediaOptions::default()).await;

    assert_eq!(reopened.active_profile().unwrap().id, secondary.id);

    reopened
        .switch_profile(first_profile.id, None)
        .await
        .unwrap();

    assert_eq!(reopened.restore_servers().await.unwrap(), [selected]);

    reopened.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn jellyfin_quick_connect_seasons_and_watch_actions_replay() {
    let directory = tempfile::tempdir().unwrap();
    let auth = recording(JELLYFIN_SIGN_IN);
    let watch = recording(JELLYFIN_WATCH);
    let mut fallback = watch[2].clone();

    fallback["query"]["ParentId"] = json!("season-1");
    fallback["query"]["Limit"] = json!("100");

    let steps: Vec<_> = [
        auth[0].clone(), auth[1].clone(), auth[0].clone(),
        auth[3].clone(), auth[4].clone(), auth[5].clone(), auth[6].clone(), auth[7].clone(),
        json!({"method":"GET","path":"/Users/viewer/Items/42","response":{"Id":"42","Name":"Fixture Series","Type":"Series","Overview":"Series overview"}}),
        json!({"method":"GET","path":"/Shows/42/Seasons","response":{"TotalRecordCount":1,"Items":[{"Id":"season-1","Name":"Season 1","Type":"Season","IndexNumber":1}]}}),
        json!({"method":"GET","path":"/Shows/season-1/Seasons","status":404}),
        fallback, watch[5].clone(), watch[6].clone(), watch[7].clone(),
    ].into();
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let addresses = vec![server.base.to_string()];
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;

    let password = app
        .sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            addresses.clone(),
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();
    let SignInState::QuickConnectCode { id, code } =
        app.start_quick_connect(addresses, true).await.unwrap()
    else {
        panic!("Quick Connect challenge expected");
    };

    assert_eq!(code, "123456");
    assert!(matches!(
        app.poll_sign_in(id.clone()).await.unwrap(),
        SignInState::Pending { .. }
    ));
    assert!(
        matches!(app.poll_sign_in(id.clone()).await.unwrap(), SignInState::Connected { server } if server == password)
    );
    assert!(matches!(
        app.poll_sign_in(id).await.unwrap(),
        SignInState::Expired { .. }
    ));

    let title = app.server_title(key(&password.id, "42")).await.unwrap();
    let seasons = title.seasons.snapshot();
    let episodes = seasons[0].episodes.snapshot();
    let episode = key(&password.id, "43");

    assert_eq!(title.title.overview, "Series overview");
    assert_eq!(seasons[0].number, Some(1));
    assert_eq!(episodes[0].title, "Episode");

    app.perform(MediaAction::MarkWatched {
        key: episode.clone(),
    })
    .await
    .unwrap();

    assert!(
        app.actions(&episode)
            .unwrap()
            .iter()
            .any(|action| matches!(action.action, MediaAction::MarkUnwatched { .. }))
    );

    app.perform(MediaAction::MarkUnwatched { key: episode })
        .await
        .unwrap();

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn jellyfin_continue_watching_filters_libraries_and_resolves_shelf_titles() {
    let directory = tempfile::tempdir().unwrap();
    let auth = recording(JELLYFIN_SIGN_IN);
    let anime_episode = json!({
        "Id":"anime-episode","Name":"Anime Episode","Type":"Episode","SeriesId":"anime-series",
        "CollectionFolderId":"anime","RunTimeTicks":1000000000,
        "UserData":{"PlaybackPositionTicks":200000000}
    });
    let show_episode = json!({
        "Id":"show-episode","Name":"Live Action Episode","Type":"Episode","SeriesId":"show-series",
        "CollectionFolderId":"shows","RunTimeTicks":1000000000,
        "UserData":{"PlaybackPositionTicks":200000000}
    });
    let movie = json!({
        "Id":"movie","Name":"Movie","Type":"Movie","CollectionFolderId":"movies",
        "RunTimeTicks":1000000000,"UserData":{"PlaybackPositionTicks":400000000}
    });
    let resume = |library: Option<&str>, items: &[Value]| {
        let mut step = json!({
            "method":"GET","path":"/UserItems/Resume","query":{"Recursive":"true","MediaTypes":"Video"},
            "response":{"Items":items}
        });

        if let Some(library) = library {
            step["query"]["ParentId"] = json!(library);
        } else {
            step["query_absent"] = json!(["ParentId"]);
        }

        step
    };
    let next = |library: Option<&str>| {
        let mut step = json!({"method":"GET","path":"/Shows/NextUp","response":{"Items":[]}});

        if let Some(library) = library {
            step["query"] = json!({"ParentId":library});
        }

        step
    };
    let latest = |library: Option<&str>| {
        let mut step = json!({"method":"GET","path":"/Users/viewer/Items/Latest","response":[]});

        if let Some(library) = library {
            step["query"] = json!({"ParentId":library});
        }

        step
    };

    let all = [anime_episode.clone(), show_episode.clone(), movie.clone()];
    let steps = [
        auth[0].clone(),
        auth[1].clone(),
        resume(Some("movies"), &[movie, show_episode]),
        next(Some("movies")),
        latest(Some("movies")),
        resume(Some("empty"), &[]),
        next(Some("empty")),
        latest(Some("empty")),
        json!({"method":"GET","path":"/Items","query":{"ParentId":"series","ExcludeItemTypes":"Season,Episode"},"response":{"Items":[
            {"Id":"anime-series","Name":"Anime","Type":"Series"},
            {"Id":"show-series","Name":"Live Action","Type":"Series","ProviderIds":{"Tvdb":"654322"}}
        ]}}),
        resume(None, &all),
        next(None),
        latest(None),
        json!({"method":"GET","path":"/Users/viewer/Items/anime-series","response":{
            "Id":"anime-series","Name":"Anime","Type":"Series","ProviderIds":{"Tvdb":"654321"}
        }}),
        resume(None, &all),
        next(None),
        latest(None),
        resume(None, &all),
        next(None),
        latest(None),
    ];
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let mut app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;
    let mappings = Dataset::new(
        vec![Entry {
            ids: vec![CatalogId::TvdbSeries(654321), CatalogId::AniList(789)],
            ..Default::default()
        }],
        Vec::new(),
    );

    app.local.mappings = Some(Arc::new(mappings.index()));

    let connected = app
        .sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            vec![server.base.to_string()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();
    let movies = app
        .server_library_continue(connected.id.clone(), LibraryId::new("movies"))
        .await
        .unwrap();
    let empty = app
        .server_library_continue(connected.id.clone(), LibraryId::new("empty"))
        .await
        .unwrap();

    assert_eq!(movies.view().snapshot().len(), 1);
    assert_eq!(movies.view().snapshot()[0].key, key(&connected.id, "movie"));
    assert!(empty.view().snapshot().is_empty());

    app.server_library(
        connected.id.clone(),
        LibraryId::new("series"),
        ServerLibraryQuery::default(),
    )
    .await
    .unwrap();

    for (kind, expected) in [
        (TitleKind::Anime, "anime-episode"),
        (TitleKind::Show, "show-episode"),
        (TitleKind::Movie, "movie"),
    ] {
        let shelf = app.continue_watching(Some(kind));
        let mut updates = shelf.subscribe().unwrap();

        let cards = timeout(Duration::from_secs(2), async {
            loop {
                let cards = shelf.view().snapshot();

                if !cards.is_empty() {
                    break cards;
                }

                updates.recv().await.unwrap();
            }
        })
        .await
        .unwrap();

        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].key, key(&connected.id, expected));
        assert_eq!(cards[0].kind, kind);
    }

    app.shutdown().await;
    server.finish();
}

#[tokio::test]
async fn emby_password_home_transcode_and_progress_replay() {
    let directory = tempfile::tempdir().unwrap();
    let auth = recording(EMBY_SIGN_IN);
    let resume = recording(EMBY_RESUME);
    let playback = recording(EMBY_PLAYBACK);
    let mut opening = playback[4].clone();
    let mut scoped_resume = with_prefix(resume[1].clone());
    let mut scoped_history = with_prefix(resume[2].clone());
    let mut scoped_latest = with_prefix(resume[3].clone());

    scoped_resume["query"] = json!({"ParentId":"library","Recursive":"true"});
    scoped_history["query"]["ParentId"] = json!("library");
    scoped_latest["query"] = json!({"ParentId":"library"});
    scoped_resume["response"]["Items"].as_array_mut().unwrap().push(
        json!({"Id":"elsewhere","Name":"Different Library","Type":"Movie","CollectionFolderId":"other","UserData":{"PlaybackPositionTicks":200000000}}),
    );

    opening["body"]["StartTimeTicks"] = json!(0);
    opening["response"]["MediaSources"][0]["LiveStreamId"] = Value::Null;

    let steps = [
        auth[0].clone(),
        auth[1].clone(),
        auth[2].clone(),
        with_prefix(resume[1].clone()),
        with_prefix(resume[2].clone()),
        with_prefix(resume[3].clone()),
        json!({"method":"GET","path":"/emby/Users/viewer/Items/series","response":{"Id":"series","Name":"The Actual Show","Type":"Series","Overview":"The series synopsis.","ImageTags":{"Primary":"series-poster"}}}),
        scoped_resume,
        scoped_history,
        scoped_latest,
        json!({"method":"GET","path":"/emby/Items","query":{"ParentId":"library","Limit":"48","StartIndex":"0"},"response":{"TotalRecordCount":1,"Items":[{"Id":"movie","Name":"Sample Movie","Type":"Movie"}]}}),
        json!({"method":"GET","path":"/emby/Users/viewer/Items/movie","response":{"Id":"movie","Name":"Sample Movie","Type":"Movie","ImageTags":{"Primary":"revision-1"}}}),
        json!({"method":"GET","path":"/emby/Items/movie/Images/Primary","query":{"tag":"revision-1","maxWidth":"16","maxHeight":"16"},
            "headers":{"x-emby-token":"test-token"},"bytes":png_pixel()}),
        json!({"method":"GET","path":"/emby/Users/viewer/Items/movie","response":{"Id":"movie","Name":"Sample Movie","Type":"Movie"}}),
        with_prefix(opening),
        json!({"method":"POST","path":"/emby/Sessions/Playing","body":{"ItemId":"movie","PlaySessionId":"playback-session","PlayMethod":"Transcode","PositionTicks":0},"status":204}),
        json!({"method":"POST","path":"/emby/Sessions/Playing/Progress","body":{"ItemId":"movie","PlaySessionId":"playback-session","PositionTicks":70000000,"IsPaused":true},"status":204}),
        json!({"method":"POST","path":"/emby/Sessions/Playing/Stopped","body":{"ItemId":"movie","PositionTicks":100000000},"status":204}),
    ];
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;

    let connected = app
        .sign_in_with_password(
            MediaBrowserKind::Emby,
            vec![server.base.join("/emby").unwrap().into()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();

    assert_eq!(
        app.server_libraries(connected.id.clone()).await.unwrap()[0].name,
        "Before scan"
    );

    let home = app.home();

    for rail in [&home.continue_watching, &home.rails[1].cards] {
        let mut updates = rail.subscribe().unwrap();

        let first = timeout(Duration::from_secs(2), updates.recv())
            .await
            .unwrap()
            .unwrap();

        if matches!(first, ViewUpdate::Snapshot(cards) if cards.is_empty()) {
            timeout(Duration::from_secs(2), updates.recv())
                .await
                .unwrap()
                .unwrap();
        }
    }

    assert_eq!(
        home.continue_watching.view().snapshot()[0].title,
        "In progress"
    );
    assert_eq!(
        home.rails[1].cards.view().snapshot()[0].title,
        "Next episode"
    );

    let episode = home.rails[1].cards.view().snapshot()[0].key.clone();

    assert!(app.cached_spotlight_title(&episode).is_none());

    let (show, synopsis) = app.load_spotlight_title(episode.clone()).await.unwrap();

    assert_eq!(show.title, "The Actual Show");
    assert_eq!(show.key, key(&connected.id, "series"));
    assert_eq!(synopsis, "The series synopsis.");
    assert!(show.artwork.poster.unwrap().contains("series"));
    assert_eq!(
        app.cached_spotlight_title(&episode).unwrap().0.title,
        "The Actual Show"
    );
    assert_eq!(
        home.continue_watching.view().snapshot()[0].title,
        "In progress"
    );

    let scoped = app
        .server_library_continue(connected.id.clone(), LibraryId::new("library"))
        .await
        .unwrap();
    let cards = scoped.view().snapshot();

    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].key, key(&connected.id, "resume"));

    let library = app
        .server_library(
            connected.id.clone(),
            LibraryId::new("library"),
            ServerLibraryQuery::default(),
        )
        .await
        .unwrap();
    let movie = library.view().snapshot()[0].key.clone();
    let title = app.server_title(movie.clone()).await.unwrap();
    let poster = title.title.card.artwork.poster.clone().unwrap();
    let artwork = app
        .artwork(
            connected.id.clone(),
            poster,
            ImageSize {
                width: 16,
                height: 16,
                fit: ImageFit::Contain,
                blurred: false,
            },
        )
        .await
        .unwrap();

    assert_eq!(artwork.width(), 16);

    let playback = app
        .prepare_playback(
            movie,
            PlayOptions {
                version: Some(crate::VersionId::new("version-hd")),
                burn_subtitles: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(title.title.card.title, "Sample Movie");
    assert_eq!(playback.source.method, PlayMethod::Transcode);
    assert!(!playback.source.parts[0].url.contains("api_key"));

    let progress = |position| PlaybackProgress {
        position: MediaDuration::from_millis(position),
        ..Default::default()
    };

    playback
        .report(PlaybackEvent::Started, progress(0))
        .await
        .unwrap();
    playback
        .report(PlaybackEvent::Paused, progress(7_000))
        .await
        .unwrap();
    playback
        .report(PlaybackEvent::Completed, progress(10_000))
        .await
        .unwrap();

    app.shutdown().await;
    server.finish();
}

fn with_prefix(mut step: Value) -> Value {
    step["path"] = json!(format!("/emby{}", step["path"].as_str().unwrap()));

    step
}

#[tokio::test]
async fn today_merges_plex_and_emby_by_last_watched_and_plays_server_playlists() {
    let directory = tempfile::tempdir().unwrap();
    let playback = recording(PLEX_PLAYBACK);
    let auth = recording(EMBY_SIGN_IN);
    let mut resume = recording(EMBY_RESUME);
    let mut accounts = recording(PLEX_SIGN_IN);

    resume[1]["response"]["Items"][1]["UserData"]["LastPlayedDate"] =
        json!("2026-03-08T15:00:01.980+02:00");
    resume[1]["response"]["Items"][2]["UserData"]["LastPlayedDate"] = json!("2026-03-08T12:00:00Z");

    let plex_steps = [
        playback[0].clone(),
        json!({"method":"GET","path":"/","headers":{"x-plex-token":"test-server-token"},"response":{"MediaContainer":{"machineIdentifier":"plex-server"}}}),
        json!({"method":"GET","path":"/hubs","response":{"MediaContainer":{"Hub":[{"hubIdentifier":"home.continueWatching","Metadata":[
            {"ratingKey":"plex-old","type":"movie","title":"Plex older","lastViewedAt":1772974800_u64,"duration":60000,"viewOffset":20000},
            {"ratingKey":"plex-new","type":"movie","title":"Plex newer","lastViewedAt":1772974803_u64,"duration":60000,"viewOffset":20000}
        ]}]}}}),
        json!({"method":"GET","path":"/playlists","query":{"playlistType":"video"},"response":{"MediaContainer":{"totalSize":1,"Metadata":[{"ratingKey":"list","type":"playlist","title":"Evening queue"}]}}}),
        json!({"method":"GET","path":"/playlists/list/items","response":{"MediaContainer":{"totalSize":3,"Metadata":[{"ratingKey":"42","type":"movie","title":"First film"},{"ratingKey":"43","type":"movie","title":"Second film"},{"ratingKey":"42","type":"movie","title":"First film"}]}}}),
    ];
    let plex = Replay::start(&serde_json::to_string(&plex_steps).unwrap());
    let emby = Replay::start(&serde_json::to_string(&[
        auth[0].clone(),
        auth[1].clone(),
        with_prefix(resume[1].clone()),
        with_prefix(resume[3].clone()),
        json!({"method":"GET","path":"/emby/Items","query":{"IncludeItemTypes":"Playlist"},"response":{"TotalRecordCount":1,"Items":[{"Id":"emby-list","Type":"Playlist","Name":"Emby picks"}]}}),
        json!({"method":"GET","path":"/emby/Playlists/emby-list/Items","query":{"userId":"viewer"},"response":{"TotalRecordCount":1,"Items":[{"Id":"emby-item","Type":"Episode","Name":"Emby episode"}]}}),
    ]).unwrap());

    accounts[3]["response"][1]["connections"] = json!([
        {"uri":plex.base.as_str(),"address":"127.0.0.1","local":true,"relay":false}
    ]);

    let account = Replay::start(&serde_json::to_string(&accounts).unwrap());
    let endpoint = Endpoint::lan_http(account.base.join("/api/v2").unwrap());

    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions {
            plex: Some((
                endpoint.clone(),
                endpoint,
                account.base.join("/auth").unwrap(),
            )),
            ..Default::default()
        },
    )
    .await;
    let SignInState::PlexPin { id, .. } = app.start_plex_sign_in().await.unwrap() else {
        panic!("Plex PIN challenge expected");
    };

    app.poll_sign_in(id.clone()).await.unwrap();

    let SignInState::ChoosePlexServer { resources, .. } =
        app.poll_sign_in(id.clone()).await.unwrap()
    else {
        panic!("Plex server selection expected");
    };
    let plex_id = app
        .select_plex_server(id, resources[0].id.clone(), true)
        .await
        .unwrap()
        .id;
    let emby_id = app
        .sign_in_with_password(
            MediaBrowserKind::Emby,
            vec![emby.base.join("/emby").unwrap().into()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap()
        .id;
    let home = app.server_home(None).await.unwrap();
    let snapshots = home.continue_watching.view().snapshot();
    let titles = snapshots
        .iter()
        .map(|card| card.title.as_str())
        .collect::<Vec<_>>();

    assert_eq!(titles, ["Plex newer", "In progress", "Plex older"]);

    let lists = app.server_playlists(None).await.unwrap();
    let plex_list = lists
        .iter()
        .find(|list| list.key == key(&plex_id, "list"))
        .unwrap();
    let emby_list = lists
        .iter()
        .find(|list| list.key == key(&emby_id, "emby-list"))
        .unwrap();
    let emby_items = app
        .server_playlist_items(emby_list.key.clone())
        .await
        .unwrap();
    let entries = app
        .server_playlist_items(plex_list.key.clone())
        .await
        .unwrap();
    let first = app
        .play_server_playlist(plex_list.key.clone(), false)
        .await
        .unwrap();

    assert_eq!(emby_items[0].title, "Emby episode");
    assert_eq!(entries[0], entries[2]);
    assert_eq!(first, entries[0]);
    assert_eq!(app.queued_items().unwrap(), entries[1..]);

    app.play_next(emby_items[0].clone()).unwrap();
    app.add_to_queue(first).unwrap();

    assert_eq!(app.queued_items().unwrap()[0], emby_items[0]);

    app.shuffle_queue().unwrap();

    assert_eq!(app.queued_items().unwrap().len(), 4);

    app.shutdown().await;
    account.finish();
    plex.finish();
    emby.finish();
}

#[tokio::test]
async fn connected_jellyfin_stats_keep_server_plays_and_measured_client_time_separate() {
    let directory = tempfile::tempdir().unwrap();
    let mut fixtures = recording(JELLYFIN_SIGN_IN);

    fixtures.truncate(2);
    fixtures.push(json!({
        "method": "GET", "path": "/Items",
        "query": {"userId":"viewer", "Filters":"IsPlayed", "StartIndex":"0"},
        "response": {"TotalRecordCount":3, "Items":[
            {"Id":"film", "Type":"Movie", "RunTimeTicks":600000000, "UserData":{"Played":true,"PlayCount":2}},
            {"Id":"episode", "Type":"Episode", "UserData":{"Played":true}},
            {"Id":"not-watched", "Type":"Movie", "UserData":{"Played":false,"PlayCount":0}}
        ]}
    }));
    fixtures.push(json!({
        "method":"GET", "path":"/Items", "query":{"userId":"viewer","ParentId":"films","Fields":"MediaSources"},
        "response":{"TotalRecordCount":3,"Items":[
            {"Id":"film","Type":"Movie","MediaSources":[{"Id":"physical","Size":1024},{"Id":"second","Size":2048}]},
            {"Id":"another","Type":"Movie","MediaSources":[{"Id":"physical","Size":1024},{"Id":"remote","Size":5000,"IsRemote":true}]},
            {"Id":"episode","Type":"Episode"}
        ]}
    }));

    let replay = Replay::start(&serde_json::to_string(&fixtures).unwrap());
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;

    let summary = app
        .sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            vec![replay.base.to_string()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();
    let profile = app.tracking().unwrap();

    profile
        .record_playback_time(Some(&summary.id), false, true, 80_000)
        .unwrap();
    profile
        .record_playback_time(Some(&summary.id), true, false, 40_000)
        .unwrap();
    profile
        .record_playback_time(None, false, false, 20_000)
        .unwrap();

    let usage = profile.activity_stats().unwrap().usage;

    assert_eq!(usage.watched_ms, 100_000);
    assert_eq!(usage.listened_ms, 40_000);
    assert_eq!(usage.anilist_linked_ms, 80_000);
    assert_eq!(usage.server_watched_ms[&summary.id], 80_000);

    let stats = app.connected_history().await.unwrap();
    let server = stats
        .iter()
        .find(|row| row.name.contains("Jellyfin"))
        .unwrap();

    assert!(
        server
            .values
            .iter()
            .any(|metric| metric.label == "Movie plays" && metric.value == "2")
    );
    assert!(
        server
            .values
            .iter()
            .any(|metric| metric.label == "Episode plays" && metric.value == "1")
    );
    assert!(server.contribution.contains("1m"));
    assert!(server.contribution.contains("40s"));

    let inventory = app
        .server_library_inventory(
            summary.id,
            LibraryId::new("films"),
            crate::ServerLibraryKind::Movies,
        )
        .await
        .unwrap();

    assert_eq!(inventory.items(), 3);
    assert_eq!(inventory.sized_items, 2);
    assert_eq!(inventory.known_bytes, 3072);

    replay.finish();
}

#[tokio::test]
async fn episode_detail_opens_verified_series_but_direct_item_remains_the_episode() {
    let directory = tempfile::tempdir().unwrap();
    let auth = recording(JELLYFIN_SIGN_IN);
    let response = |id: &str, body| json!({"method":"GET", "path":format!("/Users/viewer/Items/{id}"), "response":body});
    let episode = json!({
        "Id":"episode-1", "Name":"Loud Night", "Type":"Episode", "IndexNumber":2,
        "SeriesId":"series-a", "SeriesName":"The Parent Show"
    });
    let second = json!({
        "Id":"episode-2", "Name":"Quiet Morning", "Type":"Episode", "IndexNumber":3,
        "SeasonId":"season-a"
    });
    let orphan =
        json!({"Id":"orphan", "Name":"Lone Episode", "Type":"Episode", "SeriesId":"orphan"});
    let series = json!({"Id":"series-a", "Name":"The Parent Show", "Type":"Series","Overview":"Series summary"});
    let season_lookup =
        json!({"Id":"season-a", "Name":"Season 1", "Type":"Season","SeriesId":"series-a"});
    let series_children = json!({
        "method":"GET", "path":"/Shows/series-a/Seasons",
        "response":{"TotalRecordCount":1, "Items":[{"Id":"season-a", "Name":"Season 1", "Type":"Season","IndexNumber":1}]}
    });
    let season_probe = json!({"method":"GET","path":"/Shows/season-a/Seasons","status":404});
    let season_children = json!({
        "method":"GET", "path":"/Items", "query":{"ParentId":"season-a"},
        "response":{"TotalRecordCount":1, "Items":[episode.clone()]}
    });

    let steps = [
        auth[0].clone(),
        auth[1].clone(),
        response("episode-1", episode.clone()),
        response("series-a", series.clone()),
        series_children,
        season_probe.clone(),
        season_children,
        response("episode-2", second),
        response("season-a", season_lookup),
        response("series-a", series),
        season_probe,
        response("episode-1", episode),
        response("orphan", orphan),
    ];
    let server = Replay::start(&serde_json::to_string(&steps).unwrap());
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;

    let connected = app
        .sign_in_with_password(
            MediaBrowserKind::Jellyfin,
            vec![server.base.to_string()],
            "test-user".into(),
            "test-password".into(),
            true,
        )
        .await
        .unwrap();
    let episode = key(&connected.id, "episode-1");
    let parent = key(&connected.id, "series-a");

    for input in [episode.clone(), key(&connected.id, "episode-2")] {
        let detail = app.catalog_title(input.clone()).await.unwrap();

        assert_eq!(detail.title.card.key, parent);
        assert!(detail.title.card.episode.is_none());
        assert_eq!(detail.title.card.title, "The Parent Show");
        assert_eq!(detail.title.overview, "Series summary");
        assert_eq!(detail.seasons.snapshot().len(), 1);
        assert_eq!(app.server_episode_has_parent(&input), Some(true));
    }

    let direct = app.server_title(episode.clone()).await.unwrap();

    assert_eq!(direct.title.card.key, episode);
    assert_eq!(direct.title.card.title, "Loud Night");
    assert!(matches!(
        direct.title.card.playable_sources.as_slice(),
        [crate::Availability::ServerItem { item, .. }] if item.as_str() == "episode-1"
    ));

    let orphan = key(&connected.id, "orphan");

    assert!(matches!(
        app.catalog_title(orphan.clone()).await,
        Err(crate::CatalogError::Media(
            MediaError::EpisodeSeriesUnavailable
        ))
    ));
    assert_eq!(app.server_episode_has_parent(&orphan), Some(false));

    server.finish();
}

#[tokio::test]
async fn movie_retry_checks_both_servers_again_and_uses_target_progress() {
    let directory = tempfile::tempdir().unwrap();
    let mut origin = recording(JELLYFIN_SIGN_IN);
    let mut target = recording(EMBY_SIGN_IN);

    origin.truncate(2);
    target.truncate(2);

    let source = json!({"Id":"hd","SupportsDirectPlay":true,"RunTimeTicks":600000000,
        "MediaStreams":[{"Type":"Video","Height":1080}]});
    let metadata = |tmdb: &str, position: u64| {
        json!({
            "method":"GET","path":"/Users/viewer/Items/movie",
            "headers":{"x-emby-token":"test-token"},
            "response":{"Id":"movie","Type":"Movie","Name":"Fixture","RunTimeTicks":600000000,
                "ProviderIds":{"Tmdb":tmdb},"UserData":{"Played":true,"PlaybackPositionTicks":position},
                "MediaSources":[source.clone()]}
        })
    };

    for _ in 0..5 {
        origin.push(metadata("42", 100000000));
    }
    for (id, pos) in [
        ("42", 0),
        ("42", 10000000),
        ("43", 20000000),
        ("42", 30000000),
        ("42", 40000000),
    ] {
        target.push(with_prefix(metadata(id, pos)));
    }
    target.push(with_prefix(
        json!({"method":"POST","path":"/Items/movie/PlaybackInfo",
        "body":{"MediaSourceId":"hd","StartTimeTicks":40000000},
        "response":{"MediaSources":[source]}}),
    ));

    let jelly = Replay::start(&serde_json::to_string(&origin).unwrap());
    let emby = Replay::start(&serde_json::to_string(&target).unwrap());
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;
    let mut keys = Vec::new();

    for (kind, base) in [
        (MediaBrowserKind::Jellyfin, jelly.base.clone()),
        (MediaBrowserKind::Emby, emby.base.join("/emby").unwrap()),
    ] {
        let server = app
            .sign_in_with_password(
                kind,
                vec![base.into()],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();

        keys.push(key(&server.id, "movie"));
    }

    let (_, profile) = app.media_profile().unwrap();

    for key in &keys {
        let (session, id) = profile.target(key).unwrap();

        let item = session
            .source
            .browse()
            .unwrap()
            .item(&id)
            .await
            .unwrap()
            .unwrap();

        profile.remember(item);
    }

    let failed = crate::VersionId::new("hd");
    let offer = app
        .another_edition(&keys[0], &failed, Some(Duration::from_secs(10)), None)
        .await
        .unwrap();

    assert_eq!(offer.other_provider(), Some("Emby"));
    assert!(matches!(
        offer.prepare(&app).await,
        Err(MediaError::ConnectionChanged)
    ));

    let mut settings = app.download_settings();

    settings.custom_root = Some(directory.path().join("offline"));
    settings.min_free_bytes = 0;
    app.set_download_settings(settings).unwrap();

    let TitleKey::Server { server, item } = &keys[1] else {
        unreachable!()
    };

    app.enqueue_download(akaru_downloads::EnqueueRequest {
        profile_id: app.active_profile().unwrap().id,
        global_key: "movie-recovery".into(),
        canonical_title: Some(keys[1].clone()),
        canonical_episode: Some(crate::EpisodeRef::Movie),
        source: akaru_downloads::SourceKind::Direct,
        metadata: akaru_downloads::DownloadItemMetadata {
            title: "Movie fixture".into(),
            series_title: None,
            media_kind: akaru_downloads::DownloadMediaKind::Movie,
            season: None,
            episode: None,
            chapter: None,
            year: None,
            duration_ms: Some(60000),
            server_id: Some(server.clone()),
            server_item_id: Some(item.clone()),
            library_id: None,
            library_title: None,
            media_source_id: Some("hd".into()),
            quality_label: None,
        },
        payload: akaru_downloads::Payload::InlineFile {
            bytes: vec![1, 2, 3],
            relative_path: "movie.mp4".into(),
        },
        attachments: Vec::new(),
    })
    .unwrap();
    timeout(Duration::from_secs(3), async {
        while app.local_copy(&keys[1], None).is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let local = app
        .prepare_playback(
            keys[1].clone(),
            PlayOptions {
                version: Some(failed.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert!(local.is_local_copy());

    drop(local);

    let fresh = app
        .another_edition(&keys[0], &failed, Some(Duration::from_secs(10)), None)
        .await
        .unwrap();
    let playback = fresh.prepare(&app).await.unwrap();

    assert!(!playback.is_local_copy());
    assert_eq!(playback.key(), &keys[1]);
    assert_eq!(
        playback.source.start_in_part,
        MediaDuration::from_millis(4000)
    );

    jelly.finish();
    emby.finish();
}

#[tokio::test]
async fn connected_history_names_jellyfin_and_emby_after_the_server() {
    let directory = tempfile::tempdir().unwrap();
    let mut jellyfin = recording(JELLYFIN_SIGN_IN);
    let mut emby = recording(EMBY_SIGN_IN);

    jellyfin.truncate(2);
    emby.truncate(2);

    let jellyfin = Replay::start(&serde_json::to_string(&jellyfin).unwrap());
    let emby = Replay::start(&serde_json::to_string(&emby).unwrap());
    let app = start(
        directory.path(),
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await;
    let mut expected = Vec::new();

    for (kind, base, label, provider) in [
        (
            MediaBrowserKind::Jellyfin,
            jellyfin.base.clone(),
            "Jellyfin",
            HistoryProvider::Jellyfin,
        ),
        (
            MediaBrowserKind::Emby,
            emby.base.join("/emby").unwrap(),
            "Emby",
            HistoryProvider::Emby,
        ),
    ] {
        let server = app
            .sign_in_with_password(
                kind,
                vec![base.into()],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();

        expected.push((format!("{} · {label}", server.name), provider));
    }

    let mut rows = app
        .connected_history()
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.name, row.provider))
        .collect::<Vec<_>>();

    rows.sort_by(|a, b| b.0.cmp(&a.0));
    expected.sort_by(|a, b| b.0.cmp(&a.0));

    assert_eq!(rows, expected);
}
