mod contract;
mod support;

use std::{sync::Arc, time::Duration};

use akaru_secrets::MemorySecretStore;
use akaru_testkit::{Response, Server};
use akaru_trackers::{
    ClientConfig, DevicePoll, EpisodeHistoryTracker, HistoryEntry, HistoryTracker, ListPatch,
    ListStatus, MalProgress, MalTracker, MediaIds, MediaTarget, OAuthTokens, PlaybackState,
    RealtimeScrobbleTracker, ScrobbleOutcome, SeriesProgressTracker, TrackerClient, TrackerError,
    TrackerService,
};
use akaru_types::{ImdbId, MalId, Timestamp, TmdbKey, TmdbKind, TvdbId};
use serde_json::json;
use tokio::time::{Instant, advance};

use crate::support::{TrackerServer, account, http};

const STAMP: Timestamp = Timestamp::from_unix_millis(1_700_000_000_123);
const ISO_STAMP: &str = "2023-11-14T22:13:20.123Z";
const LIST_ENTRY: &str = r#"{
    "id":9,"title":"Fixture","num_episodes":12,"my_list_status":{
        "status":"watching","num_episodes_watched":6,"score":8,"is_rewatching":false
    }
}"#;

fn show(episode: u32) -> MediaTarget {
    MediaTarget::episode(
        MediaIds {
            imdb: Some(ImdbId::new("tt1234567")),
            tvdb: Some(TvdbId::new(4)),
            tmdb: Some(TmdbKey {
                id: 8,
                kind: TmdbKind::Tv,
            }),
            ..MediaIds::default()
        },
        2,
        episode,
    )
}

fn mal_progress(episode: u32, mapped: bool) -> MalProgress {
    MalProgress {
        id: MalId::new(9),
        episode: Some(episode),
        mapped_progress: mapped.then_some(episode),
        movie: false,
    }
}

fn install_refreshable(client: &TrackerClient, access: &str, expires_in_sec: i64) {
    let expires_at =
        Timestamp::from_unix_millis(Timestamp::now().unix_millis() + expires_in_sec * 1000);

    client
        .install_tokens(
            OAuthTokens::new(
                access.to_owned(),
                Some("refresh-fixture".to_owned()),
                Some(expires_at),
            )
            .unwrap(),
        )
        .unwrap();
}

