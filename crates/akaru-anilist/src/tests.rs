use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use akaru_store::Store;
use akaru_types::{AniListId, EpisodeRef, MediaDuration, ProfileId, SpecialCode, Timestamp};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::{Instant, advance},
};

use crate::{
    AdvancedScore, AiringFilter, AniList, AuthConfig, AuthError, AuthState, Availability, Conflict,
    EntryPatch, Error, LOOPBACK_PATH, LOOPBACK_PORT, LOOPBACK_URL, ListDate, ListEntry, ListKey,
    ListScope, ListStatus, MediaKind, NetworkEvent, OperationOutcome, Page, PlaybackOutcome,
    PlaybackSample, PlaybackSession, ProgressDecision, ProgressTarget, RefreshReason, RequestError,
    RewatchMode, ScoreFormat, SignInReason, WatchThreshold, net::Transport, unwatched,
};

const VIEWER: &str = include_str!("../tests/fixtures/viewer.json");
const ANIME: &str = include_str!("../tests/fixtures/public-anime.json");
const MANGA: &str = include_str!("../tests/fixtures/public-manga.json");
const BATCH: &str = include_str!("../tests/fixtures/public-batch.json");
const BATCH_MISSING: &str = include_str!("../tests/fixtures/public-batch-missing.json");
const COLLECTION: &str = include_str!("../tests/fixtures/collection.json");
const MANGA_COLLECTION: &str = include_str!("../tests/fixtures/manga-collection.json");
const AIRING: &str = include_str!("../tests/fixtures/airing.json");
const PROBE: &str = r#"{"data":{"GenreCollection":["Action"],"MediaTagCollection":[]}}"#;

struct Reply {
    status: u16,
    body: String,
    headers: Vec<(&'static str, &'static str)>,
}

impl Reply {
    fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            headers: Vec::new(),
        }
    }

    fn ok(body: impl Into<String>) -> Self {
        Self::new(200, body)
    }

    fn with_header(mut self, key: &'static str, value: &'static str) -> Self {
        self.headers.push((key, value));

        self
    }
}

struct Server {
    endpoint: String,
    requests: Arc<Mutex<Vec<Value>>>,
    answered: Arc<AtomicUsize>,
    job: JoinHandle<()>,
}

