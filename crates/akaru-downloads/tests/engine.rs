use std::{
    fs,
    net::SocketAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_core::bridge::import_bundle;
use akaru_downloads::{
    BestSourceCandidate, Checksum, CredentialHeaders, DiskSpaceProbe, DownloadEngine,
    DownloadErrorClass, DownloadEvent, DownloadItemMetadata, DownloadMediaKind, DownloadState,
    EngineSettings, EnqueueOutcome, EnqueueRequest, FileSetEntry, FileSetPayload, HlsVariantPolicy,
    HlsVodPayload, HttpFilePayload, HttpSource, NewOfflineOp, OfflineOpAction, OfflineOpScope,
    Payload, QueueHaltReason, SourceAuth, SourceKind, SourcePreferenceTier, StorageError,
    WaitReason, download_tag, episode_relative_path, file_set_relative_dir, movie_relative_path,
    pick_best_candidate, sanitize_component,
};
use akaru_net::AddressPolicy;
use akaru_store::Store;
use akaru_types::{
    AniListId, DebridProvider, EpisodeRef, ExtensionId, ProfileId, ServerBackend, ServerId,
    ServerItemId, Timestamp, TitleKey,
};
use axum::{
    Router,
    extract::Path as AxumPath,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use tokio::{
    net::TcpListener,
    sync::Notify,
    time::{sleep, timeout},
};
use url::Url;

struct MockProbe(AtomicU64);

impl DiskSpaceProbe for MockProbe {
    fn available_bytes(&self, _path: &Path) -> Result<u64, StorageError> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}

async fn spawn_router(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    addr
}

fn meta_episode(title: &str, series: &str, season: u32, episode: u32) -> DownloadItemMetadata {
    DownloadItemMetadata {
        title: title.to_owned(),
        series_title: Some(series.to_owned()),
        media_kind: DownloadMediaKind::Episode,
        season: Some(season),
        episode: Some(episode),
        chapter: None,
        year: None,
        duration_ms: Some(120_000),
        server_id: Some(ServerId::new("srv-1")),
        server_item_id: Some(ServerItemId::new(format!("ep-{episode}"))),
        library_id: Some("lib-1".to_owned()),
        library_title: Some("TV Shows".to_owned()),
        media_source_id: Some("src-1".to_owned()),
        quality_label: Some("1080p".to_owned()),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let digest = Sha256::digest(bytes);
    let mut out = String::new();

    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }

    out
}

async fn wait_for_state(
    engine: &DownloadEngine,
    global_key: &str,
    predicate: impl Fn(&DownloadState) -> bool,
) -> DownloadState {
    let mut events = engine.subscribe();

    timeout(Duration::from_secs(5), async {
        loop {
            if let Some(job) = engine.get(global_key).unwrap()
                && predicate(&job.state)
            {
                return job.state;
            }

            let _ = events.recv().await;
        }
    })
    .await
    .expect("timed out waiting for download state")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_resume_after_partial_transfer_and_checksum_verification() {
    let payload: Vec<u8> = (0..4096_u32).map(|i| (i % 251) as u8).collect();
    let expected_hash = sha256_hex(&payload);
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let target_rel = movie_relative_path(
        Some("Movies"),
        "Sample Movie",
        Some(2024),
        "a1b2c3d4",
        "mkv",
    );

    let target_path = root.join(&target_rel);
    let part_path = target_path.with_file_name(format!(
        "{}.part",
        target_path.file_name().unwrap().to_string_lossy()
    ));

    fs::create_dir_all(part_path.parent().unwrap()).unwrap();
    fs::write(&part_path, &payload[..1500]).unwrap();

    let saw_range = Arc::new(Mutex::new(None::<String>));
    let state_payload = Arc::new(payload.clone());
    let state_range = Arc::clone(&saw_range);

    let router = Router::new().route(
        "/movie.mkv",
        get(move |headers: HeaderMap| {
            let bytes = Arc::clone(&state_payload);
            let range_log = Arc::clone(&state_range);

            async move {
                let range_hdr = headers
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                    .map(ToOwned::to_owned);

                *range_log.lock() = range_hdr.clone();

                if let Some(val) = range_hdr
                    && let Some(start_str) =
                        val.strip_prefix("bytes=").and_then(|s| s.strip_suffix('-'))
                    && let Ok(start) = start_str.parse::<usize>()
                {
                    let total = bytes.len();
                    let end = total - 1;
                    let slice = bytes[start..].to_vec();

                    return (
                        StatusCode::PARTIAL_CONTENT,
                        [(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{end}/{total}"),
                        )],
                        slice,
                    )
                        .into_response();
                }

                (StatusCode::OK, bytes.as_ref().clone()).into_response()
            }
        }),
    );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("db.redb")).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "srv:movie".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Sample Movie", "Sample Movie", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/movie.mkv"),
                    headers: vec![("X-Test".to_owned(), "ok".to_owned())],
                    expected_bytes: Some(payload.len() as u64),
                    checksum: Some(Checksum::Sha256(expected_hash)),
                },
                target_rel.clone(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let state = wait_for_state(&engine, "srv:movie", |s| {
        matches!(s, DownloadState::Completed)
    })
    .await;

    assert_eq!(state, DownloadState::Completed);
    assert_eq!(saw_range.lock().as_deref(), Some("bytes=1500-"));
    assert_eq!(fs::read(&target_path).unwrap(), payload);
    assert!(!part_path.exists());

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_resume_range_retries_without_overwriting_the_prefix() {
    check_resume_response("bytes 5-7/8", Some("abcdefgh"), b"abc").await;
    // A replacement 200 with a short Content-Length must not truncate the prefix.
    check_resume_response("bytes 5-7/8", Some("short"), b"abc").await;
    check_resume_response("bytes 5-7/8", None, b"abc").await;
    // A valid but non-final range must remain a partial copy.
    check_resume_response("bytes 3-5/8", None, b"abcdef").await;
}

async fn check_resume_response(
    range: &'static str,
    replacement: Option<&'static str>,
    partial: &[u8],
) {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");

    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("movie.mkv.part"), b"abc").unwrap();

    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&requests);
    let addr = spawn_router(Router::new().route(
        "/movie",
        get(move |headers: HeaderMap| {
            let requested = headers
                .get(header::RANGE)
                .map(|value| value.to_str().unwrap().to_owned());
            let full = requested.is_none();

            log.lock().push(requested);
            async move {
                if full && let Some(body) = replacement {
                    return (StatusCode::OK, body).into_response();
                }
                (
                    StatusCode::PARTIAL_CONTENT,
                    [(header::CONTENT_RANGE, range)],
                    "def",
                )
                    .into_response()
            }
        }),
    ))
    .await;
    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("resume.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .update_settings(EngineSettings {
            max_retries: 0,
            ..EngineSettings::default()
        })
        .unwrap();
    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "resume".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Sample", "Show", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/movie"),
                    headers: Vec::new(),
                    expected_bytes: replacement.map(|_| 8),
                    checksum: None,
                },
                "movie.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let state = wait_for_state(&engine, "resume", |state| {
        matches!(
            state,
            DownloadState::Completed | DownloadState::Failed { .. }
        )
    })
    .await;
    let mut expected = vec![Some("bytes=3-".to_owned())];

    if range == "bytes 5-7/8" {
        expected.push(None);
    }

    assert_eq!(*requests.lock(), expected);

    if replacement == Some("abcdefgh") {
        assert_eq!(state, DownloadState::Completed);
        assert_eq!(fs::read(root.join("movie.mkv")).unwrap(), b"abcdefgh");
        assert!(!root.join("movie.mkv.part").exists());
    } else {
        assert!(matches!(
            state,
            DownloadState::Failed {
                next_retry_at: None,
                ..
            }
        ));
        assert!(!root.join("movie.mkv").exists());
        assert_eq!(fs::read(root.join("movie.mkv.part")).unwrap(), partial);
    }
    engine.shutdown().await;
}