#[tokio::test]
async fn mal_authorizes_with_plain_pkce_and_persists_without_a_relay() {
    let server = Server::start(|request| match request.target.as_str() {
        "/oauth/token" => {
            assert_eq!(request.method, "POST");
            assert_eq!(request.form()["grant_type"], "authorization_code");
            assert_eq!(request.form()["code"], "fixture-code");
            assert_eq!(request.form()["client_id"], "fixture-v2");
            assert_eq!(request.form()["code_verifier"].len(), 96);
            Response::new(200, r#"{"access_token":"mal-fixture","refresh_token":"refresh-fixture","expires_in":3600}"#)
        }
        target if target.starts_with("/api/anime/9?") => {
            assert_eq!(request.headers["authorization"], "Bearer mal-fixture");
            Response::new(200, LIST_ENTRY)
        }
        _ => panic!("unexpected request {request:?}"),
    }).await;
    let secrets = Arc::new(MemorySecretStore::default());
    let mut config = server.config(TrackerService::Mal);

    config.trakt_relay_url.clear();

    let client =
        TrackerClient::new(config.clone(), account("primary"), http(), secrets.clone()).unwrap();
    let callback = server.endpoint("callback");

    let authorization = client.begin_mal_authorization(callback.clone()).unwrap();
    let params = authorization
        .url
        .query_pairs()
        .into_owned()
        .collect::<std::collections::BTreeMap<_, _>>();

    assert_eq!(authorization.url.path(), "/oauth/authorize");
    assert_eq!(params["code_challenge_method"], "plain");
    assert_eq!(params["redirect_uri"], callback.as_str());

    let mut rejected = callback.clone();

    rejected
        .query_pairs_mut()
        .extend_pairs([("state", "unmatched"), ("code", "fixture-code")]);

    let invalid = client.begin_mal_authorization(callback.clone()).unwrap();

    assert!(matches!(
        client.complete_mal_authorization(invalid, &rejected).await,
        Err(TrackerError::CallbackState)
    ));
    assert!(server.requests().is_empty());

    let mut accepted = callback;

    accepted.query_pairs_mut().extend_pairs([
        ("state", params["state"].as_str()),
        ("code", "fixture-code"),
    ]);
    client
        .complete_mal_authorization(authorization, &accepted)
        .await
        .unwrap();

    let requests = server.requests();

    assert_eq!(
        requests[0].form()["code_verifier"],
        params["code_challenge"]
    );
    assert_eq!(
        requests[0].headers["user-agent"],
        format!("Akaru/{}", env!("CARGO_PKG_VERSION"))
    );

    let reloaded = TrackerClient::new(config, account("primary"), http(), secrets).unwrap();
    let mal = MalTracker::new(reloaded).unwrap();

    assert_eq!(
        mal.list_entry(MalId::new(9)).await.unwrap().unwrap().score,
        8
    );
}

#[tokio::test]
async fn concurrent_calls_refresh_five_minutes_early_and_shared_tokens_are_saved() {
    let server = Server::start(|request| {
        if request.target == "/oauth/token" {
            assert_eq!(request.form()["refresh_token"], "refresh-fixture");

            return Response::new(
                200,
                r#"{"access_token":"reissued","refresh_token":"rotated","expires_in":3600}"#,
            );
        }

        assert_eq!(request.headers["authorization"], "Bearer reissued");
        Response::new(200, LIST_ENTRY)
    })
    .await;
    let client = server.client(TrackerService::Mal, account("primary"));

    install_refreshable(&client, "early", 299);

    let mal = MalTracker::new(client).unwrap();

    let requests = (0..5).map(|_| mal.list_entry(MalId::new(9)));

    for result in futures_util::future::join_all(requests).await {
        assert_eq!(result.unwrap().unwrap().progress, 6);
    }

    let requests = server.requests();

    assert_eq!(
        requests
            .iter()
            .filter(|request| request.target == "/oauth/token")
            .count(),
        1
    );
    assert_eq!(requests.len(), 6);
}

#[tokio::test]
async fn unauthorized_call_refreshes_and_retries_once_and_429_is_typed() {
    let server = Server::start(|request| {
        if request.target == "/oauth/token" {
            return Response::new(200, r#"{"access_token":"reissued","expires_in":3600}"#);
        }
        if request.target.starts_with("/api/anime/8?") {
            return Response::new(429, "{}").with_header("Retry-After", "17");
        }

        Response::new(401, "{}")
    })
    .await;
    let client = server.client(TrackerService::Mal, account("primary"));

    install_refreshable(&client, "initial", 600);

    let mal = MalTracker::new(client).unwrap();

    assert!(matches!(
        mal.list_entry(MalId::new(9)).await,
        Err(TrackerError::Unauthorized)
    ));
    assert!(matches!(
        mal.list_entry(MalId::new(8)).await,
        Err(TrackerError::RateLimited { retry_after: Some(delay) }) if delay == Duration::from_secs(17)
    ));

    let requests = server.requests();

    assert!(requests[0].target.starts_with("/api/anime/9?"));
    assert_eq!(requests[0].headers["authorization"], "Bearer initial");
    assert_eq!(requests[1].target, "/oauth/token");
    assert_eq!(requests[2].headers["authorization"], "Bearer reissued");
    assert_eq!(requests.len(), 4);
}

#[tokio::test]
async fn mal_list_sync_pulls_pages_and_pushes_updates_and_deletes() {
    let server = Server::start(|request| {
        if request.target.starts_with("/api/users/") && request.target.ends_with("offset=0") {
            return Response::new(200, r#"{
                "data":[{"node":{"id":9,"title":"First","num_episodes":12},
                         "list_status":{"status":"watching","score":7,"num_episodes_watched":4,"tags":["fixture"]}}],
                "paging":{"next":"https://example.test/never-follow"}
            }"#);
        }
        if request.target.starts_with("/api/users/") && request.target.ends_with("offset=1") {
            return Response::new(200, r#"{
                "data":[{"node":{"id":10,"title":"Second"},"list_status":{"status":"plan_to_watch"}}],
                "paging":{}
            }"#);
        }
        if request.target == "/api/anime/9/my_list_status" {
            return Response::new(200, "{}");
        }
        Response::new(404, "{}")
    }).await;
    let mal = MalTracker::new(server.connected(TrackerService::Mal)).unwrap();
    let list = mal.pull_list().await.unwrap();

    assert_eq!(list.len(), 2);
    assert_eq!(list[0].progress, 4);
    assert_eq!(list[0].tags, ["fixture"]);
    assert_eq!(list[1].status, ListStatus::PlanToWatch);

    mal.update_list(
        MalId::new(9),
        ListPatch {
            status: Some(ListStatus::Completed),
            progress: Some(12),
            score: Some(9),
            ..ListPatch::default()
        },
    )
    .await
    .unwrap();
    mal.remove_from_list(MalId::new(9)).await.unwrap();

    let requests = server.requests();

    assert_eq!(requests[2].method, "PUT");
    assert_eq!(requests[2].form()["status"], "completed");
    assert_eq!(requests[2].form()["num_watched_episodes"], "12");
    assert_eq!(requests[2].form()["score"], "9");
    assert_eq!(requests[3].method, "DELETE");
}

#[tokio::test]
async fn mal_progress_preserves_completed_entries_and_absolute_rewatch_count() {
    let mut reads = 0;

    let server = Server::start(move |request| {
        if request.method == "PUT" {
            return Response::new(200, "{}");
        }

        reads += 1;

        let progress = match reads {
            1 => r#"{"status":"watching","num_episodes_watched":5}"#,
            2 | 3 => r#"{"status":"completed","num_episodes_watched":12,"num_times_rewatched":3}"#,
            4 => r#"{"status":"completed","num_episodes_watched":7,"num_times_rewatched":3,"is_rewatching":true}"#,
            5 => r#"{"status":"completed","num_episodes_watched":12,"num_times_rewatched":4}"#,
            6 => r#"{"status":"completed","num_episodes_watched":2,"num_times_rewatched":4,"is_rewatching":true}"#,
            7 => r#"{"status":"watching","num_episodes_watched":6}"#,
            _ => panic!("unexpected extra read"),
        };
        Response::new(200, format!(r#"{{"id":9,"num_episodes":12,"my_list_status":{progress}}}"#))
    }).await;
    let mal = MalTracker::new(server.connected(TrackerService::Mal)).unwrap();

    mal.mark_progress(mal_progress(15, true), true)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(12, true), false)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(7, true), true)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(12, true), true)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(12, true), true)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(2, true), false)
        .await
        .unwrap();
    mal.mark_progress(mal_progress(12, false), true)
        .await
        .unwrap();

    let forms: Vec<_> = server
        .requests()
        .iter()
        .filter(|request| request.method == "PUT")
        .map(|request| request.form())
        .collect();

    assert_eq!(forms.len(), 5);
    assert_eq!(forms[0]["num_watched_episodes"], "12");
    assert_eq!(forms[0]["status"], "completed");
    assert_eq!(forms[1]["is_rewatching"], "true");
    assert!(!forms[1].contains_key("status"));
    assert_eq!(forms[2]["num_times_rewatched"], "4");
    assert_eq!(forms[2]["is_rewatching"], "false");
    assert_eq!(forms[3]["num_watched_episodes"], "0");
    assert_eq!(forms[3]["is_rewatching"], "true");
    assert_eq!(forms[4]["status"], "watching");
}