impl Server {
    async fn start(replies: impl IntoIterator<Item = Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let mut replies: VecDeque<_> = replies.into_iter().collect();
        let captured = requests.clone();
        let answered = Arc::new(AtomicUsize::new(0));
        let answered_by_server = answered.clone();

        let job = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();

                if let Some(reply) = replies.pop_front() {
                    respond(stream, reply, &captured).await;
                    answered_by_server.fetch_add(1, Ordering::SeqCst);
                } else {
                    respond(
                        stream,
                        Reply::new(500, "unexpected fixture request"),
                        &captured,
                    )
                    .await;
                }
            }
        });

        Self {
            endpoint,
            requests,
            answered,
            job,
        }
    }

    fn client(&self) -> AniList {
        self.open(
            Arc::new(Store::in_memory().unwrap()),
            Arc::new(MemorySecretStore::default()),
            Transport::loopback(self.endpoint.clone()),
            "test",
        )
    }

    fn open(
        &self,
        store: Arc<Store>,
        secrets: Arc<dyn SecretStore>,
        transport: Transport,
        profile: &str,
    ) -> AniList {
        AniList::with_transport(ProfileId::new(profile), store, secrets, transport).unwrap()
    }

    fn operations(&self) -> Vec<String> {
        self.requests
            .lock()
            .iter()
            .map(|request| {
                request["operationName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.job.abort();
    }
}

async fn respond(stream: TcpStream, reply: Reply, requests: &Mutex<Vec<Value>>) {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    let mut length = 0;

    stream.read_line(&mut line).await.unwrap();

    assert!(line.starts_with("POST "));

    loop {
        line.clear();
        stream.read_line(&mut line).await.unwrap();

        if line == "\r\n" || line.is_empty() {
            break;
        }

        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().unwrap();
        }
    }

    let mut body = vec![0; length];

    stream.read_exact(&mut body).await.unwrap();
    requests.lock().push(serde_json::from_slice(&body).unwrap());

    let mut headers = format!(
        "HTTP/1.1 {} Fixture\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reply.body.len()
    );

    for (name, value) in reply.headers {
        headers.push_str(&format!("{name}: {value}\r\n"));
    }

    headers.push_str("\r\n");
    stream.write_all(headers.as_bytes()).await.unwrap();
    stream.write_all(reply.body.as_bytes()).await.unwrap();
    stream.shutdown().await.unwrap();
}

fn id(value: u32) -> AniListId {
    AniListId::new(value)
}

fn secs(value: i64) -> Timestamp {
    Timestamp::from_unix_millis(value * 1000)
}

fn synthetic_pin(expiry: Timestamp) -> String {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let claims = URL_SAFE_NO_PAD.encode(json!({ "exp": expiry.unix_millis() / 1000 }).to_string());
    let signature = URL_SAFE_NO_PAD.encode(b"fixture-signature");

    format!("{header}.{claims}.{signature}")
}

async fn signed_in(client: &AniList) {
    let expiry = Timestamp::from_unix_millis(Timestamp::now().unix_millis() + 3_600_000);

    client
        .sign_in_with_pin(&synthetic_pin(expiry))
        .await
        .unwrap();
}

fn entry_payload(progress: u32, updated: Option<i32>) -> Value {
    json!({
        "id": 101, "mediaId": 1, "userId": 41, "status": "CURRENT",
        "progress": progress, "updatedAt": updated, "createdAt": 1,
        "score": null, "progressVolumes": null, "repeat": null, "priority": null, "private": null,
        "notes": null, "hiddenFromStatusLists": null, "customLists": null, "advancedScores": null,
        "startedAt": null, "completedAt": null, "media": null
    })
}

fn remote(progress: u32, updated: i32) -> Reply {
    Reply::ok(json!({"data":{"MediaList": entry_payload(progress, Some(updated))}}).to_string())
}

fn saved(progress: u32, updated: i32) -> Reply {
    Reply::ok(
        json!({"data":{"SaveMediaListEntry": entry_payload(progress, Some(updated))}}).to_string(),
    )
}

fn absent() -> Reply {
    Reply::new(
        404,
        r#"{"errors":[{"message":"Not Found.","status":404}],"data":{"MediaList":null}}"#,
    )
}

fn staged_progress(client: &AniList, progress: u32, occurred_at: i64) -> crate::OperationId {
    client
        .stage_edit(
            ListScope::Account,
            ListKey::anime(id(1)),
            EntryPatch {
                progress: Some(progress),
                ..EntryPatch::default()
            },
            secs(occurred_at),
        )
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn implicit_grant_binds_callback_state_and_validates_viewer() {
    let server = Server::start([Reply::ok(VIEWER)]).await;
    let client = server.client();

    assert!(matches!(
        AuthConfig::default().implicit_grant(),
        Err(AuthError::ClientIdMissing)
    ));

    let config = AuthConfig {
        client_id: "42".to_owned(),
        pin_client_id: Some("63".to_owned()),
    };
    let pin = config.pin_url().unwrap();
    let params = pin
        .query_pairs()
        .collect::<std::collections::BTreeMap<_, _>>();

    assert_eq!(params["client_id"], "63");
    assert_eq!(params.len(), 2);
    assert_eq!(params["response_type"], "token");

    let grant = config.implicit_grant().unwrap();
    let params = grant
        .url()
        .query_pairs()
        .collect::<std::collections::BTreeMap<_, _>>();
    let state = params["state"].as_ref();
    let loopback = url::Url::parse(LOOPBACK_URL).unwrap();

    assert_eq!(params["client_id"], "42");
    assert_eq!(params["response_type"], "token");
    assert_eq!(params.len(), 3);
    assert_eq!(loopback.port(), Some(LOOPBACK_PORT));
    assert_eq!(loopback.path(), LOOPBACK_PATH);

    let forged = client
        .finish_implicit(&grant, &format!("{LOOPBACK_URL}#state=incorrect"))
        .await
        .unwrap_err();
    let elsewhere = client
        .finish_implicit(&grant, &format!("http://127.0.0.1:1/anilist#state={state}"))
        .await
        .unwrap_err();

    assert!(matches!(forged, AuthError::StateMismatch));
    assert!(matches!(elsewhere, AuthError::CallbackMismatch));
    assert!(forged.is_foreign_callback() && elsewhere.is_foreign_callback());

    let expiry = Timestamp::from_unix_millis(Timestamp::now().unix_millis() + 3_600_000);
    let pin = synthetic_pin(expiry);
    let callback =
        format!("{LOOPBACK_URL}#access_token={pin}&state={state}&expires_in=300&token_type=Bearer");
    let viewer = client.finish_implicit(&grant, &callback).await.unwrap();

    assert_eq!(viewer.id(), 41);
    assert!(
        matches!(client.auth_state(), AuthState::SignedIn { account, expires_at } if account.score_format == ScoreFormat::Point10Decimal && expires_at < expiry)
    );
    assert_eq!(server.operations(), ["GetViewer"]);
}

#[tokio::test]
async fn pin_persists_and_a_graphql_revocation_preserves_account_state() {
    let server = Server::start([
        Reply::ok(VIEWER),
        Reply::new(
            400,
            r#"{"errors":[{"status":400,"message":"Invalid token"}],"data":{"Viewer":null}}"#,
        ),
    ])
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::default());
    let transport = Transport::loopback(server.endpoint.clone());

    let open = || server.open(store.clone(), secrets.clone(), transport.clone(), "profile");

    let client = open();

    signed_in(&client).await;
    drop(client);

    let client = open();

    assert!(matches!(client.auth_state(), AuthState::SignedIn { .. }));
    assert!(matches!(
        client.viewer().await,
        Err(Error::Request(RequestError::Unauthorized))
    ));

    drop(client);

    let client = open();

    assert!(matches!(
        client.auth_state(),
        AuthState::NeedsSignIn {
            reason: SignInReason::Revoked,
            ..
        }
    ));
    assert!(matches!(
        client.viewer().await,
        Err(Error::NeedsSignIn {
            reason: SignInReason::Revoked
        })
    ));
    assert!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .is_ok()
    );

    client.sign_out().await.unwrap();

    assert_eq!(client.auth_state(), AuthState::Local);
    assert_eq!(server.operations(), ["GetViewer", "GetViewer"]);
}

#[tokio::test]
async fn expired_pin_and_stored_expiry_need_no_network() {
    let server = Server::start([]).await;
    let store = Arc::new(Store::in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::default());
    let token = synthetic_pin(secs(100));

    secrets.set(&SecretId::new("anilist/expired").unwrap(), &SecretValue::new(json!({
        "account": {"user_id": 41, "name": "fixture-profile", "score_format": "POINT_100"},
        "token": token,
        "expires_at": secs(100).unix_millis(),
        "reason": null
    }).to_string().into_bytes())).unwrap();

    let client = server.open(
        store,
        secrets,
        Transport::loopback(server.endpoint.clone()),
        "expired",
    );

    assert!(matches!(
        client.sign_in_with_pin(&token).await,
        Err(AuthError::TokenExpired)
    ));
    assert!(matches!(
        client.auth_state(),
        AuthState::NeedsSignIn {
            reason: SignInReason::Expired,
            ..
        }
    ));
    assert!(server.operations().is_empty());
}

