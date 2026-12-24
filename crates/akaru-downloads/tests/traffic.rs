use std::{
    convert::Infallible,
    net::SocketAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_downloads::{
    DownloadEngine, DownloadEvent, DownloadItemMetadata, DownloadMediaKind, DownloadState,
    EnqueueOutcome, EnqueueRequest, HttpFilePayload, HttpSource, MobileData, Pace, Payload,
    SourceAuth, SourceKind, Traffic, WaitReason,
};
use akaru_net::AddressPolicy;
use akaru_store::Store;
use akaru_types::ProfileId;
use axum::{Router, body::Body, routing::get};
use futures_util::stream;
use tempfile::tempdir;
use tokio::{
    net::TcpListener,
    time::{Instant, sleep, timeout},
};

const PIECE: usize = 16 * 1024;
const PIECES: usize = 60;
const BETWEEN_PIECES: Duration = Duration::from_millis(20);

struct SlowServer {
    address: SocketAddr,
    requests: Arc<AtomicUsize>,
}

impl SlowServer {
    async fn start() -> Self {
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&requests);
        let router = Router::new().route(
            "/{name}",
            get(move || {
                counted.fetch_add(1, Ordering::SeqCst);

                async {
                    Body::from_stream(stream::unfold(0, |sent| async move {
                        if sent == PIECES {
                            return None;
                        }

                        sleep(BETWEEN_PIECES).await;

                        Some((Ok::<_, Infallible>(vec![7_u8; PIECE]), sent + 1))
                    }))
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        Self { address, requests }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    fn episode(&self, name: &str) -> EnqueueRequest {
        EnqueueRequest {
            profile_id: ProfileId::new("p1"),
            global_key: name.to_owned(),
            canonical_title: None,
            canonical_episode: None,
            source: SourceKind::Direct,
            metadata: DownloadItemMetadata {
                title: name.to_owned(),
                series_title: None,
                media_kind: DownloadMediaKind::Movie,
                season: None,
                episode: None,
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: None,
                media_source_id: None,
                quality_label: None,
            },
            payload: Payload::HttpFile(HttpFilePayload::single(
                HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: format!("http://{}/{name}", self.address),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                format!("{name}.mkv"),
            )),
            attachments: Vec::new(),
        }
    }
}

fn open_engine(folder: &Path) -> DownloadEngine {
    DownloadEngine::open(
        Arc::new(Store::open(folder.join("traffic.redb")).unwrap()),
        tokio::runtime::Handle::current(),
        Some(folder.join("downloads")),
        AddressPolicy::AllowPrivate,
    )
    .unwrap()
}

async fn reaches(engine: &DownloadEngine, key: &str, wanted: DownloadState) {
    let reached = timeout(Duration::from_secs(10), async {
        while engine.get(key).unwrap().unwrap().state != wanted {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await;

    assert!(
        reached.is_ok(),
        "{key} should be {wanted:?}, not {:?}",
        engine.get(key).unwrap().unwrap().state
    );
}

const NO_WIFI: DownloadState = DownloadState::Waiting {
    reason: WaitReason::NoWifi,
};
const LOW_DATA: DownloadState = DownloadState::Waiting {
    reason: WaitReason::LowData,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_waits_for_wifi_until_mobile_data_is_allowed() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let engine = open_engine(folder.path());

    engine.set_traffic(Traffic::Metered);
    engine.enqueue(server.episode("film")).unwrap();
    reaches(&engine, "film", NO_WIFI).await;

    assert_eq!(engine.mobile_data(), MobileData::Unasked);
    assert_eq!(server.requests(), 0);

    engine.set_mobile_data(MobileData::Allowed).unwrap();
    reaches(&engine, "film", DownloadState::Completed).await;

    assert_eq!(server.requests(), 1);

    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leaving_wifi_stops_a_running_download_and_wifi_finishes_it() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let engine = open_engine(folder.path());

    engine.set_mobile_data(MobileData::OnlyWifi).unwrap();
    engine.enqueue(server.episode("film")).unwrap();
    reaches(&engine, "film", DownloadState::Running).await;
    sleep(Duration::from_millis(200)).await;
    engine.set_traffic(Traffic::Metered);
    reaches(&engine, "film", NO_WIFI).await;

    let stopped = engine.get("film").unwrap().unwrap().progress;

    sleep(Duration::from_millis(300)).await;

    let later = engine.get("film").unwrap().unwrap();

    assert_eq!(later.state, NO_WIFI);
    assert_eq!(later.progress.speed_bytes_per_sec, 0);
    assert!(later.progress.downloaded_bytes < (PIECE * PIECES) as u64);
    assert!(later.progress.downloaded_bytes >= stopped.downloaded_bytes);

    engine.set_traffic(Traffic::Free);
    reaches(&engine, "film", DownloadState::Completed).await;
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn automatic_downloads_wait_even_when_mobile_data_is_allowed() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let engine = open_engine(folder.path());

    engine.set_mobile_data(MobileData::Allowed).unwrap();
    engine.set_traffic(Traffic::LowData);

    let outcome = engine.enqueue(server.episode("episode")).unwrap();

    assert!(matches!(outcome, EnqueueOutcome::Enqueued(_)));

    engine.mark_new_as_automatic(&outcome).unwrap();
    engine.enqueue(server.episode("chosen")).unwrap();
    reaches(&engine, "episode", LOW_DATA).await;
    reaches(&engine, "chosen", DownloadState::Completed).await;

    engine.set_traffic(Traffic::Metered);
    reaches(&engine, "episode", NO_WIFI).await;

    engine.set_traffic(Traffic::Free);
    reaches(&engine, "episode", DownloadState::Completed).await;
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_answer_and_the_automatic_marks_survive_a_restart() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let engine = open_engine(folder.path());

    engine.set_traffic(Traffic::Metered);
    engine.set_mobile_data(MobileData::Allowed).unwrap();

    let outcome = engine.enqueue(server.episode("episode")).unwrap();

    engine.mark_new_as_automatic(&outcome).unwrap();
    engine.shutdown().await;
    drop(engine);

    let again = open_engine(folder.path());

    again.set_traffic(Traffic::Metered);

    assert_eq!(again.mobile_data(), MobileData::Allowed);
    assert!(again.is_automatic("episode"));

    reaches(&again, "episode", NO_WIFI).await;
    again.shutdown().await;
}

async fn updates_while_running(engine: &DownloadEngine, server: &SlowServer) -> (usize, Duration) {
    let mut events = engine.subscribe();
    let started = Instant::now();
    let mut updates = 0;

    engine.enqueue(server.episode("film")).unwrap();

    timeout(Duration::from_secs(10), async {
        loop {
            let DownloadEvent::Updated(job) = events.recv().await.unwrap() else {
                continue;
            };

            match job.state {
                DownloadState::Running => updates += 1,
                DownloadState::Completed => break,
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    (updates, started.elapsed())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_calm_pace_tells_less_and_the_newest_number_is_still_there() {
    let folder = tempdir().unwrap();
    let calm_folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let usual = open_engine(folder.path());
    let calm = open_engine(calm_folder.path());

    calm.set_pace(Pace {
        tell: Duration::from_millis(500),
        keep: Duration::from_secs(5),
    });

    let (often, usual_time) = updates_while_running(&usual, &server).await;
    let (seldom, calm_time) = updates_while_running(&calm, &server).await;

    assert!(often >= 8, "{often} updates in {usual_time:?}");
    assert!(seldom <= 5, "{seldom} updates in {calm_time:?}");
    assert_eq!(
        calm.get("film")
            .unwrap()
            .unwrap()
            .progress
            .downloaded_bytes,
        (PIECE * PIECES) as u64
    );

    usual.shutdown().await;
    calm.shutdown().await;
}