struct TokenCredentials {
    token: &'static str,
}

impl CredentialHeaders for TokenCredentials {
    fn headers(&self, server: &ServerId, _url: &Url) -> Option<Vec<(String, String)>> {
        (server.as_str() == "srv-1")
            .then(|| vec![("X-Plex-Token".to_owned(), self.token.to_owned())])
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_credentials_are_resolved_at_transfer_time_and_never_stored() {
    const TOKEN: &str = "server-token-never-stored";

    let payload = b"server-media-bytes".to_vec();
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let db_path = dir.path().join("credentials.redb");
    let target_rel = movie_relative_path(None, "Server Movie", Some(2024), "c0ffee00", "mkv");
    let served = payload.clone();

    let router = Router::new().route(
        "/server.mkv",
        get(move |headers: HeaderMap| {
            let data = served.clone();

            async move {
                if headers.get("X-Plex-Token").and_then(|v| v.to_str().ok()) == Some(TOKEN) {
                    (StatusCode::OK, data).into_response()
                } else {
                    StatusCode::UNAUTHORIZED.into_response()
                }
            }
        }),
    );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(&db_path).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "srv:auth".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Server Movie", "Server Movie", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Server(ServerId::new("srv-1")),
                    url: format!("http://{addr}/server.mkv"),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                target_rel.clone(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let waiting = wait_for_state(&engine, "srv:auth", |s| {
        matches!(s, DownloadState::Failed { .. })
    })
    .await;

    assert!(matches!(
        waiting,
        DownloadState::Failed {
            error: DownloadErrorClass::CredentialsUnavailable { .. },
            ..
        }
    ));

    engine.set_credentials(Arc::new(TokenCredentials { token: TOKEN }));
    engine.resume("srv:auth").unwrap();

    let state = wait_for_state(&engine, "srv:auth", |s| {
        matches!(s, DownloadState::Completed)
    })
    .await;
    let job = engine.get("srv:auth").unwrap().unwrap();

    assert_eq!(state, DownloadState::Completed);
    assert_eq!(fs::read(root.join(&target_rel)).unwrap(), payload);
    assert!(!serde_json::to_string(&job).unwrap().contains(TOKEN));

    engine.shutdown().await;
    drop(engine);

    let database = fs::read(&db_path).unwrap();

    assert!(
        !database
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_recovery_resumes_interrupted_downloads() {
    let payload = b"recovered-media-content-0123456789".to_vec();
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("restart.redb");
    let root = dir.path().join("downloads");
    let first_gate = Arc::new(Notify::new());
    let second_payload = payload.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let gate_ref = Arc::clone(&first_gate);

    let router = Router::new().route(
        "/video.mp4",
        get(move || {
            let call = calls_ref.fetch_add(1, Ordering::SeqCst);
            let gate = Arc::clone(&gate_ref);
            let data = second_payload.clone();

            async move {
                if call == 0 {
                    gate.notify_one();
                    sleep(Duration::from_secs(30)).await;
                }

                (StatusCode::OK, data).into_response()
            }
        }),
    );
    let addr = spawn_router(router).await;

    {
        let store = Arc::new(Store::open(&db_path).unwrap());
        let engine = DownloadEngine::open(
            store,
            tokio::runtime::Handle::current(),
            Some(root.clone()),
            AddressPolicy::AllowPrivate,
        )
        .unwrap();

        engine
            .enqueue(EnqueueRequest {
                profile_id: ProfileId::new("p1"),
                global_key: "srv:restart".to_owned(),
                canonical_title: None,
                canonical_episode: None,
                source: SourceKind::Direct,
                metadata: meta_episode("Ep 1", "Show", 1, 1),
                payload: Payload::HttpFile(HttpFilePayload::single(
                    HttpSource {
                        auth: SourceAuth::Anonymous,
                        url: format!("http://{addr}/video.mp4"),
                        headers: Vec::new(),
                        expected_bytes: Some(payload.len() as u64),
                        checksum: None,
                    },
                    "Shows/Show/ep1.mp4".to_owned(),
                )),
                attachments: Vec::new(),
            })
            .unwrap();

        timeout(Duration::from_secs(3), first_gate.notified())
            .await
            .unwrap();
        engine.shutdown().await;
    }

    let store = Arc::new(Store::open(&db_path).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let state = wait_for_state(&engine, "srv:restart", |s| {
        matches!(s, DownloadState::Completed)
    })
    .await;

    assert_eq!(state, DownloadState::Completed);
    assert_eq!(fs::read(root.join("Shows/Show/ep1.mp4")).unwrap(), payload);

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plex_enforces_single_concurrent_download_and_emits_waiting_state() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let first_started = Arc::new(Notify::new());
    let release_first = Arc::new(Notify::new());
    let saw_waiting = Arc::new(Mutex::new(false));
    let started_ref = Arc::clone(&first_started);
    let release_ref = Arc::clone(&release_first);

    let router = Router::new().route(
        "/part/{id}",
        get(move |AxumPath(id): AxumPath<String>| {
            let started = Arc::clone(&started_ref);
            let release = Arc::clone(&release_ref);

            async move {
                if id == "1" {
                    started.notify_one();
                    release.notified().await;
                }

                (StatusCode::OK, format!("bytes-{id}")).into_response()
            }
        }),
    );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("plex.redb")).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let mut events = engine.subscribe();
    let source = SourceKind::MediaServer {
        server_id: ServerId::new("plex-1"),
        backend: ServerBackend::Plex,
        server_name: "Living Room Plex".to_owned(),
    };

    for idx in [1_u32, 2] {
        engine
            .enqueue(EnqueueRequest {
                profile_id: ProfileId::new("p1"),
                global_key: format!("plex-1:{idx}"),
                canonical_title: None,
                canonical_episode: None,
                source: source.clone(),
                metadata: meta_episode(&format!("Ep {idx}"), "Show", 1, idx),
                payload: Payload::HttpFile(HttpFilePayload::single(
                    HttpSource {
                        auth: SourceAuth::Anonymous,
                        url: format!("http://{addr}/part/{idx}"),
                        headers: Vec::new(),
                        expected_bytes: Some(7),
                        checksum: None,
                    },
                    format!("Shows/Show/ep{idx}.mkv"),
                )),
                attachments: Vec::new(),
            })
            .unwrap();
    }

    timeout(Duration::from_secs(3), first_started.notified())
        .await
        .unwrap();

    let wait_flag = Arc::clone(&saw_waiting);
    let _ = timeout(Duration::from_secs(2), async {
        loop {
            if let Some(job2) = engine.get("plex-1:2").unwrap()
                && matches!(
                    &job2.state,
                    DownloadState::Waiting {
                        reason: WaitReason::ServerLimit { server_name }
                    } if server_name == "Living Room Plex"
                )
            {
                *wait_flag.lock() = true;
                break;
            }

            let _ = events.recv().await;
        }
    })
    .await;

    assert!(*saw_waiting.lock());

    release_first.notify_one();

    assert_eq!(
        wait_for_state(&engine, "plex-1:1", |s| matches!(
            s,
            DownloadState::Completed
        ))
        .await,
        DownloadState::Completed
    );
    assert_eq!(
        wait_for_state(&engine, "plex-1:2", |s| matches!(
            s,
            DownloadState::Completed
        ))
        .await,
        DownloadState::Completed
    );

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn permanent_errors_do_not_retry_while_transient_errors_recover() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let perm_hits = Arc::new(AtomicUsize::new(0));
    let trans_hits = Arc::new(AtomicUsize::new(0));
    let perm_ref = Arc::clone(&perm_hits);
    let trans_ref = Arc::clone(&trans_hits);

    let router = Router::new()
        .route(
            "/forbidden",
            get(move || {
                perm_ref.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::FORBIDDEN }
            }),
        )
        .route(
            "/flaky",
            get(move || {
                let hit = trans_ref.fetch_add(1, Ordering::SeqCst);

                async move {
                    if hit == 0 {
                        (StatusCode::SERVICE_UNAVAILABLE, "retry").into_response()
                    } else {
                        (StatusCode::OK, "recovered-ok").into_response()
                    }
                }
            }),
        );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("errors.redb")).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .update_settings(EngineSettings {
            base_retry_delay_ms: 20,
            max_retry_delay_ms: 50,
            max_retries: 3,
            ..EngineSettings::default()
        })
        .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "err:perm".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Forbidden", "Show", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/forbidden"),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                "perm.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "err:trans".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Flaky", "Show", 1, 2),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/flaky"),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                "flaky.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let perm_state = wait_for_state(&engine, "err:perm", |s| {
        matches!(s, DownloadState::Failed { .. })
    })
    .await;

    assert!(matches!(
        perm_state,
        DownloadState::Failed {
            error: DownloadErrorClass::Forbidden,
            attempts: 1,
            next_retry_at: None
        }
    ));
    assert_eq!(perm_hits.load(Ordering::SeqCst), 1);

    let trans_state = wait_for_state(&engine, "err:trans", |s| {
        matches!(s, DownloadState::Completed)
    })
    .await;

    assert_eq!(trans_state, DownloadState::Completed);
    assert!(trans_hits.load(Ordering::SeqCst) >= 2);

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn persistent_failures_stop_after_the_retry_budget_without_requeue_writes() {
    let dir = tempdir().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::clone(&hits);
    let addr = spawn_router(Router::new().route(
        "/unavailable",
        get(move || {
            requests.fetch_add(1, Ordering::SeqCst);
            async { StatusCode::SERVICE_UNAVAILABLE }
        }),
    ))
    .await;
    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("retry.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .update_settings(EngineSettings {
            base_retry_delay_ms: 10,
            max_retry_delay_ms: 100,
            max_retries: 2,
            ..EngineSettings::default()
        })
        .unwrap();

    let mut events = engine.subscribe();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "bounded-retry".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Unavailable", "Show", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/unavailable"),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                "unavailable.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let mut failures = Vec::new();
    let mut queued = 0;