#[tokio::test]
async fn public_fixtures_use_checked_anime_manga_and_batch_selections() {
    let server = Server::start([Reply::ok(ANIME), Reply::ok(MANGA), Reply::ok(BATCH)]).await;
    let client = server.client();

    let anime = client
        .base_media(id(1), MediaKind::Anime)
        .await
        .unwrap()
        .unwrap();
    let manga = client
        .base_media(id(87395), MediaKind::Manga)
        .await
        .unwrap()
        .unwrap();
    let batch = client
        .batch_media(&[id(1), id(30)], MediaKind::Anime)
        .await
        .unwrap();

    assert_eq!(anime.episodes, Some(26));
    assert_eq!(manga.kind, Some(MediaKind::Manga));
    assert_eq!(batch[0].as_ref().unwrap().id(), id(1));
    assert_eq!(batch[1].as_ref().unwrap().id(), id(30));

    let requests = server.requests.lock();

    assert_eq!(requests[0]["operationName"], "BaseAnimeById");
    assert_eq!(requests[1]["operationName"], "BaseMangaById");

    let query = requests[2]["query"].as_str().unwrap();

    assert!(query.contains("media_0: Media(id: 1, type: ANIME)"));
    assert!(query.contains("media_1: Media(id: 30, type: ANIME)"));
}

#[tokio::test]
async fn list_card_query_fetches_metadata_by_ids_without_changing_list_records() {
    let server = Server::start([Reply::ok(r#"{"data":{"Page":{"media":[
        {"id":1,"coverImage":null,"bannerImage":null,"format":"TV","status":"FINISHED","genres":["Action"],
        "tags":[{"name":"Space","isGeneralSpoiler":false,"isMediaSpoiler":false}],
        "season":"SPRING","seasonYear":1998,"startDate":{"year":1998,"month":4,"day":3},"isAdult":false}
    ]}}}"#)]).await;
    let client = server.client();
    let cards = client
        .list_card_media(&[id(1)], MediaKind::Anime)
        .await
        .unwrap();
    assert_eq!(cards[0].season_year, Some(1998));
    assert_eq!(cards[0].tags[0].name, "Space");
    let requests = server.requests.lock();
    assert_eq!(requests[0]["variables"]["ids"], serde_json::json!([1]));
    assert_eq!(requests[0]["variables"]["kind"], "ANIME");
}

#[tokio::test]
async fn missing_alias_does_not_hide_valid_batch_members() {
    let batch: Value = serde_json::from_str(BATCH).unwrap();
    let first = Reply::ok(json!({"data": {"media_0": batch["data"]["media_0"]}}).to_string());
    let last = Reply::ok(json!({"data": {"media_0": batch["data"]["media_1"]}}).to_string());

    let server = Server::start([
        Reply::new(404, BATCH_MISSING),
        first,
        Reply::new(404, BATCH_MISSING),
        Reply::new(404, BATCH_MISSING),
        last,
    ])
    .await;
    let client = server.client();

    let result = client
        .batch_media(&[id(1), id(i32::MAX as u32), id(30)], MediaKind::Anime)
        .await
        .unwrap();
    let ids: Vec<_> = result
        .into_iter()
        .map(|media| media.map(|media| media.id()))
        .collect();

    assert_eq!(ids, [Some(id(1)), None, Some(id(30))]);
    assert_eq!(server.answered.load(Ordering::SeqCst), 5);
}

#[tokio::test]
async fn airing_calendar_uses_typed_filters_and_skips_empty_lists() {
    let server = Server::start([Reply::ok(AIRING)]).await;
    let client = server.client();

    let empty = client
        .airing(
            AiringFilter {
                media_ids: Some(vec![]),
                ..AiringFilter::default()
            },
            Page::default(),
        )
        .await
        .unwrap();

    assert!(empty.airing_schedules.is_empty());
    assert!(server.operations().is_empty());

    let filter = AiringFilter {
        media_ids: Some(vec![id(1)]),
        after: Some(secs(1_000)),
        newest_first: true,
        ..AiringFilter::default()
    };
    let page = client.airing(filter, Page::default()).await.unwrap();

    assert_eq!(page.airing_schedules[0].media_id(), id(1));
    assert_eq!(page.airing_schedules[0].airing_time(), secs(1_600_000_000));

    let requests = server.requests.lock();

    assert_eq!(requests[0]["operationName"], "ListRecentAnime");
    assert_eq!(requests[0]["variables"]["mediaIds"], json!([1]));
    assert_eq!(requests[0]["variables"]["sort"], json!(["TIME_DESC"]));
}

