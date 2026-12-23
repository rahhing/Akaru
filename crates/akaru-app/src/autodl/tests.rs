use std::sync::Arc;

use akaru_autodl::{QueueState, Repository, Target, Ticket};
use akaru_core::DomainEvent;
use akaru_secrets::{SecretId, SecretStore, SecretValue};
use akaru_types::{EpisodeRef, Timestamp, TitleKey};
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::json;

use crate::{
    AniListId, App, MemorySecretStore, StartConfig,
    autodl::{
        AutoDownloadEventKind, Destination, MatchHint, MatchedEpisodes, QueueItem, Settings,
        feed_secret,
    },
    streaming::{TorrentClient, TorrentClientEndpoint},
};

#[tokio::test]
async fn subscriptions_and_preferences_stay_in_their_profile() {
    let directory = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());

    let app = App::start_with_downloads(
        StartConfig {
            database_path: directory.path().join("store.redb"),
            synthetic_catalog: false,
        },
        secrets.clone(),
        Some(directory.path().join("downloads")),
        akaru_net::AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();
    let original = app.active_profile().unwrap().id;
    let guest = app.create_profile("Guest".into(), None).await.unwrap();
    let feed = "https://feed.invalid/rss?fixture=secret-value";

    let id = app
        .save_auto_download_feed(original.clone(), "Fixture".into(), feed.into())
        .await
        .unwrap();

    app.set_auto_download_settings(
        original.clone(),
        Settings {
            target: Target::Debrid,
            ..Settings::default()
        },
    )
    .await
    .unwrap();

    let snapshot = app.auto_download_snapshot().unwrap();

    assert_eq!(snapshot.settings.feeds[0].name, "Fixture");
    assert_eq!(snapshot.settings.target, Target::Debrid);
    assert_eq!(
        secrets
            .get(&feed_secret(&original, id).unwrap())
            .unwrap()
            .unwrap()
            .expose(),
        feed.as_bytes()
    );

    app.switch_profile(guest.id, None).await.unwrap();

    assert_eq!(
        app.auto_download_snapshot().unwrap().settings,
        Settings::default()
    );
    assert!(
        app.delete_auto_download_feed(original.clone(), id)
            .await
            .is_err()
    );

    app.switch_profile(original.clone(), None).await.unwrap();
    app.delete_auto_download_feed(original.clone(), id)
        .await
        .unwrap();

    assert!(
        app.auto_download_snapshot()
            .unwrap()
            .settings
            .feeds
            .is_empty()
    );
    assert!(
        secrets
            .get(&feed_secret(&original, id).unwrap())
            .unwrap()
            .is_none()
    );

    app.shutdown().await;
}

