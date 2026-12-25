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
    Coverage, DownloadEngine, DownloadErrorClass, DownloadEvent, DownloadItemMetadata,
    DownloadMediaKind, DownloadState, EngineSettings, EnqueueOutcome, EnqueueRequest,
    HttpFilePayload, HttpSource, MobileData, Pace, Payload, SourceAuth, SourceKind, Traffic,
    WaitReason,
};
use akaru_net::AddressPolicy;
use akaru_store::Store;
use akaru_types::ProfileId;
use axum::{Router, body::Body, routing::get};
use futures_util::stream;
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Instant, sleep, timeout},
};

const PIECE: usize = 16 * 1024;
const PIECES: usize = 60;
const BETWEEN_PIECES: Duration = Duration::from_millis(20);
const KILOBYTE: usize = 1024;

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
        episode_from(self.address, name)
    }
}

fn episode_from(address: SocketAddr, name: &str) -> EnqueueRequest {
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
                url: format!("http://{address}/{name}"),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            },
            format!("{name}.mkv"),
        )),
        attachments: Vec::new(),
    }
}

#[derive(Clone, Copy)]
struct Line {
    tries_in_the_dark: usize,
    bytes_a_try: usize,
    film: usize,
    resumes: bool,
}

struct Tunnel {
    address: SocketAddr,
    tries: Arc<AtomicUsize>,
}

impl Tunnel {
    async fn start(line: Line) -> Self {
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&tries);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let (caller, _) = listener.accept().await.unwrap();

                if counted.fetch_add(1, Ordering::SeqCst) >= line.tries_in_the_dark {
                    hand_out(caller, line).await;
                }
            }
        });

        Self { address, tries }
    }

    fn tries(&self) -> usize {
        self.tries.load(Ordering::SeqCst)
    }
}

async fn hand_out(mut caller: TcpStream, line: Line) {
    let mut asked = Vec::new();

    while !asked.ends_with(b"\r\n\r\n") {
        asked.push(caller.read_u8().await.unwrap());
    }

    let asked = String::from_utf8(asked).unwrap().to_lowercase();
    let begin = asked
        .lines()
        .filter(|_| line.resumes)
        .find_map(|header| header.strip_prefix("range: bytes=")?.strip_suffix('-'))
        .map_or(0, |begin| begin.parse().unwrap());

    let whole = line.film;
    let left = whole - begin;
    let last = whole - 1;
    let answer = if begin == 0 {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {left}\r\nConnection: close\r\n\r\n")
    } else {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {left}\r\nContent-Range: bytes \
             {begin}-{last}/{whole}\r\nConnection: close\r\n\r\n"
        )
    };

    caller.write_all(answer.as_bytes()).await.unwrap();
    caller
        .write_all(&vec![7_u8; left.min(line.bytes_a_try)])
        .await
        .unwrap();
    caller.shutdown().await.unwrap();
}

fn hasty_engine(folder: &Path) -> DownloadEngine {
    let engine = open_engine(folder);

    engine
        .update_settings(EngineSettings {
            max_retries: 1,
            base_retry_delay_ms: 1,
            max_retry_delay_ms: 5,
            ..EngineSettings::default()
        })
        .unwrap();

    engine
}