    timeout(Duration::from_secs(5), async {
        loop {
            let DownloadEvent::Updated(job) = events.recv().await.unwrap() else {
                continue;
            };
            match job.state {
                DownloadState::Queued => queued += 1,
                DownloadState::Failed {
                    error,
                    attempts,
                    next_retry_at,
                } => {
                    assert_eq!(error, DownloadErrorClass::ServerError { code: 503 });

                    failures.push(attempts);

                    assert!(failures.len() <= 3, "retry budget exceeded");
                    if next_retry_at.is_none() {
                        break;
                    }
                }
                _ => {}
            }
        }
    })
    .await
    .expect("retry budget must reach a terminal failure");

    assert_eq!(failures, [1, 2, 3]);
    assert_eq!(hits.load(Ordering::SeqCst), 3);
    assert_eq!(queued, 1, "only the initial enqueue should publish Queued");

    engine.shutdown().await;
}

fn loopback_request(addr: SocketAddr, key: &str) -> EnqueueRequest {
    EnqueueRequest {
        profile_id: ProfileId::new("p1"),
        global_key: key.to_owned(),
        canonical_title: None,
        canonical_episode: None,
        source: SourceKind::Direct,
        metadata: meta_episode("Sample", "Show", 1, 1),
        payload: Payload::HttpFile(HttpFilePayload::single(
            HttpSource {
                auth: SourceAuth::Anonymous,
                url: format!("http://{addr}/{key}"),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            },
            format!("{key}.mkv"),
        )),
        attachments: Vec::new(),
    }
}

