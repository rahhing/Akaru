use std::time::Duration;

use akaru_secrets::SecretStore;
use serde_json::{Value, json};

use crate::{
    AddMode, DebridError, ProviderKind, TorrentSource, TorrentState, WaitFor,
    tests::{HASH, MAGNET, Replay, Step, all, tor},
    wait_for_torrent,
};

fn torbox_error(code: &str) -> Value {
    json!({ "success": false, "error": code, "detail": "", "data": null })
}

fn alldebrid_error(code: &str) -> Value {
    json!({ "status": "error", "error": { "code": code, "message": "" } })
}

fn torbox_details(state: &str) -> Value {
    tor(json!({
        "id": 41, "name": "Fixture Pack", "hash": HASH, "download_state": state,
        "download_finished": true, "download_present": true, "progress": 1.0,
        "files": [{ "id": 0, "name": "Pack/Fixture - 01.mkv", "size": 200 }]
    }))
}

#[tokio::test]
async fn a_missing_credential_fails_before_any_request() {
    let replay = Replay::start(ProviderKind::RealDebrid, Vec::new()).await;

    replay.store.delete(&replay.secret_id).unwrap();

    let error = replay.provider.account_status().await.unwrap_err();

    assert!(matches!(
        error,
        DebridError::MissingCredential {
            provider: ProviderKind::RealDebrid
        }
    ));

    replay.finish().await;
}

#[tokio::test]
async fn rejected_credentials_map_to_authentication_for_status_and_body_codes() {
    let real_debrid = Replay::start(
        ProviderKind::RealDebrid,
        vec![Step::json(
            "GET",
            "/user",
            401,
            json!({ "error": "bad_token", "error_code": 8 }),
        )],
    )
    .await;
    let torbox = Replay::start(
        ProviderKind::TorBox,
        vec![Step::json(
            "GET",
            "/user/me",
            200,
            torbox_error("BAD_TOKEN"),
        )],
    )
    .await;

    let from_status = real_debrid.provider.account_status().await.unwrap_err();
    let from_body = torbox.provider.account_status().await.unwrap_err();

    assert!(matches!(
        from_status,
        DebridError::Authentication {
            provider: ProviderKind::RealDebrid
        }
    ));
    assert!(matches!(
        from_body,
        DebridError::Authentication {
            provider: ProviderKind::TorBox
        }
    ));

    real_debrid.finish().await;
    torbox.finish().await;
}

#[tokio::test]
async fn quota_and_unsupported_files_keep_their_own_variants() {
    let replay = Replay::start(
        ProviderKind::AllDebrid,
        vec![
            Step::json("GET", "/v4/user", 200, alldebrid_error("MAGNET_TOO_MANY")),
            Step::json(
                "GET",
                "/v4/user",
                200,
                alldebrid_error("MAGNET_INVALID_FILE"),
            ),
        ],
    )
    .await;

    let quota = replay.provider.account_status().await.unwrap_err();
    let unsupported = replay.provider.account_status().await.unwrap_err();

    assert!(matches!(
        quota,
        DebridError::Quota {
            provider: ProviderKind::AllDebrid
        }
    ));
    assert!(matches!(
        unsupported,
        DebridError::UnsupportedFile {
            provider: ProviderKind::AllDebrid
        }
    ));

    replay.finish().await;
}

#[tokio::test]
async fn cached_only_submission_reports_a_cache_miss() {
    let replay = Replay::start(
        ProviderKind::TorBox,
        vec![
            Step::json(
                "POST",
                "/torrents/createtorrent",
                200,
                torbox_error("DOWNLOAD_NOT_CACHED"),
            )
            .with_fields(&[("magnet", MAGNET), ("add_only_if_cached", "true")]),
        ],
    )
    .await;

    let error = replay
        .provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::CachedOnly)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        DebridError::NotCached {
            provider: ProviderKind::TorBox
        }
    ));

    replay.finish().await;
}