#[tokio::test]
async fn trakt_device_flow_uses_relay_for_poll_refresh_and_revocation() {
    let server = Server::start(|request| {
        match request.target.as_str() {
            "/oauth/oauth/device/code" => {
                assert_eq!(request.json(), json!({"client_id":"fixture-v2"}));
                Response::new(200, r#"{"device_code":"fixture-device","user_code":"ABCD","verification_url":"https://trakt.tv/activate","expires_in":600,"interval":1}"#)
            }
            "/relay" => {
                let body = request.json();

                assert!(body.get("client_secret").is_none());
                match body["grant_type"].as_str().unwrap() {
                    "device_code" => {
                        assert_eq!(body["code"], "fixture-device");
                        Response::new(200, r#"{"access_token":"trakt-initial","refresh_token":"trakt-refresh","expires_in":5}"#)
                    }
                    "refresh_token" => {
                        assert_eq!(body["refresh_token"], "trakt-refresh");
                        Response::new(200, r#"{"access_token":"trakt-fresh","expires_in":3600}"#)
                    }
                    "revoke" => {
                        assert_eq!(body["token"], "trakt-fresh");
                        Response::new(200, "{}")
                    }
                    _ => panic!("unexpected relay grant {body}"),
                }
            }
            "/api/sync/history" => {
                assert_eq!(request.headers["trakt-api-version"], "2");
                assert_eq!(request.headers["trakt-api-key"], "fixture-v2");
                assert_eq!(request.headers["authorization"], "Bearer trakt-fresh");
                Response::new(201, "{}")
            }
            _ => panic!("unexpected request {request:?}"),
        }
    }).await;
    let client = server.client(TrackerService::Trakt, account("primary"));
    let mut device = client.begin_device_authorization().await.unwrap();

    assert_eq!(
        device.verification_url_complete.as_ref().unwrap().as_str(),
        "https://trakt.tv/activate/ABCD"
    );
    assert!(matches!(
        client.poll_device_authorization(&mut device).await.unwrap(),
        DevicePoll::Pending { .. }
    ));

    tokio::time::sleep(device.interval).await;

    assert_eq!(
        client.poll_device_authorization(&mut device).await.unwrap(),
        DevicePoll::Connected
    );

    let tracker = HistoryTracker::new(client.clone()).unwrap();

    tracker
        .write_history(&[HistoryEntry::new(show(1), Some(STAMP))], true)
        .await
        .unwrap();
    client.revoke().await.unwrap();

    assert!(!client.is_connected());
    assert_eq!(server.requests().len(), 5);
}

#[tokio::test(start_paused = true)]
async fn trakt_scrobble_seeks_through_pause_then_start_and_reconciles_low_stops() {
    let server = Server::start(|request| {
        assert!(
            request.target.starts_with("/api/scrobble/") || request.target == "/api/sync/history"
        );
        Response::new(201, "{}")
    })
    .await;
    let tracker = HistoryTracker::new(server.connected(TrackerService::Trakt)).unwrap();
    let target = show(3);

    tracker
        .scrobble(&target, PlaybackState::Start, 14.5)
        .await
        .unwrap();

    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Start, 15.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );

    tracker
        .scrobble(&target, PlaybackState::Seek, 31.0)
        .await
        .unwrap();

    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Seek, 32.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );

    tracker
        .scrobble(&target, PlaybackState::Pause, 36.0)
        .await
        .unwrap();

    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Seek, 40.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );

    let stop = tracker
        .scrobble(&target, PlaybackState::Stop, 71.2)
        .await
        .unwrap();

    tracker
        .reconcile_watched_after_stop(&HistoryEntry::new(target, Some(STAMP)), stop)
        .await
        .unwrap();

    let requests = server.requests();
    let routes: Vec<_> = requests
        .iter()
        .map(|request| request.target.as_str())
        .collect();

    assert_eq!(
        routes,
        [
            "/api/scrobble/start",
            "/api/scrobble/pause",
            "/api/scrobble/start",
            "/api/scrobble/pause",
            "/api/scrobble/stop",
            "/api/sync/history"
        ]
    );
    assert_eq!(
        requests[0].json()["episode"],
        json!({"season":2,"number":3})
    );
    assert_eq!(requests[4].json()["progress"], 71.2);
    assert_eq!(
        requests[5].json()["shows"][0]["seasons"][0]["episodes"][0]["watched_at"],
        ISO_STAMP
    );
}