#[tokio::test(start_paused = true)]
async fn remaining_zero_blocks_every_client_and_uses_server_clock() {
    let server = Server::start([
        Reply::ok(PROBE)
            .with_header("Date", "Tue, 14 Nov 2023 22:13:20 GMT")
            .with_header("X-RateLimit-Remaining", "0")
            .with_header("X-RateLimit-Reset", "1700000003"),
        Reply::ok(PROBE),
    ])
    .await;
    let transport = Transport::loopback(server.endpoint.clone());
    let store = Arc::new(Store::in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::default());

    let first = server.open(store.clone(), secrets.clone(), transport.clone(), "first");
    let second = server.open(store, secrets, transport, "second");
    let mut events = first.network_events();

    first.facets().await.unwrap();

    let NetworkEvent::RateLimited { until } = events.try_recv().unwrap() else {
        panic!("expected rate-limit event")
    };

    assert_eq!(until, second.rate_limit_until().unwrap());
    assert!(until - Instant::now() > Duration::from_secs(2));
    assert!(until - Instant::now() <= Duration::from_secs(3));

    let fetch = tokio::spawn(async move { second.facets().await });

    tokio::task::yield_now().await;

    advance(Duration::from_secs(2)).await;

    assert!(!fetch.is_finished());
    assert_eq!(server.requests.lock().len(), 1);

    advance(Duration::from_secs(1)).await;
    fetch.await.unwrap().unwrap();

    assert!(events.try_recv().is_err());
    assert_eq!(server.requests.lock().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn too_many_requests_prefers_retry_after_http_date() {
    let server = Server::start([
        Reply::new(429, "{}")
            .with_header("Date", "Tue, 14 Nov 2023 22:13:20 GMT")
            .with_header("Retry-After", "Tue, 14 Nov 2023 22:13:27 GMT")
            .with_header("X-RateLimit-Reset", "1700000002"),
        Reply::ok(PROBE),
    ])
    .await;
    let client = server.client();

    let error = client.facets().await.unwrap_err();
    let Error::Request(RequestError::RateLimited { until }) = error else {
        panic!("{error:?}")
    };
    let remaining = until - Instant::now();

    assert!(remaining <= Duration::from_secs(7));
    assert!(remaining > Duration::from_secs(6));

    client.facets().await.unwrap();

    assert!(Instant::now() >= until);
    assert!(client.rate_limit_until().is_none());
}

#[tokio::test(start_paused = true)]
async fn discover_rate_limits_are_shared_with_profile_requests() {
    let server = Server::start([
        Reply::new(429, "{}").with_header("Retry-After", "3"),
        Reply::ok(PROBE),
    ])
    .await;
    let transport = Transport::loopback(server.endpoint.clone());
    let reader = server.open(
        Arc::new(Store::in_memory().unwrap()),
        Arc::new(MemorySecretStore::default()),
        transport.clone(),
        "reader",
    );
    let mut events = reader.network_events();
    let result = transport
        .discover(br#"{"query":"{ Viewer { id } }"}"#.to_vec())
        .await;
    let Err(RequestError::RateLimited { until }) = result else {
        panic!("Discover should return the shared cooldown");
    };
    assert_eq!(
        events.try_recv().unwrap(),
        NetworkEvent::RateLimited { until }
    );
    let second = tokio::spawn(async move { reader.facets().await });
    advance(Duration::from_secs(2)).await;
    assert!(!second.is_finished());
    assert_eq!(server.requests.lock().len(), 1);
    second.await.unwrap().unwrap();
    assert!(Instant::now() >= until);
    assert_eq!(server.requests.lock().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn graphql_429_without_retry_headers_uses_a_one_minute_cooldown() {
    let server = Server::start([
        Reply::ok(r#"{"data":null,"errors":[{"message":"Too Many Requests.","extensions":{"status":429}}]}"#),
        Reply::ok(PROBE),
    ]).await;
    let client = server.client();
    let mut events = client.network_events();
    let now = Instant::now();
    let Error::Request(RequestError::RateLimited { until }) = client.facets().await.unwrap_err()
    else {
        panic!("expected rate limit from the GraphQL envelope");
    };
    assert_eq!(
        events.try_recv().unwrap(),
        NetworkEvent::RateLimited { until }
    );
    assert!(until - now >= Duration::from_secs(60));

    let fetch = tokio::spawn(async move { client.facets().await });
    advance(Duration::from_secs(59)).await;
    assert!(!fetch.is_finished());
    assert_eq!(server.requests.lock().len(), 1);
    fetch.await.unwrap().unwrap();
    assert!(Instant::now() >= until);
    assert_eq!(server.requests.lock().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn four_failures_enter_outage_and_failed_probes_keep_ten_second_cadence() {
    let retries = (0..5)
        .map(|_| Reply::new(503, "{}"))
        .chain([Reply::ok(PROBE)]);
    let server = Server::start(retries).await;
    let client = server.client();
    let mut events = client.network_events();

    for _ in 0..4 {
        assert!(matches!(
            client.facets().await,
            Err(Error::Request(RequestError::Http { status: 503 }))
        ));
    }

    let Availability::Unavailable { probe_at } = client.availability() else {
        panic!("expected outage")
    };

    assert_eq!(
        events.try_recv().unwrap(),
        NetworkEvent::Unavailable { probe_at }
    );
    assert!(matches!(
        client.facets().await,
        Err(Error::Request(RequestError::Unavailable { .. }))
    ));
    assert_eq!(server.requests.lock().len(), 4);
    assert!(!client.maintain().await.unwrap().recovered);

    advance(probe_at - Instant::now()).await;

    let first = client.maintain().await.unwrap();

    assert!(matches!(
        first.probe_error,
        Some(RequestError::Http { status: 503 })
    ));
    assert!(!client.maintain().await.unwrap().recovered);

    advance(Duration::from_secs(9)).await;

    assert!(!client.maintain().await.unwrap().recovered);
    assert_eq!(server.requests.lock().len(), 5);

    advance(Duration::from_secs(1)).await;

    assert!(client.maintain().await.unwrap().recovered);
    assert_eq!(client.availability(), Availability::Available);
    assert_eq!(events.try_recv().unwrap(), NetworkEvent::Available);
    assert_eq!(
        server.operations(),
        ["Facets", "Facets", "Facets", "Facets", "Probe", "Probe"]
    );
}

#[tokio::test(start_paused = true)]
async fn replay_backoff_doubles_caps_and_keeps_operations_pending() {
    let replies = [Reply::ok(VIEWER)]
        .into_iter()
        .chain((0..7).map(|_| Reply::new(503, "{}")))
        .chain([remote(5, 10), saved(6, 40)]);
    let server = Server::start(replies).await;
    let client = server.client();

    signed_in(&client).await;
    staged_progress(&client, 6, 20);

    for seconds in [15, 30, 60, 120, 240, 300, 300] {
        let report = client.maintain().await.unwrap().replay;
        let retry_at = report.retry_at.unwrap();
        let scheduled = retry_at - Instant::now();

        assert!(report.more_pending);
        assert!(matches!(
            report.blocked_by,
            Some(Error::Request(RequestError::Http { status: 503 }))
        ));
        assert_eq!(scheduled, Duration::from_secs(seconds));
        assert_eq!(
            client.maintain().await.unwrap().replay.retry_at,
            Some(retry_at)
        );

        advance(scheduled).await;
    }

    let report = client.maintain().await.unwrap().replay;

    assert!(!report.more_pending);
    assert!(matches!(
        report.operations.as_slice(),
        [OperationOutcome::Applied { .. }]
    ));
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        6
    );
}

#[tokio::test(start_paused = true)]
async fn collection_refresh_persists_both_kinds_and_deduplicates_groups() {
    let mut first: Value = serde_json::from_str(COLLECTION).unwrap();

    first["data"]["MediaListCollection"]["hasNextChunk"] = Value::Bool(true);
    first["data"]["MediaListCollection"]["lists"]
        .as_array_mut()
        .unwrap()
        .pop();

    let mut second: Value = serde_json::from_str(COLLECTION).unwrap();

    second["data"]["MediaListCollection"]["lists"]
        .as_array_mut()
        .unwrap()
        .remove(0);

    let server = Server::start([
        Reply::ok(VIEWER),
        Reply::ok(first.to_string()),
        Reply::ok(second.to_string()),
        Reply::ok(MANGA_COLLECTION),
    ])
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::default());
    let transport = Transport::loopback(server.endpoint.clone());

    let open = || server.open(store.clone(), secrets.clone(), transport.clone(), "profile");

    let client = open();

    signed_in(&client).await;

    let (anime, relations) = client
        .refresh_with_relations(MediaKind::Anime)
        .await
        .unwrap();
    let manga = client
        .refresh_if_due(MediaKind::Manga, RefreshReason::Launch)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(anime.entries.len(), 1);
    assert_eq!(relations[0].key, ListKey::anime(id(1)));
    assert_eq!(anime.entries[0].custom_lists, ["Favorites", "Seasonal"]);
    assert_eq!(anime.entries[0].advanced_scores["Story"], 82.0);
    assert_eq!(anime.entries[0].updated_at, Some(secs(10)));
    assert!(anime.entries[0].private);
    assert!(anime.entries[0].hidden_from_status_lists);
    assert_eq!(anime.entries[0].notes.as_deref(), Some("fixture note"));
    assert_eq!(manga.entries[0].progress, 42);
    assert_eq!(manga.entries[0].progress_volumes, 6);
    assert_eq!(manga.entries[0].key, ListKey::manga(id(87395)));
    assert!(!anime.should_refresh(RefreshReason::Periodic, anime.refreshed_at.unwrap()));

    let ten_minutes =
        Timestamp::from_unix_millis(anime.refreshed_at.unwrap().unix_millis() + 600_000);

    assert!(anime.should_refresh(RefreshReason::Periodic, ten_minutes));
    assert!(anime.should_refresh(RefreshReason::Foreground, anime.refreshed_at.unwrap()));
    assert!(
        client
            .refresh_if_due(MediaKind::Anime, RefreshReason::Periodic)
            .await
            .unwrap()
            .is_none()
    );

    drop(client);

    let client = open();

    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries,
        anime.entries
    );
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Manga)
            .unwrap()
            .entries,
        manga.entries
    );

    let requests = server.requests.lock();

    assert_eq!(requests[1]["operationName"], "AnimeCollectionWithRelations");
    assert_eq!(requests[1]["variables"]["chunk"], 1);
    assert_eq!(requests[2]["variables"]["chunk"], 2);
    assert!(requests[1]["query"].as_str().unwrap().contains("relations"));
    assert!(!requests[3]["query"].as_str().unwrap().contains("relations"));
}

#[tokio::test(start_paused = true)]
async fn replay_orders_by_occurrence_then_sequence_across_reopening() {
    let server = Server::start([
        Reply::ok(VIEWER),
        remote(4, 10),
        saved(5, 100),
        remote(5, 100),
        saved(6, 101),
        remote(6, 101),
        saved(8, 102),
    ])
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let secrets = Arc::new(MemorySecretStore::default());
    let transport = Transport::loopback(server.endpoint.clone());

    let open = || server.open(store.clone(), secrets.clone(), transport.clone(), "profile");

    let client = open();

    signed_in(&client).await;

    let second = staged_progress(&client, 6, 22);
    let first = staged_progress(&client, 5, 21);
    let third = staged_progress(&client, 8, 22);
    let optimistic = client
        .snapshot(ListScope::Account, MediaKind::Anime)
        .unwrap();

    assert_eq!(optimistic.entries[0].progress, 8);
    assert_eq!(optimistic.pending_operations, 3);

    drop(client);

    let client = open();
    let report = client.maintain().await.unwrap().replay;
    let applied: Vec<_> = report
        .operations
        .into_iter()
        .map(|outcome| match outcome {
            OperationOutcome::Applied { id, .. } => id,
            other => panic!("{other:?}"),
        })
        .collect();
    let synced = client
        .snapshot(ListScope::Account, MediaKind::Anime)
        .unwrap();

    assert_eq!(applied, [first, second, third]);
    assert_eq!(synced.pending_operations, 0);
    assert_eq!(synced.entries[0].updated_at, Some(secs(102)));
    assert!(synced.should_refresh(RefreshReason::Mutation, secs(102)));

    let requests = server.requests.lock();

    assert_eq!(requests[2]["variables"]["progress"], 5);
    assert_eq!(requests[4]["variables"]["progress"], 6);
    assert_eq!(requests[6]["variables"]["progress"], 8);
}

#[tokio::test(start_paused = true)]
async fn replay_skips_newer_same_second_and_missing_versions_without_saving() {
    let missing_time =
        Reply::ok(json!({"data":{"MediaList": entry_payload(10, None)}}).to_string());
    let server = Server::start([
        Reply::ok(VIEWER),
        remote(8, 22),
        remote(9, 23),
        missing_time,
    ])
    .await;
    let client = server.client();

    signed_in(&client).await;

    let first = staged_progress(&client, 2, 20);
    let second = client
        .stage_edit(
            ListScope::Account,
            ListKey::anime(id(1)),
            EntryPatch {
                progress: Some(3),
                ..EntryPatch::default()
            },
            Timestamp::from_unix_millis(23_550),
        )
        .unwrap()
        .unwrap();
    let third = staged_progress(&client, 4, 25);
    let report = client.maintain().await.unwrap().replay;
    let conflicts: Vec<_> = report
        .operations
        .into_iter()
        .map(|outcome| match outcome {
            OperationOutcome::Conflict { id, reason, .. } => (id, reason),
            other => panic!("{other:?}"),
        })
        .collect();

    assert_eq!(
        conflicts,
        [
            (first, Conflict::NewerServerEntry),
            (second, Conflict::NewerServerEntry),
            (third, Conflict::MissingServerTimestamp),
        ]
    );
    assert_eq!(
        server.operations(),
        ["GetViewer", "EntryByMedia", "EntryByMedia", "EntryByMedia"]
    );
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        10
    );
}

#[tokio::test(start_paused = true)]
async fn replay_rolls_back_rejections_and_reclamps_progress_against_the_fresh_entry() {
    let server = Server::start([
        Reply::ok(VIEWER),
        remote(8, 10),
        Reply::new(
            400,
            r#"{"errors":[{"message":"Invalid input","status":400}]}"#,
        ),
        remote(8, 10),
    ])
    .await;
    let client = server.client();

    signed_in(&client).await;

    let first = staged_progress(&client, 3, 21);
    let target = ProgressTarget {
        key: ListKey::anime(id(1)),
        number: 5,
        total: Some(10),
    };

    assert!(matches!(
        client
            .record_progress(ListScope::Account, target, secs(22), RewatchMode::Automatic)
            .unwrap(),
        PlaybackOutcome::Recorded { operation: Some(_) }
    ));
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        5
    );

    let report = client.maintain().await.unwrap().replay;

    assert!(
        matches!(report.operations.as_slice(), [OperationOutcome::Rejected { id, .. }, OperationOutcome::Applied { .. }] if *id == first)
    );
    assert_eq!(
        server.operations(),
        [
            "GetViewer",
            "EntryByMedia",
            "UpdateMediaListEntryProgress",
            "EntryByMedia"
        ]
    );
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        8
    );
}

