use std::{
    fs,
    io::{Cursor, Write},
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_app::{
    ActionOutcome, App, Availability, CopyLocation, DownloadState, EnqueueOutcome, EpisodeCard,
    EpisodeRef, FileSetDownloadFile, FileSetDownloadRequest, MangaSource, MediaAction,
    MediaBrowserKind, MediaDuration, OfflineOpAction, OfflineOpScope, PlayOptions, PlaybackEvent,
    PlaybackProgress, ReadingError, StartConfig, TitleKey,
};
use akaru_net::AddressPolicy;
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore};
use akaru_types::{ExtensionId, ServerId, ServerItemId, Timestamp};
use axum::{
    Router,
    extract::Path as AxumPath,
    http::{HeaderMap, StatusCode, Uri, header},
    routing::{get, post},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::{net::TcpListener, time::timeout};
use zeroize::Zeroizing;
use zip::{ZipWriter, write::SimpleFileOptions};

fn json_ok(value: Value) -> (StatusCode, [(header::HeaderName, &'static str); 1], String) {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
}

async fn spawn_router(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    addr
}

async fn wait_completed(app: &App, global_key: &str) {
    let mut events = app.subscribe_downloads();

    timeout(Duration::from_secs(5), async {
        loop {
            if let Some(job) = app.downloads_engine().get(global_key).unwrap()
                && job.state == DownloadState::Completed
            {
                return;
            }

            let _ = events.recv().await;
        }
    })
    .await
    .expect("download did not complete in time");
}

#[tokio::test]
async fn a_made_up_catalog_keeps_its_downloads_beside_its_database() {
    let dir = tempdir().unwrap();
    let config = StartConfig {
        database_path: dir.path().join("app.redb"),
        synthetic_catalog: true,
    };

    let app = App::start(config, Arc::new(MemorySecretStore::default()))
        .await
        .unwrap();

    assert_eq!(app.downloads_engine().root(), dir.path().join("downloads"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_copy_first_playback_offline_progress_log_and_server_replay() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("app.redb");
    let dl_root = dir.path().join("downloads");
    let playback_info_hits = Arc::new(AtomicUsize::new(0));
    let replayed_calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let last_played_iso = Arc::new(Mutex::new("2020-01-01T00:00:00Z".to_owned()));
    let playback_info_ref = Arc::clone(&playback_info_hits);
    let replayed_ref = Arc::clone(&replayed_calls);
    let last_played_ref = Arc::clone(&last_played_iso);

    let router = Router::new()
        .route(
            "/System/Info/Public",
            get(|| async {
                json_ok(json!({
                    "Id": "jf-1",
                    "ServerName": "Home Jellyfin",
                    "Version": "10.10.0",
                    "ProductName": "Jellyfin Server"
                }))
            }),
        )
        .route(
            "/Users/AuthenticateByName",
            post(|| async {
                json_ok(json!({
                    "AccessToken": "jf-token",
                    "User": { "Id": "user-1", "Name": "tester", "Policy": { "IsAdministrator": true } }
                }))
            }),
        )
        .route("/Users/Me", get(|| async { json_ok(json!({ "Id": "user-1" })) }))
        .route(
            "/Users/user-1/Items/{id}",
            get(move |AxumPath(id): AxumPath<String>| {
                let last_played = last_played_ref.lock().clone();

                async move {
                    json_ok(json!({
                        "Id": id,
                        "Name": "Pilot",
                        "SeriesName": "Show",
                        "Type": "Episode",
                        "IndexNumber": 1,
                        "ParentIndexNumber": 1,
                        "RunTimeTicks": 1_200_000_000_u64,
                        "UserData": {
                            "Played": false,
                            "PlaybackPositionTicks": 0,
                            "LastPlayedDate": last_played
                        }
                    }))
                }
            }),
        )
        .route(
            "/Items/{id}/PlaybackInfo",
            post(move |AxumPath(_id): AxumPath<String>| {
                playback_info_ref.fetch_add(1, Ordering::SeqCst);

                async {
                    json_ok(json!({
                        "PlaySessionId": "sess-1",
                        "MediaSources": [{
                            "Id": "src-1",
                            "Name": "1080p",
                            "Container": "mkv",
                            "RunTimeTicks": 1_200_000_000_u64,
                            "SupportsDirectPlay": true,
                            "MediaStreams": [{ "Type": "Video", "Width": 1920, "Height": 1080 }]
                        }]
                    }))
                }
            }),
        )
        .route(
            "/Videos/{id}/stream",
            get(|| async { (StatusCode::OK, b"local-video-payload".to_vec()) }),
        )
        .route(
            "/Sessions/Playing",
            post({
                let log = Arc::clone(&replayed_ref);

                move || {
                    log.lock().push("started".to_owned());
                    async { StatusCode::NO_CONTENT }
                }
            }),
        )
        .route(
            "/Sessions/Playing/Stopped",
            post({
                let log = Arc::clone(&replayed_ref);

                move || {
                    log.lock().push("stopped".to_owned());
                    async { StatusCode::NO_CONTENT }
                }
            }),
        )
        .route(
            "/UserPlayedItems/{id}",
            post({
                let log = Arc::clone(&replayed_ref);

                move |AxumPath(id): AxumPath<String>| {
                    log.lock().push(format!("watched:{id}"));
                    async { json_ok(json!({ "PlaybackPositionTicks": 0 })) }
                }
            }),
        );

    let addr = spawn_router(router).await;
    let secrets = Arc::new(MemorySecretStore::default());
    let app = App::start_with_downloads(
        StartConfig {
            database_path: db_path,
            synthetic_catalog: false,
        },
        secrets,
        Some(dl_root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();

    app.sign_in_with_password(
        MediaBrowserKind::Jellyfin,
        vec![format!("http://{addr}")],
        "tester".to_owned(),
        "secret".to_owned(),
        true,
    )
    .await
    .unwrap();

    let server_id = ServerId::new("jf-1");
    let item_id = ServerItemId::new("ep-1");

    let title_key = TitleKey::Server {
        server: server_id.clone(),
        item: item_id.clone(),
    };

    let outcome = app
        .perform(MediaAction::Download {
            key: title_key.clone(),
        })
        .await
        .unwrap();

    assert_eq!(
        outcome,
        ActionOutcome::DownloadQueued {
            key: title_key.clone(),
            added: 1,
        }
    );

    wait_completed(&app, "jf-1:ep-1").await;

    let copy = app.local_copy(&title_key, None).expect("local copy exists");

    assert!(copy.primary_path.exists());

    let card = EpisodeCard {
        title_key: title_key.clone(),
        reference: EpisodeRef::Main { number: 1 },
        season: None,
        title: "Pilot".to_owned(),
        overview: String::new(),
        thumbnail: None,
        duration: Some(MediaDuration::from_millis(120_000)),
        availability: vec![Availability::ServerItem {
            server: server_id.clone(),
            item: item_id.clone(),
            version: None,
        }],
    };
    let copies = app.episode_copies(&card);

    assert_eq!(copies[0].name, "This device");
    assert_eq!(copies[0].location, CopyLocation::Local);

    let hits_before = playback_info_hits.load(Ordering::SeqCst);
    let session = app
        .prepare_playback(title_key.clone(), PlayOptions::default())
        .await
        .unwrap();

    assert!(session.is_local_copy());
    assert!(session.source.parts[0].url.starts_with("file://"));
    assert_eq!(playback_info_hits.load(Ordering::SeqCst), hits_before);

    app.set_offline_mode(true).unwrap();
    session
        .report(
            PlaybackEvent::Paused,
            PlaybackProgress {
                position: MediaDuration::from_millis(45_000),
                duration: Some(MediaDuration::from_millis(120_000)),
                audio_stream: None,
                subtitle_stream: None,
            },
        )
        .await
        .unwrap();
    session
        .report(
            PlaybackEvent::Completed,
            PlaybackProgress {
                position: MediaDuration::from_millis(120_000),
                duration: Some(MediaDuration::from_millis(120_000)),
                audio_stream: None,
                subtitle_stream: None,
            },
        )
        .await
        .unwrap();

    let pending = app.downloads_engine().pending_offline_ops(None).unwrap();

    assert_eq!(pending.len(), 2);

    app.set_offline_mode(false).unwrap();

    let report = app.sync_now().await.unwrap();

    assert_eq!(report.replayed_ops, 2);
    assert_eq!(
        *replayed_calls.lock(),
        vec!["started", "stopped", "watched:ep-1"]
    );
    assert!(
        app.downloads_engine()
            .pending_offline_ops(None)
            .unwrap()
            .is_empty()
    );

    *last_played_iso.lock() = "2099-01-01T00:00:00Z".to_owned();
    app.record_offline_progress_event(
        title_key.clone(),
        Some(server_id),
        Some(item_id),
        OfflineOpScope::Item,
        OfflineOpAction::Watched,
        Timestamp::from_unix_millis(1_700_000_000_000),
    )
    .unwrap();

    let stale_report = app.sync_now().await.unwrap();

    assert_eq!(stale_report.skipped_stale_ops, 1);
    assert_eq!(stale_report.replayed_ops, 0);

    app.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reader_file_set_entry_point_saves_chapter_pages() {
    let dir = tempdir().unwrap();
    let dl_root = dir.path().join("downloads");
    let router = Router::new()
        .route(
            "/p1.jpg",
            get(|| async { (StatusCode::OK, b"JPG1".to_vec()) }),
        )
        .route(
            "/p2.jpg",
            get(|| async { (StatusCode::OK, b"JPG2".to_vec()) }),
        );
    let addr = spawn_router(router).await;
    let secrets = Arc::new(MemorySecretStore::default());

    let app = App::start_with_downloads(
        StartConfig {
            database_path: dir.path().join("reader.redb"),
            synthetic_catalog: false,
        },
        secrets,
        Some(dl_root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();

    let outcome = app
        .enqueue_file_set(FileSetDownloadRequest {
            chapter: Some("5".into()),
            inline_epub: None,
            global_key: "manga:reader:ch5".to_owned(),
            title_key: None,
            category: "Manga".to_owned(),
            series_title: "Witch Hat Atelier".to_owned(),
            unit_title: "Chapter 5".to_owned(),
            provider_id: ExtensionId::new("manga-reader"),
            is_book: false,
            files: vec![
                FileSetDownloadFile {
                    auth: akaru_downloads::SourceAuth::Anonymous,
                    url: format!("http://{addr}/p1.jpg"),
                    headers: Vec::new(),
                    filename: "001.jpg".to_owned(),
                    expected_bytes: Some(4),
                },
                FileSetDownloadFile {
                    auth: akaru_downloads::SourceAuth::Anonymous,
                    url: format!("http://{addr}/p2.jpg"),
                    headers: Vec::new(),
                    filename: "002.jpg".to_owned(),
                    expected_bytes: Some(4),
                },
            ],
            cover_url: None,
            cover_headers: Vec::new(),
        })
        .unwrap();

    assert!(matches!(outcome, EnqueueOutcome::Enqueued(_)));

    wait_completed(&app, "manga:reader:ch5").await;

    let job = app
        .downloads()
        .unwrap()
        .into_iter()
        .find(|j| j.global_key == "manga:reader:ch5")
        .unwrap();
    let dir_rel = job.resolved_primary_path.unwrap();
    let (chapter, title, _) = app.saved_manga_chapter("manga:reader:ch5").unwrap();
    let pages = app.manga_pages(chapter.source).await.unwrap();

    assert_eq!(chapter.number, "5");
    assert_eq!(title, "Witch Hat Atelier");
    assert_eq!(
        pages,
        [
            akaru_app::MangaPage::File(dl_root.join(&dir_rel).join("001.jpg")),
            akaru_app::MangaPage::File(dl_root.join(&dir_rel).join("002.jpg")),
        ]
    );

    assert_eq!(
        fs::read(dl_root.join(&dir_rel).join("001.jpg")).unwrap(),
        b"JPG1"
    );
    assert_eq!(
        fs::read(dl_root.join(&dir_rel).join("002.jpg")).unwrap(),
        b"JPG2"
    );

    app.set_offline_mode(true).unwrap();

    let saved = MangaSource::Saved("manga:reader:ch5".into());

    assert_eq!(app.manga_pages(saved).await.unwrap(), pages);

    app.shutdown().await;
}

fn fixture_epub() -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));

    for (name, text) in [
        (
            "META-INF/container.xml",
            "<container><rootfiles><rootfile full-path='book.opf'/></rootfiles></container>",
        ),
        (
            "book.opf",
            "<package><metadata><title>Star Charts</title></metadata><manifest><item id='one' href='one.xhtml'/></manifest><spine><itemref idref='one'/></spine></package>",
        ),
        (
            "one.xhtml",
            "<html><body><h1>Departure</h1><p>The tide turned.</p></body></html>",
        ),
    ] {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }

    archive.finish().unwrap().into_inner()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn authenticated_opds_download_uses_a_secret_reference_and_reopens_offline() {
    let dir = tempdir().unwrap();
    let dl_root = dir.path().join("downloads");
    let archive = fixture_epub();
    let router = Router::new()
        .route("/opds", get(|headers: HeaderMap| async move {
            assert_eq!(headers.get(header::AUTHORIZATION).unwrap(), "Basic dGVzdDpyZWFkZXI=");

            r#"<feed><title>Library</title><entry><title>Star Charts</title><link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="/star.epub?edition=2"/></entry></feed>"#
        }))
        .route("/star.epub", get(move |headers: HeaderMap| {
            let bytes = archive.clone();

            async move {
                assert_eq!(headers.get(header::AUTHORIZATION).unwrap(), "Basic dGVzdDpyZWFkZXI=");

                bytes
            }
        }));
    let addr = spawn_router(router).await;
    let secrets = Arc::new(MemorySecretStore::default());

    let app = App::start_with_downloads(
        StartConfig {
            database_path: dir.path().join("books.redb"),
            synthetic_catalog: false,
        },
        secrets.clone(),
        Some(dl_root),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();
    let catalog = app
        .add_opds_catalog(
            "Fixture".into(),
            format!("http://{addr}/opds"),
            "test".into(),
            Zeroizing::new("reader".into()),
        )
        .await
        .unwrap();

    let (_, mut books) = app.opds_feed(catalog.id, None).await.unwrap();
    let book = books.pop().unwrap();
    let request = app.book_download_request(book.clone()).await.unwrap();
    let outcome = app.request_reading_download(request).await.unwrap();
    let EnqueueOutcome::Enqueued(job) = outcome else {
        panic!("expected a new book download")
    };
    let akaru_downloads::Payload::FileSet(set) = &job.payload else {
        panic!("expected a file set")
    };
    let source = &set.files[0].source;
    let akaru_downloads::SourceAuth::PrivateReading { secret, .. } = &source.auth else {
        panic!("expected a credential reference")
    };
    let secret = SecretId::new(secret).unwrap();

    assert!(source.headers.is_empty());
    assert_eq!(source.url, format!("http://{addr}"));
    assert!(secrets.get(&secret).unwrap().is_some());

    wait_completed(&app, &book.key).await;
    app.set_offline_mode(true).unwrap();

    let saved = app.saved_book(&book.key).unwrap();
    let reopened = app.open_book(&saved).await.unwrap();
    let from_source = app.open_book(&book).await.unwrap();

    assert_eq!(reopened, from_source);
    assert_eq!(reopened.title, "Star Charts");
    assert_eq!(reopened.spine[0].blocks[1].text, "The tide turned.");

    assert!(app.remove_download(&book.key).unwrap());
    assert!(secrets.get(&secret).unwrap().is_none());

    let refused = [
        app.open_book(&book).await.err(),
        app.opds_feed(catalog.id, None).await.err(),
    ];

    assert!(
        refused
            .iter()
            .all(|error| error.as_ref().is_some_and(ReadingError::is_offline)),
        "{refused:?}"
    );

    app.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_books_are_listed_and_downloaded_with_the_servers_own_headers() {
    let dir = tempdir().unwrap();
    let archive = fixture_epub();
    let server = Router::new()
        .route(
            "/System/Info/Public",
            get(|| async {
                json_ok(json!({
                    "Id": "jf-1",
                    "ServerName": "Home Jellyfin",
                    "Version": "10.10.0",
                    "ProductName": "Jellyfin Server"
                }))
            }),
        )
        .route(
            "/Users/AuthenticateByName",
            post(|| async {
                json_ok(json!({
                    "AccessToken": "jf-token",
                    "User": { "Id": "user-1", "Name": "tester" }
                }))
            }),
        )
        .route(
            "/Users/user-1/Views",
            get(|| async {
                json_ok(json!({ "Items": [
                    { "Id": "films", "Name": "Films", "CollectionType": "movies" },
                    { "Id": "shelf", "Name": "Bookshelf", "CollectionType": "books" }
                ]}))
            }),
        )
        .route(
            "/Items",
            get(|uri: Uri| async move {
                let query = uri.query().unwrap_or_default();

                assert!(query.contains("ParentId=shelf"), "{query}");
                assert!(query.contains("IncludeItemTypes=Book"), "{query}");

                json_ok(json!({
                    "TotalRecordCount": 1,
                    "Items": [{ "Id": "book 1", "Name": "Star Charts", "Type": "Book" }]
                }))
            }),
        )
        .route(
            "/Items/{id}/Download",
            get(
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| async move {
                    assert_eq!(id, "book 1");
                    assert_eq!(headers.get("x-emby-token").unwrap(), "jf-token");

                    archive
                },
            ),
        );
    let addr = spawn_router(Router::new().nest("/media", server)).await;

    let app = App::start_with_downloads(
        StartConfig {
            database_path: dir.path().join("books.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();

    app.sign_in_with_password(
        MediaBrowserKind::Jellyfin,
        vec![format!("http://{addr}/media")],
        "tester".into(),
        "secret".into(),
        true,
    )
    .await
    .unwrap();

    let books = app.server_books().await.unwrap();

    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "Star Charts");
    assert_eq!(books[0].detail, "Bookshelf");

    let streamed = app.open_book(&books[0]).await.unwrap();
    let request = app.book_download_request(books[0].clone()).await.unwrap();

    assert_eq!(streamed.title, "Star Charts");

    let outcome = app.request_reading_download(request).await.unwrap();
    let EnqueueOutcome::Enqueued(job) = outcome else {
        panic!("expected a new book download")
    };
    let akaru_downloads::Payload::FileSet(set) = &job.payload else {
        panic!("expected a file set")
    };

    assert_eq!(
        set.files[0].source.url,
        format!("http://{addr}/media/Items/book%201/Download")
    );

    wait_completed(&app, &books[0].key).await;
    app.set_offline_mode(true).unwrap();

    let saved = app.saved_book(&books[0].key).unwrap();

    assert_eq!(app.open_book(&saved).await.unwrap(), streamed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trip_preview_measures_without_get_and_confirmation_obeys_cap() {
    let dir = tempdir().unwrap();
    let transfers = Arc::new(AtomicUsize::new(0));
    let gets = Arc::clone(&transfers);
    let list = || async {
        json_ok(json!({"Items": [
            {"Id":"e1","Name":"Pilot","Type":"Episode","SeasonId":"season-one","ParentIndexNumber":1,"IndexNumber":1,
             "RunTimeTicks": 12_000_000_000u64, "UserData":{"PlaybackPositionTicks": 100_000_000u64}},
            {"Id":"e2","Name":"Second","Type":"Episode","SeasonId":"season-one","ParentIndexNumber":1,"IndexNumber":2,
             "RunTimeTicks": 12_000_000_000u64, "UserData":{"PlaybackPositionTicks": 100_000_000u64}}
        ]}))
    };

    let router = Router::new()
        .route("/System/Info/Public", get(|| async { json_ok(json!({
            "Id":"trip-server","ServerName":"Trip fixture","Version":"10.10.0","ProductName":"Jellyfin Server"
        })) }))
        .route("/Users/AuthenticateByName", post(|| async { json_ok(json!({
            "AccessToken":"trip-fixture","User":{"Id":"viewer","Name":"viewer","Policy":{"IsAdministrator":true}}
        })) }))
        .route("/Users/Me",get(|| async {json_ok(json!({"Id":"viewer"}))}))
        .route("/Users/viewer",get(|| async {json_ok(json!({"Id":"viewer"}))}))
        .route("/UserItems/Resume",get(list))
        .route("/Users/viewer/Items/Resume",get(list))
        .route("/Shows/NextUp",get(list))
        .route("/Shows/season-one/Seasons",get(|| async {json_ok(json!({"Items":[]}))}))
        .route("/Items",get(list))
        .route("/Users/viewer/Items/Latest",get(|| async {json_ok(json!([]))}))
        .route("/Items/{id}/PlaybackInfo", post(|| async {
            json_ok(json!({"MediaSources":[{"Id":"original","Container":"mkv","SupportsDirectPlay":true}]}))
        }))
        .route("/Videos/{id}/stream",get(move || {
             gets.fetch_add(1,Ordering::SeqCst);
             async { "12345678" }
        }).head(|AxumPath(id): AxumPath<String>| async move {
             let length = if id == "e1" { "8" } else { "4" };
             (StatusCode::OK, [(header::CONTENT_LENGTH,length)], "")
        }));
    let addr = spawn_router(router).await;
    let app = App::start_with_downloads(
        StartConfig {
            database_path: dir.path().join("trip.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();

    app.sign_in_with_password(
        MediaBrowserKind::Jellyfin,
        vec![format!("http://{addr}")],
        "viewer".to_owned(),
        "fixture".to_owned(),
        true,
    )
    .await
    .unwrap();

    assert!(
        app.connection_report(true)
            .await
            .iter()
            .any(|line| line.contains("Online"))
    );
    // Both episodes surface as recommendations for the same season.
    // Even though the second fits by itself, it cannot bypass the first.
    assert!(app.plan_trip(0, 12).await.is_err());
    assert!(app.plan_trip(6, 12).await.is_err());
    assert!(app.plan_trip(2, 0).await.is_err());

    let exact = app.plan_trip(2, 12).await.unwrap();

    assert_eq!(exact.bytes(), 12);
    assert_eq!(exact.episodes().count(), 2);

    let single = app.plan_trip(1, 12).await.unwrap();

    assert_eq!(single.bytes(), 8);
    assert_eq!(single.episodes().count(), 1);

    let small = app.plan_trip(2, 4).await.unwrap();

    assert_eq!(small.episodes().count(), 0);

    let plan = app.plan_trip(2, 11).await.unwrap();

    assert_eq!(plan.bytes(), 8);
    assert_eq!(plan.episodes().count(), 1);
    assert_eq!(transfers.load(Ordering::SeqCst), 0);
    assert!(app.downloads().unwrap().is_empty());
    assert_eq!(app.start_trip(plan).unwrap(), 1);

    wait_completed(&app, "trip-server:e1").await;

    assert_eq!(transfers.load(Ordering::SeqCst), 1);
    assert_eq!(app.downloads().unwrap().len(), 1);

    app.set_offline_mode(true).unwrap();

    assert!(app.plan_trip(2, 16).await.is_err());
    assert!(app.start_trip(exact).is_err());
    assert_eq!(app.downloads().unwrap().len(), 1);
    assert!(
        app.connection_report(true)
            .await
            .iter()
            .any(|line| line.contains("1 saved file"))
    );

    app.shutdown().await;
}