async fn gives_up(engine: &DownloadEngine, key: &str) -> DownloadErrorClass {
    timeout(Duration::from_secs(10), async {
        loop {
            if let DownloadState::Failed {
                error,
                next_retry_at: None,
                ..
            } = engine.get(key).unwrap().unwrap().state
            {
                return error;
            }

            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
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

fn open_engine_of_a_phone(folder: &Path) -> DownloadEngine {
    DownloadEngine::open_until_traffic_is_known(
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
const OFFLINE: DownloadState = DownloadState::Waiting {
    reason: WaitReason::Offline,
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_starts_before_a_phone_knows_its_line() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let earlier = open_engine(folder.path());

    earlier.set_traffic(Traffic::Metered);
    earlier.enqueue(server.episode("film")).unwrap();
    reaches(&earlier, "film", NO_WIFI).await;
    earlier.shutdown().await;
    drop(earlier);

    let phone = open_engine_of_a_phone(folder.path());

    sleep(Duration::from_millis(400)).await;

    assert_eq!(server.requests(), 0);

    phone.set_traffic(Traffic::Free);
    reaches(&phone, "film", DownloadState::Completed).await;

    assert_eq!(server.requests(), 1);

    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_somebody_downloads_again_by_hand_is_no_longer_automatic() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let engine = open_engine(folder.path());

    engine.set_mobile_data(MobileData::Allowed).unwrap();
    engine.set_traffic(Traffic::Metered);

    let outcome = engine.enqueue(server.episode("episode")).unwrap();

    engine.mark_new_as_automatic(&outcome).unwrap();
    reaches(&engine, "episode", NO_WIFI).await;

    engine.cancel("episode").unwrap();
    engine.enqueue(server.episode("episode")).unwrap();

    assert!(!engine.is_automatic("episode"));

    reaches(&engine, "episode", DownloadState::Completed).await;
    engine.shutdown().await;
    drop(engine);

    let again = open_engine(folder.path());

    assert!(!again.is_automatic("episode"));

    again.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_that_is_tried_again_waits_for_wifi_like_any_other() {
    let folder = tempdir().unwrap();
    let server = Tunnel::start(Line {
        tries_in_the_dark: usize::MAX,
        bytes_a_try: KILOBYTE,
        film: KILOBYTE,
        resumes: true,
    })
    .await;
    let phone = hasty_engine(folder.path());

    phone.set_coverage(Coverage::Patchy);
    phone.enqueue(episode_from(server.address, "film")).unwrap();

    timeout(Duration::from_secs(10), async {
        while server.tries() < 3 {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    phone.set_traffic(Traffic::Metered);
    reaches(&phone, "film", NO_WIFI).await;

    let tried = server.tries();

    sleep(Duration::from_millis(200)).await;

    assert_eq!(server.tries(), tried);
    assert_eq!(phone.get("film").unwrap().unwrap().state, NO_WIFI);

    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_without_any_network_uses_up_no_tries_and_goes_on_by_itself() {
    let folder = tempdir().unwrap();
    let server = SlowServer::start().await;
    let phone = hasty_engine(folder.path());

    phone.enqueue(server.episode("begun")).unwrap();
    reaches(&phone, "begun", DownloadState::Running).await;
    phone.set_traffic(Traffic::CutOff);
    phone.enqueue(server.episode("chosen later")).unwrap();
    reaches(&phone, "begun", OFFLINE).await;
    reaches(&phone, "chosen later", OFFLINE).await;

    let asked = server.requests();

    sleep(Duration::from_millis(300)).await;

    assert_eq!(server.requests(), asked);
    assert_eq!(phone.get("begun").unwrap().unwrap().state, OFFLINE);

    phone.set_traffic(Traffic::Metered);
    reaches(&phone, "begun", NO_WIFI).await;
    phone.set_traffic(Traffic::Free);
    reaches(&phone, "begun", DownloadState::Completed).await;
    reaches(&phone, "chosen later", DownloadState::Completed).await;

    phone.shutdown().await;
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
        calm.get("film").unwrap().unwrap().progress.downloaded_bytes,
        (PIECE * PIECES) as u64
    );

    usual.shutdown().await;
    calm.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_waits_until_the_tunnel_ends_and_a_desktop_does_not() {
    let through_a_tunnel = Line {
        tries_in_the_dark: 8,
        bytes_a_try: KILOBYTE,
        film: KILOBYTE,
        resumes: true,
    };
    let desktop_folder = tempdir().unwrap();
    let phone_folder = tempdir().unwrap();
    let for_the_desktop = Tunnel::start(through_a_tunnel).await;
    let for_the_phone = Tunnel::start(through_a_tunnel).await;
    let desktop = hasty_engine(desktop_folder.path());
    let phone = hasty_engine(phone_folder.path());

    phone.set_coverage(Coverage::Patchy);
    desktop
        .enqueue(episode_from(for_the_desktop.address, "film"))
        .unwrap();
    phone
        .enqueue(episode_from(for_the_phone.address, "film"))
        .unwrap();

    assert!(gives_up(&desktop, "film").await.is_out_of_reach());
    assert_eq!(for_the_desktop.tries(), 2);

    reaches(&phone, "film", DownloadState::Completed).await;

    assert_eq!(for_the_phone.tries(), 9);

    desktop.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_that_loses_its_line_again_and_again_still_gets_the_whole_film() {
    let folder = tempdir().unwrap();
    let server = Tunnel::start(Line {
        tries_in_the_dark: 0,
        bytes_a_try: KILOBYTE,
        film: 40 * KILOBYTE,
        resumes: true,
    })
    .await;
    let phone = hasty_engine(folder.path());

    phone.set_coverage(Coverage::Patchy);
    phone.enqueue(episode_from(server.address, "film")).unwrap();

    reaches(&phone, "film", DownloadState::Completed).await;

    assert_eq!(server.tries(), 40);
    assert_eq!(
        phone
            .get("film")
            .unwrap()
            .unwrap()
            .progress
            .downloaded_bytes,
        40 * KILOBYTE as u64
    );

    phone.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_film_that_begins_anew_each_time_is_not_loaded_again_and_again() {
    let folder = tempdir().unwrap();
    let server = Tunnel::start(Line {
        tries_in_the_dark: 0,
        bytes_a_try: 3 * 1024 * KILOBYTE,
        film: 5 * 1024 * KILOBYTE,
        resumes: false,
    })
    .await;
    let phone = hasty_engine(folder.path());

    phone.set_coverage(Coverage::Patchy);
    phone.enqueue(episode_from(server.address, "film")).unwrap();

    assert!(gives_up(&phone, "film").await.is_out_of_reach());
    assert_eq!(server.tries(), 2);

    phone.shutdown().await;
}