#[tokio::test(start_paused = true)]
async fn local_push_preserves_local_data_and_does_not_replace_account_entries() {
    let server = Server::start([Reply::ok(VIEWER), remote(9, 20)]).await;
    let client = server.client();

    let key = ListKey::anime(id(1));

    client
        .stage_edit(
            ListScope::Local,
            key,
            EntryPatch {
                notes: Some("local data".to_owned()),
                ..EntryPatch::default()
            },
            secs(25),
        )
        .unwrap();
    signed_in(&client).await;

    let staged = client.stage_local_push(MediaKind::Anime).unwrap();

    assert_eq!(staged.len(), 1);
    assert!(
        client
            .stage_local_push(MediaKind::Anime)
            .unwrap()
            .is_empty()
    );

    let report = client.maintain().await.unwrap().replay;

    assert!(matches!(
        report.operations.as_slice(),
        [OperationOutcome::Conflict {
            reason: Conflict::ServerEntryExists,
            ..
        }]
    ));
    assert_eq!(
        client
            .snapshot(ListScope::Local, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .notes
            .as_deref(),
        Some("local data")
    );
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        9
    );
}

#[tokio::test(start_paused = true)]
async fn local_push_uploads_missing_entry_with_advanced_scores_in_viewer_order() {
    let server =
        Server::start([Reply::ok(VIEWER), absent(), Reply::ok(VIEWER), saved(5, 30)]).await;
    let client = server.client();
    let key = ListKey::anime(id(1));

    client
        .stage_edit(
            ListScope::Local,
            key,
            EntryPatch {
                status: Some(ListStatus::Current),
                progress: Some(5),
                advanced_scores: Some(vec![
                    AdvancedScore {
                        category: "Story".to_owned(),
                        score: 82.0,
                    },
                    AdvancedScore {
                        category: "Visuals".to_owned(),
                        score: 67.0,
                    },
                ]),
                ..EntryPatch::default()
            },
            secs(25),
        )
        .unwrap();

    signed_in(&client).await;
    client.stage_local_push(MediaKind::Anime).unwrap();

    let report = client.maintain().await.unwrap().replay;

    assert!(matches!(
        report.operations.as_slice(),
        [OperationOutcome::Applied { .. }]
    ));
    assert_eq!(
        client
            .snapshot(ListScope::Account, MediaKind::Anime)
            .unwrap()
            .entries[0]
            .progress,
        5
    );

    let requests = server.requests.lock();

    assert_eq!(requests[3]["operationName"], "SaveMediaListEntry");
    assert_eq!(
        requests[3]["variables"]["advancedScores"],
        json!([67.0, 82.0])
    );
}