#[tokio::test]
async fn response_size_halts_once_and_resuming_another_job_wakes_disk_waiters() {
    let dir = tempdir().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::clone(&hits);
    let addr = spawn_router(
        Router::new()
            .route(
                "/big",
                get(move || {
                    requests.fetch_add(1, Ordering::SeqCst);
                    async { vec![7_u8; 4096] }
                }),
            )
            .route("/other", get(|| async { "other" })),
    )
    .await;
    let reserve = EngineSettings::default().min_free_bytes;
    let probe = Arc::new(MockProbe(AtomicU64::new(reserve + 1024)));

    let engine = DownloadEngine::with_probe(
        Arc::new(Store::open(dir.path().join("size.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
        probe.clone(),
    )
    .unwrap();

    engine.enqueue(loopback_request(addr, "big")).unwrap();

    let state = wait_for_state(&engine, "big", |state| {
        matches!(
            state,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull { .. }
            }
        )
    })
    .await;

    assert!(matches!(
        state,
        DownloadState::Waiting {
            reason: WaitReason::DiskFull {
                required_bytes: Some(4096),
                ..
            }
        }
    ));

    engine.enqueue(loopback_request(addr, "other")).unwrap();
    engine.pause("other").unwrap();
    // Extra scheduler wakes with unchanged space must not start another GET.
    engine.update_settings(engine.settings()).unwrap();
    tokio::task::yield_now().await;

    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(matches!(
        engine.queue_halt(),
        Some(QueueHaltReason::DiskFull {
            required_bytes: Some(4096),
            ..
        })
    ));

    probe.0.store(reserve + 8192, Ordering::SeqCst);
    engine.resume("other").unwrap();
    for key in ["big", "other"] {
        wait_for_state(&engine, key, |state| {
            matches!(state, DownloadState::Completed)
        })
        .await;
    }

    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert!(engine.queue_halt().is_none());

    engine.shutdown().await;
}

#[tokio::test]
async fn others_go_on_when_the_download_without_room_is_dropped() {
    let drops: [fn(&DownloadEngine); 2] = [
        |engine| engine.cancel("big").unwrap(),
        |engine| assert_eq!(engine.pause("big").unwrap().state, DownloadState::Paused),
    ];

    for drop_it in drops {
        let dir = tempdir().unwrap();
        let addr = spawn_router(
            Router::new()
                .route("/big", get(|| async { vec![7_u8; 4096] }))
                .route("/other", get(|| async { "other" })),
        )
        .await;
        let reserve = EngineSettings::default().min_free_bytes;

        let engine = DownloadEngine::with_probe(
            Arc::new(Store::open(dir.path().join("room.redb")).unwrap()),
            tokio::runtime::Handle::current(),
            Some(dir.path().join("downloads")),
            AddressPolicy::AllowPrivate,
            Arc::new(MockProbe(AtomicU64::new(reserve + 1024))),
        )
        .unwrap();

        engine.enqueue(loopback_request(addr, "big")).unwrap();
        wait_for_state(&engine, "big", |state| {
            matches!(
                state,
                DownloadState::Waiting {
                    reason: WaitReason::DiskFull { .. }
                }
            )
        })
        .await;
        engine.enqueue(loopback_request(addr, "other")).unwrap();
        sleep(Duration::from_millis(100)).await;

        assert!(engine.queue_halt().is_some());
        assert_eq!(
            engine.get("other").unwrap().unwrap().state,
            DownloadState::Queued
        );

        drop_it(&engine);
        wait_for_state(&engine, "other", |state| {
            matches!(state, DownloadState::Completed)
        })
        .await;

        assert!(engine.queue_halt().is_none());

        engine.shutdown().await;
    }
}

#[tokio::test]
async fn cancelled_worker_cannot_undo_an_immediate_resume() {
    let dir = tempdir().unwrap();
    let started = Arc::new(Notify::new());
    let signal = Arc::clone(&started);
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::clone(&hits);
    let addr = spawn_router(Router::new().route(
        "/pause",
        get(move || {
            let signal = Arc::clone(&signal);
            let hit = requests.fetch_add(1, Ordering::SeqCst);
            async move {
                if hit == 0 {
                    signal.notify_one();
                    return std::future::pending::<&'static str>().await;
                }
                "resumed"
            }
        }),
    ))
    .await;
    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("pause.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine.enqueue(loopback_request(addr, "pause")).unwrap();
    timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    // This current-thread runtime cannot poll the old worker between calls.
    assert_eq!(engine.pause("pause").unwrap().state, DownloadState::Paused);
    assert_eq!(engine.resume("pause").unwrap().state, DownloadState::Queued);

    wait_for_state(&engine, "pause", |state| {
        matches!(state, DownloadState::Completed)
    })
    .await;

    assert_eq!(hits.load(Ordering::SeqCst), 2);

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disk_full_halts_queue_and_resumes_when_space_returns() {
    check_disk_recovery(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disk_recovery_does_not_require_manual_resume() {
    check_disk_recovery(true).await;
}

async fn check_disk_recovery(automatic: bool) {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let probe = Arc::new(MockProbe(AtomicU64::new(1024)));
    let router = Router::new().route(
        "/big.mkv",
        get(|| async { (StatusCode::OK, vec![7_u8; 4096]) }),
    );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("disk.redb")).unwrap());

    let engine = DownloadEngine::with_probe(
        store,
        tokio::runtime::Handle::current(),
        Some(root),
        AddressPolicy::AllowPrivate,
        probe.clone(),
    )
    .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "disk:1".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: meta_episode("Big", "Show", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/big.mkv"),
                    headers: Vec::new(),
                    expected_bytes: Some(4096),
                    checksum: None,
                },
                "big.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    let state = wait_for_state(&engine, "disk:1", |s| {
        matches!(
            s,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull { .. }
            }
        )
    })
    .await;

    assert!(matches!(
        state,
        DownloadState::Waiting {
            reason: WaitReason::DiskFull { .. }
        }
    ));
    assert!(matches!(
        engine.queue_halt(),
        Some(QueueHaltReason::DiskFull { .. })
    ));

    probe.0.store(128 * 1024 * 1024, Ordering::SeqCst);
    if automatic {
        // Wake the scheduler without clearing its halt or changing the job.
        engine.update_settings(engine.settings()).unwrap();
    } else {
        engine.resume("disk:1").unwrap();
    }

    assert_eq!(
        wait_for_state(&engine, "disk:1", |s| matches!(s, DownloadState::Completed)).await,
        DownloadState::Completed
    );
    assert!(engine.queue_halt().is_none());

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hls_vod_assembles_highest_variant_ts_and_fmp4_without_ffmpeg() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let router = Router::new()
        .route(
            "/master.m3u8",
            get(|| async {
                "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=500000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1920x1080\nhigh.m3u8\n"
            }),
        )
        .route(
            "/low.m3u8",
            get(|| async { "#EXTM3U\n#EXTINF:2.0,\nlow0.ts\n#EXT-X-ENDLIST\n" }),
        )
        .route(
            "/high.m3u8",
            get(|| async { "#EXTM3U\n#EXTINF:2.0,\nseg0.ts\n#EXTINF:2.0,\nseg1.ts\n#EXT-X-ENDLIST\n" }),
        )
        .route("/seg0.ts", get(|| async { b"TS0-".to_vec() }))
        .route("/seg1.ts", get(|| async { b"TS1!".to_vec() }))
        .route(
            "/fmp4.m3u8",
            get(|| async {
                "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:2.0,\nchunk0.m4s\n#EXTINF:2.0,\nchunk1.m4s\n#EXT-X-ENDLIST\n"
            }),
        )
        .route("/init.mp4", get(|| async { b"FTYP_MOOV_".to_vec() }))
        .route("/chunk0.m4s", get(|| async { b"MOOF0_".to_vec() }))
        .route("/chunk1.m4s", get(|| async { b"MOOF1".to_vec() }));
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("hls.redb")).unwrap());

    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "hls:ts".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::OnlineStream {
                provider: ExtensionId::new("stream-ext"),
            },
            metadata: meta_episode("Ep 1", "Anime", 1, 1),
            payload: Payload::HlsVod(HlsVodPayload {
                playlist_url: format!("http://{addr}/master.m3u8"),
                headers: Vec::new(),
                relative_path: "Shows/Anime/ep1.ts".to_owned(),
                variant_policy: HlsVariantPolicy::HighestBandwidth,
            }),
            attachments: Vec::new(),
        })
        .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "hls:fmp4".to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::OnlineStream {
                provider: ExtensionId::new("stream-ext"),
            },
            metadata: meta_episode("Ep 2", "Anime", 1, 2),
            payload: Payload::HlsVod(HlsVodPayload {
                playlist_url: format!("http://{addr}/fmp4.m3u8"),
                headers: Vec::new(),
                relative_path: "Shows/Anime/ep2.ts".to_owned(),
                variant_policy: HlsVariantPolicy::HighestBandwidth,
            }),
            attachments: Vec::new(),
        })
        .unwrap();

    assert_eq!(
        wait_for_state(&engine, "hls:ts", |s| matches!(s, DownloadState::Completed)).await,
        DownloadState::Completed
    );
    assert_eq!(
        wait_for_state(&engine, "hls:fmp4", |s| matches!(
            s,
            DownloadState::Completed
        ))
        .await,
        DownloadState::Completed
    );

    assert_eq!(
        fs::read(root.join("Shows/Anime/ep1.ts")).unwrap(),
        b"TS0-TS1!"
    );
    assert_eq!(
        fs::read(root.join("Shows/Anime/ep2.mp4")).unwrap(),
        b"FTYP_MOOV_MOOF0_MOOF1"
    );

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_set_saves_manga_chapter_pages_with_file_count_progress() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let router = Router::new()
        .route("/page/1", get(|| async { b"PNG-1".to_vec() }))
        .route("/page/2", get(|| async { b"PNG-2".to_vec() }))
        .route("/page/3", get(|| async { b"PNG-3".to_vec() }));
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("manga.redb")).unwrap());

    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let folder = file_set_relative_dir(
        "Manga",
        "Frieren",
        "Chapter 1",
        &download_tag("manga:1:ch1"),
    );

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "manga:1:ch1".to_owned(),
            canonical_title: Some(TitleKey::AniList(AniListId::new(100))),
            canonical_episode: None,
            source: SourceKind::Manga {
                provider: ExtensionId::new("manga-ext"),
            },
            metadata: DownloadItemMetadata {
                title: "Chapter 1".to_owned(),
                series_title: Some("Frieren".to_owned()),
                media_kind: DownloadMediaKind::MangaChapter,
                season: None,
                episode: None,
                chapter: Some("1".to_owned()),
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: None,
                media_source_id: None,
                quality_label: None,
            },
            payload: Payload::FileSet(FileSetPayload {
                directory: folder.clone(),
                files: vec![
                    FileSetEntry {
                        index: 0,
                        source: HttpSource {
                            auth: SourceAuth::Anonymous,
                            url: format!("http://{addr}/page/1"),
                            headers: Vec::new(),
                            expected_bytes: Some(5),
                            checksum: None,
                        },
                        relative_path: "001.png".to_owned(),
                    },
                    FileSetEntry {
                        index: 1,
                        source: HttpSource {
                            auth: SourceAuth::Anonymous,
                            url: format!("http://{addr}/page/2"),
                            headers: Vec::new(),
                            expected_bytes: Some(5),
                            checksum: None,
                        },
                        relative_path: "002.png".to_owned(),
                    },
                    FileSetEntry {
                        index: 2,
                        source: HttpSource {
                            auth: SourceAuth::Anonymous,
                            url: format!("http://{addr}/page/3"),
                            headers: Vec::new(),
                            expected_bytes: Some(5),
                            checksum: None,
                        },
                        relative_path: "003.png".to_owned(),
                    },
                ],
            }),
            attachments: Vec::new(),
        })
        .unwrap();

    assert_eq!(
        wait_for_state(&engine, "manga:1:ch1", |s| {
            matches!(s, DownloadState::Completed)
        })
        .await,
        DownloadState::Completed
    );

    let job = engine.get("manga:1:ch1").unwrap().unwrap();

    assert_eq!(job.progress.completed_units, 3);
    assert_eq!(job.progress.total_units, Some(3));
    assert_eq!(
        fs::read(root.join(&folder).join("001.png")).unwrap(),
        b"PNG-1"
    );
    assert_eq!(
        fs::read(root.join(&folder).join("003.png")).unwrap(),
        b"PNG-3"
    );

    engine.set_offline_mode(true).unwrap();

    let mut next = EnqueueRequest {
        profile_id: ProfileId::new("p1"),
        global_key: "manga:1:ch2".to_owned(),
        canonical_title: job.canonical_title,
        canonical_episode: None,
        source: job.source,
        metadata: job.metadata,
        payload: job.payload,
        attachments: Vec::new(),
    };

    next.metadata.chapter = Some("2".into());

    let added = engine.enqueue(next.clone()).unwrap();
    let repeated = engine.enqueue(next).unwrap();

    assert!(matches!(added, EnqueueOutcome::Enqueued(_)));
    assert!(
        matches!(repeated, EnqueueOutcome::Deduplicated { existing, .. } if existing.global_key == "manga:1:ch2")
    );

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ownership_and_deduplication_share_one_file_until_last_owner_removes_it() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_ref = Arc::clone(&hits);
    let router = Router::new().route(
        "/ep1.mkv",
        get(move || {
            hits_ref.fetch_add(1, Ordering::SeqCst);
            async { (StatusCode::OK, b"shared-episode-bytes".to_vec()) }
        }),
    );
    let addr = spawn_router(router).await;
    let store = Arc::new(Store::open(dir.path().join("owners.redb")).unwrap());

    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let rel = episode_relative_path(
        Some("Anime"),
        "Frieren",
        Some(1),
        Some(1),
        &download_tag("plex:10"),
        "mkv",
    );
    let canonical = TitleKey::AniList(AniListId::new(154587));
    let ep = EpisodeRef::Main { number: 1 };

    let first = engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("alice"),
            global_key: "plex:10".to_owned(),
            canonical_title: Some(canonical.clone()),
            canonical_episode: Some(ep.clone()),
            source: SourceKind::MediaServer {
                server_id: ServerId::new("plex"),
                backend: ServerBackend::Plex,
                server_name: "Plex".to_owned(),
            },
            metadata: meta_episode("Episode 1", "Frieren", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/ep1.mkv"),
                    headers: Vec::new(),
                    expected_bytes: Some(20),
                    checksum: None,
                },
                rel.clone(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    assert!(matches!(first, EnqueueOutcome::Enqueued(_)));
    assert_eq!(
        wait_for_state(&engine, "plex:10", |s| matches!(
            s,
            DownloadState::Completed
        ))
        .await,
        DownloadState::Completed
    );

    let mut events = engine.subscribe();
    let ownership_change = DownloadEvent::OwnershipChanged {
        global_key: "plex:10".to_owned(),
    };
    let second = engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("bob"),
            global_key: "debrid:99".to_owned(),
            canonical_title: Some(canonical.clone()),
            canonical_episode: Some(ep.clone()),
            source: SourceKind::Debrid {
                provider: DebridProvider::RealDebrid,
            },
            metadata: meta_episode("Episode 1", "Frieren", 1, 1),
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{addr}/ep1.mkv"),
                    headers: Vec::new(),
                    expected_bytes: Some(20),
                    checksum: None,
                },
                "other/ep1.mkv".to_owned(),
            )),
            attachments: Vec::new(),
        })
        .unwrap();

    assert!(matches!(
        second,
        EnqueueOutcome::Deduplicated {
            added_owner: true,
            ..
        }
    ));
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let file_path = root.join(&rel);

    assert_eq!(events.try_recv().unwrap(), ownership_change);
    assert!(file_path.exists());
    assert!(
        engine
            .local_copy(&ProfileId::new("bob"), &canonical, Some(&ep))
            .unwrap()
            .is_some()
    );

    let deleted_on_alice = engine
        .remove_for_profile(&ProfileId::new("alice"), "plex:10")
        .unwrap();

    assert!(!deleted_on_alice);
    assert_eq!(events.try_recv().unwrap(), ownership_change);
    assert!(
        engine
            .get_for_profile(&ProfileId::new("alice"), "plex:10")
            .unwrap()
            .is_none()
    );
    assert!(file_path.exists());
    assert!(
        engine
            .local_copy(&ProfileId::new("alice"), &canonical, Some(&ep))
            .unwrap()
            .is_none()
    );
    assert!(
        engine
            .local_copy(&ProfileId::new("bob"), &canonical, Some(&ep))
            .unwrap()
            .is_some()
    );

    let deleted_on_bob = engine
        .remove_for_profile(&ProfileId::new("bob"), "plex:10")
        .unwrap();

    assert!(deleted_on_bob);
    assert!(!file_path.exists());
    assert!(engine.get("plex:10").unwrap().is_none());

    engine.shutdown().await;
}