#[tokio::test]
async fn rate_limits_carry_retry_after_and_outages_are_distinct() {
    let premiumize = Replay::start(
        ProviderKind::Premiumize,
        vec![Step {
            headers: vec![("Retry-After", "2")],
            ..Step::json(
                "GET",
                "/account/info",
                429,
                json!({ "status": "error", "message": "slow down" }),
            )
        }],
    )
    .await;
    let real_debrid = Replay::start(
        ProviderKind::RealDebrid,
        vec![Step::empty("GET", "/user", 503)],
    )
    .await;
    let alldebrid = Replay::start(
        ProviderKind::AllDebrid,
        vec![Step {
            headers: vec![("Retry-After", "3")],
            ..Step::json("GET", "/v4/user", 503, all(Value::Null))
        }],
    )
    .await;

    let limited = premiumize.provider.account_status().await.unwrap_err();
    let outage = real_debrid.provider.account_status().await.unwrap_err();
    let alldebrid_limited = alldebrid.provider.account_status().await.unwrap_err();

    assert!(matches!(
        limited,
        DebridError::RateLimited {
            provider: ProviderKind::Premiumize,
            retry_after: Some(wait),
        } if wait == Duration::from_secs(2)
    ));
    assert!(matches!(
        outage,
        DebridError::ProviderOutage {
            provider: ProviderKind::RealDebrid,
            retry_after: None,
        }
    ));
    assert!(matches!(
        alldebrid_limited,
        DebridError::RateLimited {
            provider: ProviderKind::AllDebrid,
            retry_after: Some(wait),
        } if wait == Duration::from_secs(3)
    ));

    premiumize.finish().await;
    real_debrid.finish().await;
    alldebrid.finish().await;
}

#[tokio::test]
async fn waiting_for_a_torrent_rides_out_a_rate_limit() {
    let poll = |status, body| {
        Step::json("GET", "/torrents/mylist", status, body)
            .with_query(&[("id", "41"), ("bypass_cache", "true")])
    };
    let replay = Replay::start(
        ProviderKind::TorBox,
        vec![
            Step::json(
                "POST",
                "/torrents/createtorrent",
                200,
                tor(json!({ "torrent_id": 41, "hash": HASH })),
            )
            .with_fields(&[("magnet", MAGNET), ("add_only_if_cached", "true")]),
            Step {
                headers: vec![("Retry-After", "0")],
                ..poll(429, torbox_error("RATE_LIMIT_EXCEEDED"))
            },
            poll(200, torbox_details("completed")),
        ],
    )
    .await;
    let provider = replay.provider.as_ref();

    let id = provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::CachedOnly)
        .await
        .unwrap();
    let ready = wait_for_torrent(provider, &id, WaitFor::Ready, Duration::from_secs(5))
        .await
        .unwrap();

    assert_eq!(ready.state, TorrentState::Ready);
    assert_eq!(ready.files.len(), 1);

    replay.finish().await;
}

#[tokio::test]
async fn a_torbox_create_limit_holds_back_only_new_transfers() {
    let replay = Replay::start(
        ProviderKind::TorBox,
        vec![
            Step {
                headers: vec![("Retry-After", "30")],
                ..Step::json(
                    "POST",
                    "/torrents/createtorrent",
                    429,
                    torbox_error("RATE_LIMIT_EXCEEDED"),
                )
            }
            .with_fields(&[("magnet", MAGNET)]),
            Step::json(
                "GET",
                "/user/me",
                200,
                tor(json!({ "plan": 1, "premium_expires_at": null })),
            ),
        ],
    )
    .await;
    let provider = replay.provider.as_ref();
    let add = || provider.add(TorrentSource::Magnet(MAGNET), AddMode::AllowUncached);
    let short = Duration::from_secs(2);

    let limited = add().await.unwrap_err();
    let account = tokio::time::timeout(short, provider.account_status()).await;
    let second = tokio::time::timeout(short, add()).await;

    assert!(matches!(limited, DebridError::RateLimited { .. }));
    assert!(account.unwrap().unwrap().premium);
    assert!(second.is_err());

    replay.finish().await;
}