#[tokio::test]
async fn playback_uses_final_stop_sample_and_records_once() {
    let server = Server::start([]).await;
    let client = server.client();
    let target = ProgressTarget::from_episode(
        ListKey::anime(id(1)),
        &EpisodeRef::Main { number: 2 },
        Some(4),
    )
    .unwrap();
    let mut session = PlaybackSession::new(target, WatchThreshold::default());
    let sample = |position| PlaybackSample {
        position: MediaDuration::from_millis(position),
        duration: MediaDuration::from_millis(1000),
    };

    assert_eq!(
        client
            .playback_sample(
                ListScope::Local,
                &mut session,
                sample(799),
                secs(20),
                RewatchMode::Ask
            )
            .unwrap(),
        PlaybackOutcome::WaitingForThreshold
    );
    assert_eq!(
        client
            .playback_stopped(
                ListScope::Local,
                &mut session,
                sample(800),
                secs(21),
                RewatchMode::Ask
            )
            .unwrap(),
        PlaybackOutcome::Recorded { operation: None }
    );
    assert_eq!(
        client
            .playback_stopped(
                ListScope::Local,
                &mut session,
                sample(900),
                secs(22),
                RewatchMode::Ask
            )
            .unwrap(),
        PlaybackOutcome::Unchanged
    );

    let snapshot = client.snapshot(ListScope::Local, MediaKind::Anime).unwrap();
    let entry = &snapshot.entries[0];

    assert_eq!(entry.progress, 2);
    assert_eq!(entry.updated_at, Some(secs(21)));
    assert_eq!(snapshot.pending_operations, 0);
    assert!(server.operations().is_empty());
}