fn season_request(server: &str, season: u32, episode: u32) -> EnqueueRequest {
    let item = format!("s{season}e{episode}");
    let mut metadata = meta_episode("Rust and Roses", "Lanterns", season, episode);

    metadata.server_id = Some(ServerId::new(server));
    metadata.server_item_id = Some(ServerItemId::new(&item));

    EnqueueRequest {
        profile_id: ProfileId::new("alice"),
        global_key: format!("{server}:{item}"),
        canonical_title: Some(show_key()),
        canonical_episode: Some(EpisodeRef::Main { number: episode }),
        source: SourceKind::MediaServer {
            server_id: ServerId::new(server),
            backend: ServerBackend::Plex,
            server_name: server.to_owned(),
        },
        metadata,
        payload: Payload::InlineFile {
            bytes: item.clone().into_bytes(),
            relative_path: format!("{server}/{item}.mkv"),
        },
        attachments: Vec::new(),
    }
}

fn show_key() -> TitleKey {
    TitleKey::Server {
        server: ServerId::new("srv-1"),
        item: ServerItemId::new("show"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_season_of_a_show_keeps_its_own_episodes() {
    let dir = tempdir().unwrap();
    let alice = ProfileId::new("alice");

    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("seasons.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    for season in 1..=2 {
        let outcome = engine.enqueue(season_request("srv-1", season, 3)).unwrap();

        assert!(matches!(outcome, EnqueueOutcome::Enqueued(_)));

        wait_for_state(&engine, &format!("srv-1:s{season}e3"), |state| {
            *state == DownloadState::Completed
        })
        .await;
    }

    let from_another_server = engine.enqueue(season_request("srv-2", 2, 3)).unwrap();
    let special_from_another_server = engine.enqueue(season_request("srv-2", 0, 3)).unwrap();

    assert!(matches!(
        from_another_server,
        EnqueueOutcome::Deduplicated { existing, .. } if existing.global_key == "srv-1:s2e3"
    ));
    assert!(matches!(
        special_from_another_server,
        EnqueueOutcome::Enqueued(_)
    ));

    let saved = |item: &str| {
        let key = TitleKey::Server {
            server: ServerId::new("srv-1"),
            item: ServerItemId::new(item),
        };

        engine
            .local_copy(&alice, &key, None)
            .unwrap()
            .map(|copy| fs::read_to_string(copy.primary_path).unwrap())
    };

    assert_eq!(saved("s1e3").as_deref(), Some("s1e3"));
    assert_eq!(saved("s2e3").as_deref(), Some("s2e3"));
    assert_eq!(saved("show"), None);

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn satra2_bridge_downloads_and_rules_remain_usable() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let fixture = include_str!("../../akaru-export/tests/fixtures/satra2-v25.json");
    let bundle = akaru_export::Bundle::from_json(fixture.as_bytes()).unwrap();
    let store = Arc::new(Store::open(dir.path().join("bridge.redb")).unwrap());

    import_bundle(&store, bundle).unwrap();

    let rel_main = "TV Shows/Fixture/Fixture S01E01 [e0e57311].mp4";
    let rel_part2 = "TV Shows/Fixture/Fixture S01E01 Part 2 [e0e57311].mp4";

    fs::create_dir_all(root.join(rel_main).parent().unwrap()).unwrap();
    fs::write(root.join(rel_main), b"part1").unwrap();
    fs::write(root.join(rel_part2), b"part2").unwrap();

    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let profile = ProfileId::new("fixture-local");

    let jobs = engine.list_for_profile(&profile).unwrap();

    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].global_key, "server-fixture:80");
    assert_eq!(jobs[0].md5_tag, "e0e57311");
    assert_eq!(jobs[0].state, DownloadState::Completed);

    let copy = engine
        .local_copy(
            &profile,
            &TitleKey::Server {
                server: ServerId::new("server-fixture"),
                item: ServerItemId::new("80"),
            },
            None,
        )
        .unwrap()
        .expect("bridge local copy resolved");

    assert_eq!(copy.primary_path, root.join(rel_main));
    assert_eq!(copy.part_paths, vec![root.join(rel_part2)]);

    let rules = engine.list_sync_rules(&profile).unwrap();

    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].episode_count, 3);
    assert!(rules[0].is_legacy_bridge);

    engine.shutdown().await;
}