#[tokio::test(start_paused = true)]
async fn simkl_uses_the_matching_registration_and_serializes_its_scrobble_lock() {
    let server = Server::start(|request| {
        assert!(request.target.contains("app-name=Akaru"));
        assert!(request.target.contains("app-version="));
        assert!(
            request
                .target
                .contains(&format!("client_id={}", request.headers["simkl-api-key"]))
        );

        Response::new(201, "{}")
    })
    .await;
    let legacy = server.client(TrackerService::Simkl, account("legacy"));

    legacy
        .install_tokens(OAuthTokens::new("legacy-fixture".to_owned(), None, None).unwrap())
        .unwrap();

    let legacy = HistoryTracker::new(legacy).unwrap();

    legacy
        .write_history(&[HistoryEntry::new(show(1), Some(STAMP))], true)
        .await
        .unwrap();

    let tracker = HistoryTracker::new(server.connected(TrackerService::Simkl)).unwrap();
    let target = show(3);

    tracker
        .scrobble(&target, PlaybackState::Start, 0.0)
        .await
        .unwrap();

    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Seek, 15.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );
    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Start, 16.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );

    let start = Instant::now();
    let second_handle = HistoryTracker::new(tracker.client().clone()).unwrap();
    let stop = second_handle
        .scrobble(&target, PlaybackState::Stop, 80.125)
        .await
        .unwrap();

    assert!(start.elapsed() >= Duration::from_secs(20));
    assert_eq!(stop, ScrobbleOutcome::Sent { watched: true });

    tracker
        .reconcile_watched_after_stop(&HistoryEntry::new(target, Some(STAMP)), stop)
        .await
        .unwrap();

    let requests = server.requests();

    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].headers["simkl-api-key"], "fixture-v1");
    assert_eq!(requests[1].headers["simkl-api-key"], "fixture-v2");
    assert_eq!(requests[2].json()["progress"], 80.13);
    assert_eq!(
        requests[0].json()["shows"][0]["seasons"][0]["episodes"][0]["watched_at"],
        ISO_STAMP
    );
}