#[test]
fn progress_rules_cover_planning_clamping_completion_and_repeat() {
    let key = ListKey::anime(id(1));
    let now = ListDate::from_utc(secs(1_700_000_000)).unwrap();

    for (status, before, number, expected_status, expected_progress, expected_repeat) in [
        (ListStatus::Planning, 0, 1, ListStatus::Current, 1, 2),
        (ListStatus::Planning, 0, 60, ListStatus::Completed, 12, 2),
        (ListStatus::Current, 5, 7, ListStatus::Current, 7, 2),
        (ListStatus::Repeating, 3, 6, ListStatus::Repeating, 6, 2),
        (ListStatus::Repeating, 3, 12, ListStatus::Completed, 12, 3),
        (ListStatus::Completed, 12, 1, ListStatus::Repeating, 1, 2),
        (ListStatus::Completed, 12, 12, ListStatus::Completed, 12, 3),
    ] {
        let mut existing = ListEntry::new(key);

        existing.status = status;
        existing.progress = before;
        existing.repeat = 2;

        let target = ProgressTarget {
            key,
            number,
            total: Some(12),
        };
        let ProgressDecision::Write(patch) =
            target.watched(Some(&existing), Some(now), RewatchMode::Automatic)
        else {
            panic!("{status:?}")
        };
        let entry = patch.apply(existing);

        assert_eq!(entry.status, expected_status);
        assert_eq!(entry.progress, expected_progress);
        assert_eq!(entry.repeat, expected_repeat);
        assert_eq!(entry.started_at, Some(now));
        assert_eq!(
            entry.completed_at,
            (expected_status == ListStatus::Completed).then_some(now)
        );
    }
}

#[test]
fn progress_requires_rewatch_confirmation_and_unwatch_keeps_entry() {
    let key = ListKey::anime(id(1));
    let target = ProgressTarget::from_episode(key, &EpisodeRef::Movie, None).unwrap();
    let mut existing = ListEntry::new(key);

    existing.status = ListStatus::Completed;
    existing.progress = 1;

    assert_eq!(
        target.watched(Some(&existing), None, RewatchMode::Ask),
        ProgressDecision::AskRewatch
    );
    assert_eq!(unwatched(Some(&existing), 0), ProgressDecision::Unchanged);
    assert_eq!(unwatched(None, 0), ProgressDecision::Unchanged);

    existing.status = ListStatus::Repeating;

    let ProgressDecision::Write(patch) = unwatched(Some(&existing), 0) else {
        panic!("expected progress write")
    };
    let entry = patch.apply(existing);

    assert_eq!(entry.status, ListStatus::Repeating);
    assert_eq!(entry.progress, 0);
    assert!(
        ProgressTarget::from_episode(
            key,
            &EpisodeRef::Special {
                code: SpecialCode::new("special")
            },
            None
        )
        .is_none()
    );
}

#[tokio::test(start_paused = true)]
async fn delete_is_optimistic_and_uses_the_fresh_remote_list_id() {
    let server = Server::start([
        Reply::ok(VIEWER),
        Reply::ok(COLLECTION),
        remote(5, 10),
        Reply::ok(r#"{"data":{"DeleteMediaListEntry":{"deleted":true}}}"#),
    ])
    .await;
    let client = server.client();

    signed_in(&client).await;
    client
        .refresh_if_due(MediaKind::Anime, RefreshReason::Launch)
        .await
        .unwrap();

    let staged = client
        .stage_delete(ListScope::Account, ListKey::anime(id(1)), secs(20))
        .unwrap()
        .unwrap();

    let optimistic = client
        .snapshot(ListScope::Account, MediaKind::Anime)
        .unwrap();

    assert!(optimistic.entries.is_empty());
    assert_eq!(optimistic.pending_operations, 1);

    let report = client.maintain().await.unwrap().replay;

    assert!(
        matches!(report.operations.as_slice(), [OperationOutcome::Applied { id, .. }] if *id == staged)
    );

    let acknowledged = client
        .snapshot(ListScope::Account, MediaKind::Anime)
        .unwrap();

    assert!(acknowledged.entries.is_empty());
    assert_eq!(acknowledged.pending_operations, 0);
    assert!(acknowledged.needs_reconciliation);

    let requests = server.requests.lock();

    assert_eq!(requests[3]["operationName"], "DeleteEntry");
    assert_eq!(requests[3]["variables"]["id"], 101);
}

#[tokio::test(start_paused = true)]
async fn optimistic_patch_survives_refresh_and_reconciles_to_server_fields() {
    let server = Server::start([
        Reply::ok(VIEWER),
        Reply::ok(COLLECTION),
        remote(5, 10),
        saved(6, 40),
    ])
    .await;
    let client = server.client();
    let key = ListKey::anime(id(1));

    signed_in(&client).await;

    let operation = staged_progress(&client, 7, 25);
    let refreshed = client
        .refresh_if_due(MediaKind::Anime, RefreshReason::Foreground)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(refreshed.entries[0].key, key);
    assert_eq!(refreshed.entries[0].progress, 7);
    assert_eq!(refreshed.entries[0].updated_at, Some(secs(10)));
    assert_eq!(refreshed.pending_operations, 1);

    let report = client.maintain().await.unwrap().replay;

    assert!(
        matches!(report.operations.as_slice(), [OperationOutcome::Applied { id, .. }] if *id == operation)
    );

    let final_snapshot = client
        .snapshot(ListScope::Account, MediaKind::Anime)
        .unwrap();

    assert_eq!(final_snapshot.entries[0].progress, 6);
    assert_eq!(final_snapshot.entries[0].updated_at, Some(secs(40)));
    assert_eq!(final_snapshot.pending_operations, 0);
}

#[tokio::test(start_paused = true)]
async fn offline_reading_reconciles_with_newer_chapter_progress() {
    let server = Server::start([Reply::ok(VIEWER), remote(8, 10)]).await;
    let client = server.client();
    let chapter = |number| crate::ReadingProgress {
        unit: crate::ReadingUnit::Chapter,
        number,
        total: Some(12),
    };

    signed_in(&client).await;

    let first = client
        .record_reading(ListScope::Account, id(1), chapter(5), secs(25))
        .unwrap();
    let older = client
        .record_reading(ListScope::Account, id(1), chapter(2), secs(26))
        .unwrap();
    let optimistic = client
        .snapshot(ListScope::Account, MediaKind::Manga)
        .unwrap();

    assert!(matches!(
        first,
        PlaybackOutcome::Recorded { operation: Some(_) }
    ));
    assert_eq!(older, PlaybackOutcome::Unchanged);
    assert_eq!(optimistic.entries[0].progress, 5);
    assert_eq!(server.operations(), ["GetViewer"]);

    let report = client.maintain().await.unwrap().replay;
    let updated = client
        .snapshot(ListScope::Account, MediaKind::Manga)
        .unwrap();

    assert!(matches!(
        report.operations.as_slice(),
        [OperationOutcome::Applied { .. }]
    ));
    assert_eq!(updated.entries[0].progress, 8);
    assert_eq!(server.operations(), ["GetViewer", "EntryByMedia"]);
}

#[test]
fn finishing_known_chapters_and_volumes_updates_only_the_selected_counter() {
    let key = ListKey::manga(id(1));
    let entry = crate::ListEntry {
        progress: 5,
        progress_volumes: 1,
        ..crate::ListEntry::new(key)
    };
    let volume = crate::ReadingProgress {
        unit: crate::ReadingUnit::Volume,
        number: 2,
        total: Some(2),
    };
    let chapter = crate::ReadingProgress {
        unit: crate::ReadingUnit::Chapter,
        number: 4,
        total: Some(10),
    };

    let ProgressDecision::Write(patch) = volume.advance(Some(&entry), None) else {
        panic!("volume should advance")
    };

    assert_eq!(patch.progress_volumes, Some(2));
    assert_eq!(patch.progress, None);
    assert_eq!(patch.status, Some(ListStatus::Completed));
    assert_eq!(
        chapter.advance(Some(&entry), None),
        ProgressDecision::Unchanged
    );
}

#[tokio::test]
async fn concurrent_anilist_card_reads_are_coalesced_and_saved_for_a_new_client() {
    let server = Server::start([Reply::ok(
        r#"{"data":{"Page":{"media":[
        {"id":1,"coverImage":null,"bannerImage":null,"format":"TV","status":"FINISHED","genres":["Action"],
        "tags":[],"season":"SPRING","seasonYear":1998,"startDate":null,"isAdult":false}
    ]}}}"#,
    )])
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let open = |profile| {
        server.open(
            store.clone(),
            Arc::new(MemorySecretStore::default()),
            Transport::loopback(server.endpoint.clone()),
            profile,
        )
    };

    {
        let client = open("first");
        let ids = [id(1)];
        let (one, two) = tokio::join!(
            client.list_card_media(&ids, MediaKind::Anime),
            client.list_card_media(&ids, MediaKind::Anime),
        );
        assert_eq!(one.unwrap()[0].id, 1);
        assert_eq!(two.unwrap()[0].id, 1);
    }
    let next = open("second");
    let saved = next
        .list_card_media(&[id(1), id(1)], MediaKind::Anime)
        .await
        .unwrap();
    assert_eq!(saved[0].season_year, Some(1998));
    assert_eq!(server.requests.lock().len(), 1);
}