#[tokio::test]
async fn changes_the_downloader_badge_depends_on_are_announced() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("library");

    std::fs::create_dir(&library).unwrap();

    let app = App::start_with_downloads(
        StartConfig {
            database_path: directory.path().join("store.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        Some(directory.path().join("downloads")),
        akaru_net::AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();
    let owner = app.active_profile().unwrap().id;
    let mut downloader = app.subscribe_auto_downloads();
    let mut domain = app.subscribe_events();

    let (root, _) = app.add_library_root(library).await.unwrap();
    let added = downloader.try_recv().unwrap();

    app.remove_library_root(root.id).await.unwrap();

    let removed = downloader.try_recv().unwrap();

    assert_eq!(added.profile, owner);
    assert_eq!(added.kind, AutoDownloadEventKind::Changed);
    assert_eq!(removed.kind, AutoDownloadEventKind::Changed);
    assert!(downloader.try_recv().is_err());

    app.set_offline_mode(true).unwrap();

    assert_eq!(
        domain.try_recv().unwrap(),
        DomainEvent::SettingsChanged {
            profile: owner.clone()
        }
    );

    app.set_offline_mode(false).unwrap();
    domain.try_recv().unwrap();
    app.set_link_preferences(owner.clone(), crate::link::LinkPreferences::default())
        .await
        .unwrap();

    assert_eq!(
        domain.try_recv().unwrap(),
        DomainEvent::SettingsChanged { profile: owner }
    );

    app.shutdown().await;
}

#[tokio::test]
async fn external_completion_matches_an_offset_episode_in_the_local_library() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("library");
    let transfer = library.join("Auto Downloader").join("24");
    let remote = transfer.to_str().unwrap().to_owned();
    let filename = "Unknown Release - 27 (1080p).mkv";
    let server = Router::new()
        .route("/api/v2/torrents/add", post(|| async { "Ok." }))
        .route(
            "/api/v2/torrents/info",
            get(move || {
                let remote = remote.clone();

                async move {
                    Json(json!([{ "state": "uploading", "progress": 1.0, "save_path": remote }]))
                }
            }),
        )
        .route(
            "/api/v2/torrents/files",
            get(move || async move {
                Json(json!([{ "name": filename, "priority": 1, "progress": 1.0 }]))
            }),
        );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", socket.local_addr().unwrap());

    let server = tokio::spawn(async move { axum::serve(socket, server).await.unwrap() });
    let secrets = Arc::new(MemorySecretStore::default());
    let app = App::start_with_downloads(
        StartConfig {
            database_path: directory.path().join("store.redb"),
            synthetic_catalog: false,
        },
        secrets.clone(),
        Some(directory.path().join("downloads")),
        akaru_net::AddressPolicy::AllowPrivate,
    )
    .await
    .unwrap();

    std::fs::create_dir_all(&transfer).unwrap();
    std::fs::write(transfer.join(filename), b"fixture").unwrap();

    app.add_library_root(library.clone()).await.unwrap();
    app.configure_torrent_client(
        TorrentClient::QBittorrent,
        TorrentClientEndpoint {
            url: endpoint,
            username: String::new(),
        },
        None,
    )
    .await
    .unwrap();

    let profile = app.active_profile().unwrap().id;
    let title = TitleKey::AniList(AniListId::new(900123));
    let episode = EpisodeRef::Main { number: 3 };
    let now = Timestamp::now();
    let source = SecretId::new("mock-transfer").unwrap();

    let item = QueueItem {
        id: 24,
        rule: 4,
        title: "Known title".into(),
        release: filename.into(),
        provider: "mock".into(),
        resolution: Some(1080),
        hint: MatchHint {
            title: title.clone(),
            episodes: MatchedEpisodes::Single {
                episode: episode.clone(),
                release_number: Some(27),
            },
        },
        score: 0,
        seeders: None,
        ready_at: now,
        added_at: now,
        updated_at: now,
        source_secret: source.as_str().into(),
        destination: Destination {
            target: Target::QBittorrent,
            root: Some(library),
            client_directory: String::new(),
        },
        state: QueueState::Queued,
    };
    let store = app.scope.store();
    let records = Repository::new(&store, &profile);
    let mut notifications = app.subscribe_auto_downloads();

    secrets
        .set(
            &source,
            &SecretValue::new(
                b"magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".to_vec(),
            ),
        )
        .unwrap();
    records.save_item(&item).unwrap();
    app.run_auto_downloader_now().await.unwrap();

    assert!(matches!(
        records.queue().unwrap()[0].state,
        QueueState::Running(Ticket::External { .. })
    ));
    assert_eq!(
        notifications.try_recv().unwrap().kind,
        AutoDownloadEventKind::Started
    );

    app.run_auto_downloader_now().await.unwrap();

    let files = app
        .local_profile()
        .unwrap()
        .visible_files(Some(&title))
        .unwrap();
    let finished = notifications.try_recv().unwrap();

    assert_eq!(records.queue().unwrap()[0].state, QueueState::Finished);
    assert_eq!(finished.kind, AutoDownloadEventKind::Finished);
    assert_eq!(finished.title, Some(title.clone()));
    assert_eq!(files.len(), 1);
    assert!(App::file_belongs_to_episode(&files[0], &title, &episode));

    app.shutdown().await;
    server.abort();
}