#[test]
fn sanitization_windows_reserved_names_best_source_and_progress_log() {
    assert_eq!(sanitize_component("CON", 60), "_CON");
    assert_eq!(sanitize_component("nul.txt", 60), "_nul.txt");
    assert_eq!(
        sanitize_component("Bad:Name*With/Chars...", 60),
        "Bad_Name_With_Chars"
    );

    let pref = vec![
        SourcePreferenceTier::MediaServer,
        SourcePreferenceTier::Debrid,
        SourcePreferenceTier::OnlineStream,
    ];
    let best = pick_best_candidate(
        vec![
            BestSourceCandidate {
                source: SourceKind::OnlineStream {
                    provider: ExtensionId::new("stream"),
                },
                quality_score: 1080,
                is_lan: false,
                payload: "online",
            },
            BestSourceCandidate {
                source: SourceKind::Debrid {
                    provider: DebridProvider::TorBox,
                },
                quality_score: 2160,
                is_lan: false,
                payload: "debrid",
            },
            BestSourceCandidate {
                source: SourceKind::MediaServer {
                    server_id: ServerId::new("plex"),
                    backend: ServerBackend::Plex,
                    server_name: "Plex".to_owned(),
                },
                quality_score: 1080,
                is_lan: true,
                payload: "server",
            },
        ],
        &pref,
    )
    .unwrap();

    assert_eq!(best.payload, "server");

    let dir = tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let store = Arc::new(Store::open(dir.path().join("ops.redb")).unwrap());

    let engine = DownloadEngine::open(
        store,
        rt.handle().clone(),
        Some(dir.path().join("dl")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();
    let op = engine
        .record_offline_op(NewOfflineOp {
            profile_id: ProfileId::new("p1"),
            item: TitleKey::Server {
                server: ServerId::new("s1"),
                item: ServerItemId::new("item1"),
            },
            server_id: Some(ServerId::new("s1")),
            server_item_id: Some(ServerItemId::new("item1")),
            scope: OfflineOpScope::Item,
            action: OfflineOpAction::Progress {
                position_ms: 42_000,
                duration_ms: Some(120_000),
            },
            occurred_at: Timestamp::from_unix_millis(1_715_000_000_000),
        })
        .unwrap();

    assert_eq!(op.revision, 1);
    assert_eq!(engine.pending_offline_ops(None).unwrap().len(), 1);

    engine.remove_offline_ops(&[op.revision]).unwrap();

    assert!(engine.pending_offline_ops(None).unwrap().is_empty());

    let _ = DownloadEvent::QueueResumed;
}

#[tokio::test]
async fn non_media_successes_retry_without_erasing_a_resumable_prefix() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");

    fs::create_dir_all(&root).unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    let addr = spawn_router(Router::new().route(
        "/pending",
        get(move |headers: HeaderMap| {
            let mut requests = requests.lock();

            requests.push(headers.get(header::RANGE).cloned());

            let n = requests.len();
            async move {
                match n {
                    1 => (StatusCode::ACCEPTED, "Preparing file").into_response(),
                    2 => StatusCode::NO_CONTENT.into_response(),
                    3 => axum::body::Body::from_stream(futures_util::stream::empty::<
                        Result<axum::body::Bytes, std::io::Error>,
                    >())
                    .into_response(),
                    _ => (
                        StatusCode::PARTIAL_CONTENT,
                        [(header::CONTENT_RANGE, "bytes 3-5/6")],
                        "def",
                    )
                        .into_response(),
                }
            }
        }),
    ))
    .await;

    fs::write(root.join("pending.mkv.part"), b"abc").unwrap();

    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("retry-prefix.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .update_settings(EngineSettings {
            base_retry_delay_ms: 10,
            max_retry_delay_ms: 50,
            max_retries: 3,
            ..EngineSettings::default()
        })
        .unwrap();
    engine.enqueue(loopback_request(addr, "pending")).unwrap();

    let state = wait_for_state(&engine, "pending", |state| {
        matches!(
            state,
            DownloadState::Completed
                | DownloadState::Failed {
                    next_retry_at: None,
                    ..
                }
        )
    })
    .await;

    assert_eq!(state, DownloadState::Completed);
    assert_eq!(fs::read(root.join("pending.mkv")).unwrap(), b"abcdef");

    {
        let requests = seen.lock();

        assert_eq!(requests.len(), 4);
        assert!(
            requests
                .iter()
                .all(|h| h.as_ref().is_some_and(|v| v == "bytes=3-"))
        );
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rate_limit_waits_the_given_seconds_but_ignores_a_given_date() {
    let dir = tempdir().unwrap();
    let limited = |retry_after: &'static str| {
        get(move || async move {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, retry_after)],
            )
        })
    };
    let addr = spawn_router(
        Router::new()
            .route("/seconds", limited(" 90 "))
            .route("/date", limited("Fri, 31 Dec 2100 23:59:59 GMT")),
    )
    .await;
    let engine = DownloadEngine::open(
        Arc::new(Store::open(dir.path().join("limits.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(dir.path().join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap();

    engine
        .update_settings(EngineSettings {
            base_retry_delay_ms: 30_000,
            max_retry_delay_ms: 60_000,
            max_retries: 3,
            ..EngineSettings::default()
        })
        .unwrap();

    for (route, retry_after_ms, wait_ms) in
        [("seconds", Some(90_000), 90_000), ("date", None, 30_000)]
    {
        let file = loopback_request(addr, route);
        let playlist = EnqueueRequest {
            global_key: format!("{route}-playlist"),
            payload: Payload::HlsVod(HlsVodPayload {
                playlist_url: format!("http://{addr}/{route}"),
                headers: Vec::new(),
                relative_path: format!("{route}.ts"),
                variant_policy: HlsVariantPolicy::HighestBandwidth,
            }),
            ..loopback_request(addr, route)
        };

        for request in [file, playlist] {
            let key = request.global_key.clone();
            let before = Timestamp::now().unix_millis();

            engine.enqueue(request).unwrap();

            let state = wait_for_state(&engine, &key, |state| {
                matches!(state, DownloadState::Failed { .. })
            })
            .await;
            let after = Timestamp::now().unix_millis();

            let DownloadState::Failed {
                error,
                next_retry_at: Some(next_retry_at),
                ..
            } = state
            else {
                panic!("{key}: {state:?}")
            };
            let next_retry_at = next_retry_at.unix_millis();

            assert_eq!(
                error,
                DownloadErrorClass::RateLimited { retry_after_ms },
                "{key}"
            );
            assert!(next_retry_at >= before + wait_ms, "{key}");
            assert!(next_retry_at <= after + wait_ms, "{key}");
        }
    }

    engine.shutdown().await;
}

#[test]
fn old_download_records_keep_their_variant_indices() {
    use akaru_store::RecordError;

    let source = RecordError::decode::<SourceKind>(&[6]).unwrap();
    let payload = RecordError::decode::<Payload>(&[4, 1, 7, 1, b'a']).unwrap();

    assert_eq!(source, SourceKind::Torrent);
    assert_eq!(
        payload,
        Payload::InlineFile {
            bytes: vec![7],
            relative_path: "a".into()
        }
    );
}

#[cfg(unix)]
fn runs_with_helper(test: &str, helper: &str) -> bool {
    use std::{env, os::unix::fs::PermissionsExt, process::Command};

    const CHILD: &str = "AKARU_TEST_WITH_HELPER";

    if env::var_os(CHILD).is_some() {
        return true;
    }

    let dir = tempdir().unwrap();
    let script = dir.path().join("helper");
    let body = format!(
        r#"#!/bin/sh
read -r request
path=$(printf '%s' "$request" | sed -n 's/.*"file":"\([^"]*\)".*/\1/p')
test -n "$path" || exit 1
{helper}
"#
    );

    fs::write(&script, body).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();

    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", test])
        .env(CHILD, "1")
        .env("AKARU_YTDLP", &script)
        .status()
        .unwrap();

    assert!(status.success());

    false
}

#[cfg(unix)]
#[tokio::test]
async fn joining_waits_until_there_is_room_for_the_result() {
    use akaru_downloads::{WebVideoFile, WebVideoPayload, WebVideoPlan};
    use akaru_web_video::{WebChoice, WebLink};

    let helper = r#"
echo run >> "$path.runs"
if [ "$(wc -l < "$path.runs")" -gt 1 ]; then
    printf 123456 > "$path"
    printf '{"type":"done","bytes":6,"file":"%s","subtitles":[]}\n' "$path"
    exit
fi
echo '{"type":"progress","bytes":4096,"total":4096,"speed":0,"step":"joining"}'
read -r stop
"#;

    if !runs_with_helper("joining_waits_until_there_is_room_for_the_result", helper) {
        return;
    }

    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let reserve = EngineSettings::default().min_free_bytes;
    let probe = Arc::new(MockProbe(AtomicU64::new(reserve + 1024)));

    let engine = DownloadEngine::with_probe(
        Arc::new(Store::open(dir.path().join("db.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::PublicOnly,
        probe.clone(),
    )
    .unwrap();

    engine
        .enqueue(EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: "web:long".into(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::WebVideo { site: "Web".into() },
            metadata: meta_episode("Long", "Videos", 1, 1),
            payload: Payload::WebVideo(WebVideoPayload {
                url: WebLink::parse("https://example.org/long").unwrap(),
                plan: WebVideoPlan::File(WebVideoFile {
                    choice: WebChoice {
                        id: "long".into(),
                        format: "1".into(),
                        audio: Some("2".into()),
                    },
                    relative_path: "Web/Videos/Long [1].mp4".into(),
                    bytes: None,
                }),
                joining: false,
            }),
            attachments: Vec::new(),
        })
        .unwrap();
    wait_for_state(&engine, "web:long", |state| {
        matches!(
            state,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull {
                    required_bytes: Some(4096),
                    ..
                }
            }
        )
    })
    .await;

    engine.update_settings(engine.settings()).unwrap();
    sleep(Duration::from_millis(100)).await;

    assert!(engine.queue_halt().is_some());

    probe.0.store(reserve + 8192, Ordering::SeqCst);
    engine.update_settings(engine.settings()).unwrap();
    wait_for_state(&engine, "web:long", |state| {
        *state == DownloadState::Completed
    })
    .await;

    assert_eq!(
        fs::read(root.join("Web/Videos/Long [1].mp4")).unwrap(),
        b"123456"
    );

    engine.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn web_video_pauses_and_reuses_the_partial_file() {
    use akaru_downloads::{
        Attachment, AttachmentKind, AttachmentSource, DownloadEngineError, WebVideoFile,
        WebVideoPayload, WebVideoPlan,
    };
    use akaru_web_video::{WebChoice, WebLink};

    let helper = r#"
if [ ! -e "$path.part" ]; then
    printf 123 > "$path.part"
    echo '{"type":"progress","bytes":3,"total":6,"speed":1,"step":"joining"}'
    read -r stop
    exit 1
fi
printf 456 >> "$path.part"
mv "$path.part" "$path"
printf WEBVTT > "${path%.*}.en.vtt"
printf '{"type":"done","bytes":6,"file":"%s","subtitles":[]}\n' "$path"
"#;

    if !runs_with_helper("web_video_pauses_and_reuses_the_partial_file", helper) {
        return;
    }

    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let saved = root.join("Web/Videos/Sample [1].mp4");
    let poster = saved.with_extension("poster.jpg");
    let text = saved.with_extension("en.vtt");

    fs::create_dir_all(saved.parent().unwrap()).unwrap();
    for left_behind in [&saved, &poster, &text] {
        fs::write(left_behind, "from an earlier download").unwrap();
    }

    let store = Arc::new(Store::open(dir.path().join("db.redb")).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::PublicOnly,
    )
    .unwrap();
    let mut events = engine.subscribe();
    let key = "web:sample";

    let mut request = EnqueueRequest {
        profile_id: ProfileId::new("p1"),
        global_key: key.into(),
        canonical_title: None,
        canonical_episode: None,
        source: SourceKind::WebVideo { site: "Web".into() },
        metadata: meta_episode("Sample", "Videos", 1, 1),
        payload: Payload::WebVideo(WebVideoPayload {
            url: WebLink::parse("https://example.org/sample").unwrap(),
            plan: WebVideoPlan::File(WebVideoFile {
                choice: WebChoice {
                    id: "sample".into(),
                    format: "1".into(),
                    audio: None,
                },
                relative_path: "Web/Videos/Sample [1].mp4".into(),
                bytes: Some(6),
            }),
            joining: false,
        }),
        attachments: vec![
            Attachment {
                kind: AttachmentKind::Poster,
                relative_path: "Web/Videos/Sample [1].poster.jpg".into(),
                source: AttachmentSource::InlineBytes(vec![1, 2, 3]),
            },
            Attachment {
                kind: AttachmentKind::Subtitle {
                    index: 0,
                    language: Some("en".into()),
                    codec: "vtt".into(),
                    forced: false,
                },
                relative_path: "Web/Videos/Sample [1].en.vtt".into(),
                source: AttachmentSource::WebSubtitle,
            },
        ],
    };

    engine.enqueue(request.clone()).unwrap();
    request.global_key = "web:different".into();

    assert!(matches!(
        engine.enqueue(request),
        Err(DownloadEngineError::PathInUse)
    ));

    timeout(Duration::from_secs(5), async {
        while let Ok(event) = events.recv().await {
            if let DownloadEvent::Updated(job) = event
                && job.progress.downloaded_bytes == 3
            {
                assert!(matches!(&job.payload, Payload::WebVideo(web) if web.joining));

                return;
            }
        }
        panic!()
    })
    .await
    .unwrap();

    let paused = engine.pause(key).unwrap();

    assert_eq!(paused.state, DownloadState::Paused);
    assert_eq!(paused.progress.fraction(), 0.5);

    engine.resume(key).unwrap();
    wait_for_state(&engine, key, |state| *state == DownloadState::Completed).await;

    assert_eq!(fs::read(&saved).unwrap(), b"123456");
    assert_eq!(fs::read(&poster).unwrap(), [1, 2, 3]);
    assert_eq!(fs::read(&text).unwrap(), b"WEBVTT");

    engine.cancel(key).unwrap();

    assert!(!saved.exists());
    assert!(!poster.exists());
    assert!(!text.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_listed_web_video_finds_its_file_when_it_starts() {
    use std::{env, os::unix::fs::PermissionsExt, process::Command};

    use akaru_downloads::{WebVideoPayload, WebVideoPlan, listed_metadata};
    use akaru_web_video::{Event, WebChoice, WebLink, WebQuality, WebVideo};

    const CHILD: &str = "AKARU_TEST_LISTED_WEB_VIDEO";

    let dir = tempdir().unwrap();
    let root = dir.path().join("downloads");
    let script = dir.path().join("helper");

    let listed = WebVideo {
        link: WebLink::parse("https://example.org/watch").unwrap(),
        id: "rings".into(),
        site: "Example".into(),
        title: "Rings".into(),
        uploader: String::new(),
        picture: None,
        length: None,
        live: false,
        qualities: Vec::new(),
        subtitles: Vec::new(),
    };

    if env::var_os(CHILD).is_none() {
        let quality = |height: u32| WebQuality {
            choice: WebChoice {
                id: "rings".into(),
                format: height.to_string(),
                audio: None,
            },
            label: format!("{height}p"),
            height: Some(height),
            bytes: Some(6),
            video: WebLink::parse("https://example.org/rings.mp4").unwrap(),
            audio: None,
            audio_only: false,
            headers: Vec::new(),
            container: "mp4".into(),
        };
        let whole = WebVideo {
            title: "The rings of Saturn".into(),
            uploader: "Small Observatory".into(),
            qualities: vec![quality(2160), quality(720)],
            ..listed
        };

        let answer = serde_json::to_string(&Event::Video(whole)).unwrap();

        fs::write(dir.path().join("video"), format!("{answer}\n")).unwrap();
        fs::write(
            &script,
            r#"#!/bin/sh
read -r request
case "$request" in
    *look_up*) cat "$(dirname "$0")/video" ;;
    *'"format":"720"'*)
        path=$(printf '%s' "$request" | sed -n 's/.*"file":"\([^"]*\)".*/\1/p')
        printf 123456 > "$path"
        printf '{"type":"done","bytes":6,"file":"%s","subtitles":[]}\n' "$path"
        ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();

        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "a_listed_web_video_finds_its_file_when_it_starts",
            ])
            .env(CHILD, "1")
            .env("AKARU_YTDLP", &script)
            .status()
            .unwrap();

        assert!(status.success());

        return;
    }

    let store = Arc::new(Store::open(dir.path().join("db.redb")).unwrap());
    let engine = DownloadEngine::open(
        store,
        tokio::runtime::Handle::current(),
        Some(root.clone()),
        AddressPolicy::PublicOnly,
    )
    .unwrap();
    let request = |key: &str| EnqueueRequest {
        profile_id: ProfileId::new("p1"),
        global_key: key.into(),
        canonical_title: None,
        canonical_episode: None,
        source: SourceKind::WebVideo {
            site: "Example".into(),
        },
        metadata: listed_metadata(&listed),
        payload: Payload::WebVideo(WebVideoPayload {
            url: listed.link.clone(),
            plan: WebVideoPlan::UpTo(1080),
            joining: false,
        }),
        attachments: Vec::new(),
    };
    let saved = root.join("Web/Small Observatory/The rings of Saturn [rings].mp4");

    engine.enqueue(request("web:rings")).unwrap();
    wait_for_state(&engine, "web:rings", |state| {
        *state == DownloadState::Completed
    })
    .await;

    let job = engine.get("web:rings").unwrap().unwrap();

    assert_eq!(fs::read(&saved).unwrap(), b"123456");
    assert_eq!(job.metadata.title, "The rings of Saturn");
    assert_eq!(job.metadata.quality_label.as_deref(), Some("720p"));

    engine.enqueue(request("web:other")).unwrap();
    wait_for_state(&engine, "web:other", |state| {
        matches!(
            state,
            DownloadState::Failed {
                error: DownloadErrorClass::InvalidPath,
                ..
            }
        )
    })
    .await;
    engine.cancel("web:other").unwrap();

    assert!(saved.exists());

    engine.cancel("web:rings").unwrap();

    assert!(!saved.exists());
}