#[tokio::test]
#[ignore = "queries the public AniList catalogue"]
async fn verifies_live_ranked_browse() {
    let client = AniList::new(
        ProfileId::new("search-probe"),
        Arc::new(Store::in_memory().unwrap()),
        Arc::new(MemorySecretStore::default()),
    )
    .unwrap();
    let page = client
        .browse(
            crate::BrowseFilter {
                sort: vec![crate::MediaSort::ScoreDesc],
                ..Default::default()
            },
            Page {
                number: 1,
                size: 48,
            },
        )
        .await
        .unwrap();
    assert!(page.media.len() > 25);
    assert!(page.page_info.unwrap().has_next_page.unwrap_or_default());
}

#[tokio::test]
async fn browse_omits_empty_variables_and_sends_only_selected_filters() {
    let reply = r#"{"data":{"Page":{"pageInfo":{"currentPage":1,"perPage":24,"hasNextPage":false},"media":[]}}}"#;
    let server = Server::start([Reply::ok(reply), Reply::ok(reply)]).await;
    let client = server.client();

    client
        .browse(
            crate::BrowseFilter::default(),
            Page {
                number: 1,
                size: 24,
            },
        )
        .await
        .unwrap();
    client
        .browse(
            crate::BrowseFilter {
                minimum_score: Some(80),
                search: Some("Frieren".to_owned()),
                formats: vec![crate::MediaFormat::Tv],
                ..Default::default()
            },
            Page {
                number: 1,
                size: 24,
            },
        )
        .await
        .unwrap();

    let requests = server.requests.lock();
    assert_eq!(
        requests[0]["variables"],
        json!({"page": 1, "perPage": 24, "kind": "ANIME", "isAdult": false, "sort": ["POPULARITY_DESC"]})
    );
    let filtered = &requests[1]["variables"];
    assert_eq!(filtered["minimumScoreExclusive"], 79);
    assert_eq!(filtered["formats"], json!(["TV"]));
    assert_eq!(filtered["search"], "Frieren");
    assert_eq!(filtered["sort"], json!(["SEARCH_MATCH"]));
    assert!(filtered.get("startDateLike").is_none());
}

#[tokio::test]
async fn watch_relations_reuse_public_data_without_offline_requests() {
    let mut fixture: Value = serde_json::from_str(ANIME).unwrap();
    let mut next = fixture["data"]["Media"].clone();
    next["id"] = json!(2);
    fixture["data"]["Media"]["relations"] =
        json!({"edges":[{"relationType":"SEQUEL","node":next}]});
    let server = Server::start([Reply::ok(fixture.to_string())]).await;
    let client = server.client();
    assert!(client.watch_relations(id(1), true).await.unwrap().is_none());
    for offline in [false, true, false] {
        let page = client
            .watch_relations(id(1), offline)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(page.summary.id(), id(1));
        let edge = page.relations.unwrap().edges.pop().unwrap();
        assert_eq!(edge.relation_type, Some(crate::MediaRelation::Sequel));
        assert_eq!(edge.node.unwrap().id(), id(2));
    }
    let requests = server.requests.lock();
    assert_eq!(requests.len(), 1);
    let query = requests[0]["query"].as_str().unwrap();
    assert!(query.contains("relations") && !query.contains("trailer"));
}