#[tokio::test(start_paused = true)]
async fn simkl_requires_write_scope_and_handles_pending_and_slow_down() {
    let mut polls = 0;

    let server = Server::start(move |request| match request.target.as_str() {
        "/oauth/oauth2/device" => {
            assert_eq!(request.form()["scope"], "media:read media:write");
            Response::new(200, r#"{"device_code":"fixture-device","user_code":"ABCD","verification_uri":"https://simkl.com/pin/","expires_in":600,"interval":5}"#)
        }
        "/oauth/oauth2/token" => {
            assert_eq!(request.form()["client_id"], "fixture-v2");
            assert_eq!(request.form()["grant_type"], "urn:ietf:params:oauth:grant-type:device_code");

            polls += 1;
            match polls {
                1 => Response::new(400, r#"{"error":"authorization_pending"}"#),
                2 => Response::new(400, r#"{"error":"slow_down"}"#),
                _ => Response::new(200, r#"{"access_token":"simkl_at_fixture","scope":"media:read"}"#),
            }
        }
        _ => panic!("unexpected request {request:?}"),
    }).await;
    let client = server.client(TrackerService::Simkl, account("primary"));
    let mut device = client.begin_device_authorization().await.unwrap();

    advance(device.interval).await;

    assert!(matches!(
        client.poll_device_authorization(&mut device).await.unwrap(),
        DevicePoll::Pending { .. }
    ));

    advance(device.interval).await;

    assert!(
        matches!(client.poll_device_authorization(&mut device).await.unwrap(), DevicePoll::SlowDown { poll_after } if poll_after == Duration::from_secs(10))
    );

    advance(device.interval).await;

    assert!(matches!(
        client.poll_device_authorization(&mut device).await,
        Err(TrackerError::MissingSimklWriteScope)
    ));
    assert!(!client.is_connected());
}

#[tokio::test(start_paused = true)]
async fn mdblist_uses_trailing_slashes_and_nested_scrobbles() {
    let server = Server::start(|request| match request.target.as_str() {
        "/oauth/oauth/device-authorization/" => {
            assert_eq!(request.form()["scope"], "write");
            Response::new(200, r#"{"device_code":"fixture-device","user_code":"ABCD","expires_in":600,"interval":2}"#)
        }
        "/oauth/oauth/token/" => Response::new(200, r#"{"access_token":"mdb-fixture","refresh_token":"mdb-refresh","expires_in":3600}"#),
        "/api/scrobble/start/" | "/api/scrobble/stop/" | "/api/sync/watched/" | "/api/sync/watched/remove/" => Response::new(201, "{}"),
        _ => panic!("unexpected request {request:?}"),
    }).await;
    let client = server.client(TrackerService::Mdblist, account("primary"));
    let mut device = client.begin_device_authorization().await.unwrap();

    assert_eq!(
        device.verification_url_complete.as_ref().unwrap().as_str(),
        "https://mdblist.com/oauth/device/?user_code=ABCD"
    );

    advance(device.interval).await;

    assert_eq!(
        client.poll_device_authorization(&mut device).await.unwrap(),
        DevicePoll::Connected
    );

    let tracker = HistoryTracker::new(client).unwrap();
    let target = show(3);
    let entry = HistoryEntry::new(target.clone(), Some(STAMP));

    tracker
        .scrobble(&target, PlaybackState::Start, 110.0)
        .await
        .unwrap();
    tracker
        .scrobble(&target, PlaybackState::Seek, 25.0)
        .await
        .unwrap();
    tracker
        .write_history(std::slice::from_ref(&entry), true)
        .await
        .unwrap();
    tracker.write_history(&[entry], false).await.unwrap();

    let tvdb_only = MediaTarget::episode(
        MediaIds {
            tvdb: Some(TvdbId::new(9)),
            ..MediaIds::default()
        },
        1,
        2,
    );

    tracker
        .write_history(&[HistoryEntry::new(tvdb_only, None)], true)
        .await
        .unwrap();

    let requests = server.requests();

    assert_eq!(requests.len(), 6);
    assert_eq!(requests[2].json()["show"]["season"]["episode"]["number"], 3);
    assert_eq!(requests[2].json()["progress"], 100.0);
    assert_eq!(requests[3].target, "/api/scrobble/start/");
    assert_eq!(
        requests[4].json()["shows"][0]["seasons"][0]["episodes"][0]["watched_at"],
        ISO_STAMP
    );
    assert!(
        requests[5].json()["shows"][0]["seasons"][0]["episodes"][0]
            .get("watched_at")
            .is_none()
    );
}

#[tokio::test]
async fn credentials_and_relay_configuration_start_empty() {
    let config = ClientConfig::new(TrackerService::Trakt);

    assert!(config.client_id.is_empty() && config.trakt_relay_url.is_empty());

    let client = TrackerClient::new(
        config,
        account("primary"),
        http(),
        Arc::new(MemorySecretStore::default()),
    )
    .unwrap();

    assert!(matches!(
        client.begin_device_authorization().await,
        Err(TrackerError::MissingConfig {
            field: "trakt_relay_url",
            ..
        })
    ));
}

#[tokio::test]
async fn queue_reopens_defers_one_service_and_replays_original_times_in_fifo_batches() {
    use akaru_store::Store;
    use akaru_trackers::TrackerQueue;

    let mut mdb_writes = 0;

    let server = Server::start(move |request| match request.target.as_str() {
        "/api/sync/watched/" => {
            mdb_writes += 1;
            if mdb_writes == 1 {
                Response::new(429, "{}").with_header("Retry-After", "1")
            } else {
                Response::new(200, "{}")
            }
        }
        "/api/sync/watched/remove/" | "/api/sync/history" => Response::new(200, "{}"),
        _ => panic!("unexpected request {request:?}"),
    })
    .await;
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("queue.redb");
    let primary = account("primary");
    let other = account("other");
    let queue = TrackerQueue::new(Arc::new(Store::open(&database).unwrap()));

    let newer = Timestamp::from_unix_millis(STAMP.unix_millis() + 1000);
    let watch = |number, stamp| HistoryEntry::new(show(number), stamp);

    queue
        .enqueue_history(
            &primary,
            TrackerService::Mdblist,
            [watch(3, Some(STAMP)), watch(1, Some(newer))],
            true,
        )
        .unwrap();
    queue
        .enqueue_history(
            &primary,
            TrackerService::Mdblist,
            [watch(2, Some(STAMP))],
            false,
        )
        .unwrap();
    queue
        .enqueue_history(
            &primary,
            TrackerService::Mdblist,
            [watch(4, Some(STAMP))],
            true,
        )
        .unwrap();
    queue
        .enqueue_history(
            &other,
            TrackerService::Mdblist,
            [watch(7, Some(STAMP))],
            true,
        )
        .unwrap();
    queue
        .enqueue_history(
            &primary,
            TrackerService::Trakt,
            [watch(5, Some(STAMP))],
            true,
        )
        .unwrap();
    drop(queue);

    let mdb = HistoryTracker::new(server.connected(TrackerService::Mdblist)).unwrap();
    let trakt = HistoryTracker::new(server.connected(TrackerService::Trakt)).unwrap();
    let queue = TrackerQueue::new(Arc::new(Store::open(&database).unwrap()));

    let limited = queue.replay_history(&mdb, 100).await.unwrap();
    let retry_at = limited.retry_at.unwrap();

    assert!(matches!(
        limited.failure,
        Some(TrackerError::RateLimited { .. })
    ));
    assert_eq!(limited.remaining, 4);
    assert_eq!(limited.sent, 0);

    drop(queue);

    let queue = TrackerQueue::new(Arc::new(Store::open(&database).unwrap()));
    let immediately = queue.replay_history(&mdb, 100).await.unwrap();

    assert_eq!(immediately.retry_at, Some(retry_at));
    assert_eq!(queue.replay_history(&trakt, 100).await.unwrap().sent, 1);

    let delay = retry_at
        .unix_millis()
        .saturating_sub(Timestamp::now().unix_millis())
        .max(0);

    tokio::time::sleep(Duration::from_millis(delay as u64 + 10)).await;

    let report = queue.replay_history(&mdb, 100).await.unwrap();

    assert_eq!(report.sent, 4);
    assert_eq!(report.remaining, 0);
    assert_eq!(
        queue
            .pending(&other, TrackerService::Mdblist)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        queue
            .next_attempt_at(&primary, TrackerService::Mdblist)
            .unwrap(),
        None
    );

    let requests = server.requests();
    let routes: Vec<_> = requests
        .iter()
        .map(|request| request.target.as_str())
        .collect();

    assert_eq!(
        routes,
        [
            "/api/sync/watched/",
            "/api/sync/history",
            "/api/sync/watched/",
            "/api/sync/watched/remove/",
            "/api/sync/watched/"
        ]
    );
    assert_eq!(requests[0].json(), requests[2].json());

    let batch = requests[2].json();
    let episodes = batch["shows"][0]["seasons"][0]["episodes"]
        .as_array()
        .unwrap();

    assert_eq!(episodes[0], json!({"number":3,"watched_at":ISO_STAMP}));
    assert_eq!(
        episodes[1],
        json!({"number":1,"watched_at":"2023-11-14T22:13:21.123Z"})
    );
    assert_eq!(
        requests[3].json()["shows"][0]["seasons"][0]["episodes"][0],
        json!({"number":2})
    );
}

#[tokio::test]
async fn queue_coalesces_history_and_monotonic_progress_and_purges_one_account() {
    use akaru_store::Store;
    use akaru_trackers::{TrackerQueue, WriteIntent};

    let queue = TrackerQueue::new(Arc::new(Store::in_memory().unwrap()));
    let account = account("primary");
    let entry = HistoryEntry::new(show(1), Some(STAMP));

    queue
        .enqueue_history(&account, TrackerService::Mdblist, [entry.clone()], true)
        .unwrap();
    queue
        .enqueue_history(&account, TrackerService::Mdblist, [entry], false)
        .unwrap();

    let history = queue.pending(&account, TrackerService::Mdblist).unwrap();

    assert_eq!(history.len(), 1);
    assert!(matches!(
        history[0].intent,
        WriteIntent::History { watched: false, .. }
    ));

    assert!(
        queue
            .enqueue_progress(&account, mal_progress(7, true), true, Some(STAMP))
            .unwrap()
    );
    assert!(
        !queue
            .enqueue_progress(&account, mal_progress(4, true), true, None)
            .unwrap()
    );

    let progress = queue.pending(&account, TrackerService::Mal).unwrap();

    assert!(
        matches!(progress[0].intent, WriteIntent::MalProgress { target, watched_at: Some(STAMP), watched: true } if target.claimed() == Some(7))
    );

    queue
        .enqueue_progress(&account, mal_progress(1, true), false, None)
        .unwrap();
    queue
        .enqueue_progress(&account, mal_progress(2, true), true, None)
        .unwrap();

    assert_eq!(
        queue.pending(&account, TrackerService::Mal).unwrap().len(),
        2
    );

    assert_eq!(
        queue
            .purge(&account, TrackerService::Mdblist)
            .await
            .unwrap(),
        1
    );
    assert!(
        queue
            .pending(&account, TrackerService::Mdblist)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        queue.pending(&account, TrackerService::Mal).unwrap().len(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn disconnect_during_simkl_lock_prevents_a_terminal_report_with_new_credentials() {
    let server = Server::start(|_| Response::new(201, "{}")).await;
    let client = server.connected(TrackerService::Simkl);
    let tracker = HistoryTracker::new(client.clone()).unwrap();
    let target = show(1);

    tracker
        .scrobble(&target, PlaybackState::Start, 20.0)
        .await
        .unwrap();

    let stop = {
        let tracker = tracker.clone();
        let target = target.clone();
        tokio::spawn(async move { tracker.scrobble(&target, PlaybackState::Stop, 85.0).await })
    };

    tokio::task::yield_now().await;
    client.disconnect().unwrap();
    client
        .install_tokens(OAuthTokens::new("simkl_at_replacement".to_owned(), None, None).unwrap())
        .unwrap();
    advance(Duration::from_secs(20)).await;

    assert!(matches!(
        stop.await.unwrap(),
        Err(TrackerError::AccountMismatch)
    ));
    assert_eq!(server.requests().len(), 1);
    assert_eq!(
        tracker
            .scrobble(&target, PlaybackState::Stop, 85.0)
            .await
            .unwrap(),
        ScrobbleOutcome::Skipped
    );
}

#[tokio::test]
async fn shared_refresh_failure_keeps_credentials_and_reports_retry_after_date() {
    let retry = std::time::SystemTime::now() + Duration::from_secs(60);
    let server = Server::start(move |request| {
        assert_eq!(request.target, "/oauth/token");
        Response::new(429, "{}").with_header("Retry-After", httpdate::fmt_http_date(retry))
    })
    .await;
    let client = server.client(TrackerService::Mal, account("primary"));

    install_refreshable(&client, "early", 299);

    let mal = MalTracker::new(client.clone()).unwrap();

    let results =
        futures_util::future::join_all((0..4).map(|_| mal.list_entry(MalId::new(9)))).await;

    for result in results {
        assert!(
            matches!(result, Err(TrackerError::RateLimited { retry_after: Some(delay) }) if delay > Duration::from_secs(55))
        );
    }

    assert!(client.is_connected());
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn rejected_oauth_grant_clears_the_persisted_session() {
    let server = Server::start(|request| {
        assert_eq!(request.target, "/oauth/token");
        Response::new(400, r#"{"error":"invalid_grant"}"#)
    })
    .await;
    let config = server.config(TrackerService::Mal);
    let secrets = Arc::new(MemorySecretStore::default());
    let account = account("primary");

    let client =
        TrackerClient::new(config.clone(), account.clone(), http(), secrets.clone()).unwrap();

    install_refreshable(&client, "early", 299);

    let mal = MalTracker::new(client.clone()).unwrap();

    assert!(matches!(
        mal.list_entry(MalId::new(9)).await,
        Err(TrackerError::InvalidGrant)
    ));
    assert!(!client.is_connected());

    let reopened = TrackerClient::new(config, account, http(), secrets).unwrap();

    assert!(!reopened.is_connected());
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn mal_queue_replay_applies_reset_before_later_absolute_progress() {
    use akaru_store::Store;
    use akaru_trackers::TrackerQueue;

    let mut progress = 6;

    let server = Server::start(move |request| {
        if request.method == "PUT" {
            progress = request.form()["num_watched_episodes"].parse::<u32>().unwrap();
            return Response::new(200, "{}");
        }

        Response::new(200, format!(r#"{{"id":9,"num_episodes":12,"my_list_status":{{"status":"watching","num_episodes_watched":{progress}}}}}"#))
    }).await;
    let queue = TrackerQueue::new(Arc::new(Store::in_memory().unwrap()));
    let mal = MalTracker::new(server.connected(TrackerService::Mal)).unwrap();
    let account = mal.client().account();

    queue
        .enqueue_progress(account, mal_progress(3, true), false, None)
        .unwrap();
    queue
        .enqueue_progress(account, mal_progress(4, true), true, Some(STAMP))
        .unwrap();

    let result = queue.replay_progress(&mal, 10).await.unwrap();
    let requests = server.requests();
    let writes: Vec<_> = requests
        .iter()
        .filter(|request| request.method == "PUT")
        .map(|request| request.form()["num_watched_episodes"].clone())
        .collect();

    assert_eq!(result.sent, 2);
    assert_eq!(result.remaining, 0);
    assert_eq!(writes, ["0", "4"]);
}
