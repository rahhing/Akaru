use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    AddMode, CacheStatus, DebridError, EpisodeFileSelector, FileId, FileSelector, ProviderKind,
    TorrentSource, TorrentState, WaitFor,
    tests::{
        ExpectBody, HASH, LINK, MAGNET, MISS, Replay, Step, UPLOAD, all, hits, tor, torrent_file,
    },
    wait_for_torrent,
};

#[tokio::test]
async fn torbox_add_cache_poll_select_link_and_delete() {
    let details = |state: &str, finished| {
        tor(json!({
            "id": 41, "name": "Fixture Pack", "hash": HASH, "download_state": state,
            "download_finished": finished, "download_present": finished, "progress": 0.6,
            "files": [
                {"id": 0, "name": "Pack/Fixture - 01.mkv", "size": 200},
                {"id": 7, "name": "Pack/Fixture - 02.mkv", "size": 230}
            ]
        }))
    };
    let poll = |state, done| {
        Step::json("GET", "/torrents/mylist", 200, details(state, done))
            .with_query(&[("id", "41"), ("bypass_cache", "true")])
    };
    let replay = Replay::start(
        ProviderKind::TorBox,
        vec![
            Step::json(
                "GET",
                "/user/me",
                200,
                tor(json!({"plan": 2, "premium_expires_at": "2099-01-01T00:00:00Z"})),
            ),
            Step::json(
                "GET",
                "/torrents/checkcached",
                200,
                tor(json!([{
                    "hash": HASH.to_uppercase(), "name": "Fixture Pack", "size": 430,
                    "files": [{"name": "Pack/Fixture - 02.mkv", "size": 230}]
                }])),
            )
            .with_query(&[
                ("hash", &format!("{HASH},{MISS}")),
                ("format", "list"),
                ("list_files", "true"),
            ]),
            Step::json(
                "POST",
                "/torrents/createtorrent",
                200,
                tor(json!({"torrent_id": 41, "hash": HASH})),
            )
            .with_fields(&[("magnet", MAGNET), ("add_only_if_cached", "true")]),
            Step::json(
                "POST",
                "/torrents/createtorrent",
                200,
                tor(json!({"torrent_id": 42, "hash": MISS})),
            )
            .with_upload("file"),
            poll("metaDL", false),
            poll("downloading", false),
            poll("uploading", true),
            Step::json("GET", "/torrents/requestdl", 200, tor(json!(LINK))).with_query(&[
                ("torrent_id", "41"),
                ("file_id", "7"),
                ("redirect", "false"),
                ("append_name", "true"),
            ]),
            Step {
                body: ExpectBody::Raw(
                    "application/json",
                    br#"{"operation":"delete","torrent_id":41}"#.to_vec(),
                ),
                ..Step::json("POST", "/torrents/controltorrent", 200, tor(Value::Null))
            },
        ],
    )
    .await;
    let provider = replay.provider.as_ref();

    let status = provider.account_status().await.unwrap();

    assert!(status.premium);
    assert!(status.premium_until.is_some());

    let cache = provider.check_cache(&hits()).await.unwrap();

    assert!(
        matches!(&cache[0], CacheStatus::Hit { size: Some(430), files, .. } if files[0].size == 230)
    );
    assert_eq!(cache[1], CacheStatus::Miss);

    let id = provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::CachedOnly)
        .await
        .unwrap();
    let uploaded = provider
        .add(TorrentSource::File(UPLOAD), AddMode::AllowUncached)
        .await
        .unwrap();

    assert_eq!(uploaded.as_str(), "42");

    let pending = provider.poll(&id).await.unwrap();

    assert_eq!(pending.state, TorrentState::FetchingMetadata);
    assert_eq!(pending.hash.unwrap().as_str(), HASH);

    let ready = wait_for_torrent(provider, &id, WaitFor::Ready, Duration::from_secs(5))
        .await
        .unwrap();

    assert_eq!(ready.state, TorrentState::Ready);

    let selected = EpisodeFileSelector {
        season: None,
        episode: 2,
    }
    .select(&ready.files)
    .unwrap();

    provider
        .select_files(&ready, std::slice::from_ref(&selected.id))
        .await
        .unwrap();

    let link = provider.file_link(&id, &selected.id).await.unwrap();

    assert_eq!(link.url().as_str(), LINK);
    assert_eq!(format!("{link:?}"), "MediaLink([redacted])");

    provider.delete(&id).await.unwrap();
    replay.finish().await;
}

#[tokio::test]
async fn realdebrid_selects_ids_and_unrestricts_the_corresponding_link() {
    let details = |status, progress, selected: bool, links| {
        json!({
            "id": "T42", "hash": HASH, "filename": "Fixture Pack", "status": status, "progress": progress,
            "files": [
                {"id": 1, "path": "/Pack/Fixture - 01.mkv", "bytes": 200, "selected": 0},
                {"id": 2, "path": "/Pack/Fixture - 02.mkv", "bytes": 230, "selected": u8::from(selected)},
                {"id": 3, "path": "/Pack/Fixture - 03.mkv", "bytes": 240, "selected": u8::from(selected)}
            ],
            "links": links,
        })
    };
    let poll = |status, progress, selected, links| {
        Step::json(
            "GET",
            "/torrents/info/T42",
            200,
            details(status, progress, selected, links),
        )
    };
    let ready = || {
        poll(
            "downloaded",
            100,
            true,
            json!(["https://host.invalid/link/2", "https://host.invalid/link/3"]),
        )
    };

    let replay = Replay::start(
        ProviderKind::RealDebrid,
        vec![
            Step::json(
                "GET",
                "/user",
                200,
                json!({"type": "premium", "expiration": "2099-01-01T00:00:00.000Z"}),
            ),
            Step::json("POST", "/torrents/addMagnet", 201, json!({"id": "T42"}))
                .with_form(&[("magnet", MAGNET)]),
            Step {
                body: ExpectBody::Raw("application/x-bittorrent", UPLOAD.to_vec()),
                ..Step::json(
                    "PUT",
                    "/torrents/addTorrent",
                    201,
                    json!({"id": "Upload43"}),
                )
            },
            poll("waiting_files_selection", 0, false, json!([])),
            poll("waiting_files_selection", 0, false, json!([])),
            Step::empty("POST", "/torrents/selectFiles/T42", 204).with_form(&[("files", "2,3")]),
            Step::empty("POST", "/torrents/selectFiles/T42", 202).with_form(&[("files", "2,3")]),
            poll("downloading", 25, true, json!([])),
            poll("downloading", 25, true, json!([])),
            ready(),
            ready(),
            Step::json("POST", "/unrestrict/link", 200, json!({"download": LINK}))
                .with_form(&[("link", "https://host.invalid/link/3")]),
            Step::empty("DELETE", "/torrents/delete/T42", 204),
        ],
    )
    .await;
    let provider = replay.provider.as_ref();

    assert!(provider.account_status().await.unwrap().premium);
    assert_eq!(
        provider.check_cache(&hits()).await.unwrap(),
        [CacheStatus::Unsupported, CacheStatus::Unsupported]
    );

    let id = provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::AllowUncached)
        .await
        .unwrap();

    assert_eq!(
        provider
            .add(TorrentSource::File(UPLOAD), AddMode::AllowUncached)
            .await
            .unwrap()
            .as_str(),
        "Upload43"
    );
    assert!(matches!(
        wait_for_torrent(provider, &id, WaitFor::Ready, Duration::from_secs(5)).await,
        Err(DebridError::SelectionRequired { .. })
    ));

    let metadata = wait_for_torrent(provider, &id, WaitFor::Files, Duration::from_secs(5))
        .await
        .unwrap();

    assert_eq!(metadata.state, TorrentState::AwaitingFileSelection);
    assert_eq!(metadata.files[1].selected, Some(false));

    let target = EpisodeFileSelector {
        season: None,
        episode: 3,
    }
    .select(&metadata.files)
    .unwrap();
    let requested = [
        target.id.clone(),
        metadata.files[1].id.clone(),
        target.id.clone(),
    ];

    provider.select_files(&metadata, &requested).await.unwrap();
    provider.select_files(&metadata, &requested).await.unwrap();

    let active = provider.poll(&id).await.unwrap();

    assert_eq!(active.state, TorrentState::Downloading);
    assert_eq!(active.progress, Some(0.25));

    provider.select_files(&active, &requested).await.unwrap();

    let finished = provider.poll(&id).await.unwrap();

    assert_eq!(finished.state, TorrentState::Ready);
    assert_eq!(
        provider
            .file_link(&id, &target.id)
            .await
            .unwrap()
            .url()
            .as_str(),
        LINK
    );

    provider.delete(&id).await.unwrap();
    replay.finish().await;
}

#[tokio::test]
async fn alldebrid_flattens_magnet_files_and_unlocks_the_chosen_leaf() {
    let files = || {
        Step::json("POST", "/v4/magnet/files", 200, all(json!({"magnets": [{
        "id": "52",
        "files": [
            {"n": "Fixture - 01.mkv", "s": 210, "l": "https://alldebrid.invalid/f/1"},
            {"n": "Sub", "e": [{"n": "Fixture - 02.mkv", "s": 230, "l": "https://alldebrid.invalid/f/2"}]}
        ]
    }]}))).with_fields(&[("id[]", "52")])
    };
    let replay = Replay::start(ProviderKind::AllDebrid, vec![
        Step::json("GET", "/v4/user", 200, all(json!({"user": {"isPremium": true, "premiumUntil": 4070908800_i64}}))),
        Step::json("POST", "/v4/magnet/upload", 200, all(json!({"magnets": [{"id": 52, "ready": false}]})))
            .with_fields(&[("magnets[]", MAGNET)]),
        Step::json("POST", "/v4/magnet/upload/file", 200, all(json!({"files": [{"id": 53}]}))).with_upload("files[]"),
        Step::json("POST", "/v4.1/magnet/status", 200, all(json!({"magnets": {
            "id": 52, "filename": "Fixture Pack", "hash": HASH, "statusCode": 1, "downloaded": 110, "size": 440
        }}))).with_fields(&[("id", "52")]),
        Step::json("POST", "/v4.1/magnet/status", 200, all(json!({"magnets": [{
            "id": 52, "filename": "Fixture Pack", "hash": HASH, "statusCode": 4
        }]}))).with_fields(&[("id", "52")]),
        files(),
        files(),
        Step::json("POST", "/v4/link/unlock", 200, all(json!({"link": LINK})))
            .with_fields(&[("link", "https://alldebrid.invalid/f/2")]),
        Step::json("POST", "/v4/magnet/delete", 200, all(json!({"message": "deleted"})))
            .with_fields(&[("id", "52")]),
    ]).await;
    let provider = replay.provider.as_ref();

    assert!(provider.account_status().await.unwrap().premium);
    assert_eq!(
        provider.check_cache(&hits()).await.unwrap(),
        [CacheStatus::Unsupported, CacheStatus::Unsupported]
    );

    let id = provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::AllowUncached)
        .await
        .unwrap();

    assert_eq!(
        provider
            .add(TorrentSource::File(UPLOAD), AddMode::AllowUncached)
            .await
            .unwrap()
            .as_str(),
        "53"
    );

    let active = provider.poll(&id).await.unwrap();

    assert_eq!(active.state, TorrentState::Downloading);
    assert_eq!(active.progress, Some(0.25));

    let complete = provider.poll(&id).await.unwrap();
    let selected = EpisodeFileSelector {
        season: None,
        episode: 2,
    }
    .select(&complete.files)
    .unwrap();

    assert_eq!(selected.path, "Sub/Fixture - 02.mkv");

    provider
        .select_files(&complete, std::slice::from_ref(&selected.id))
        .await
        .unwrap();

    assert_eq!(
        provider
            .file_link(&id, &selected.id)
            .await
            .unwrap()
            .url()
            .as_str(),
        LINK
    );

    provider.delete(&id).await.unwrap();
    replay.finish().await;
}

#[tokio::test]
async fn premiumize_checks_cache_and_resolves_single_and_nested_files() {
    let poll = |state: &str, folder: Option<&str>, file: Option<&str>| {
        Step::json(
            "GET",
            "/transfer/list",
            200,
            json!({
                "status": "success", "transfers": [
                    {"id": "transfer-a", "name": "Fixture Pack", "status": state,
                        "folder_id": folder, "file_id": file, "progress": 0.6},
                    {"id": "transfer-b", "name": "Fixture", "status": "finished",
                        "folder_id": null, "file_id": "single", "progress": 1.0}
                ]
            }),
        )
    };
    let root_folder = || {
        Step::json("GET", "/folder/list", 200, json!({
        "status": "success", "content": [
            {"id": "sub-folder", "type": "folder", "name": "Sub"},
            {"id": "root-file", "type": "file", "name": "Fixture - 01.mkv", "size": 210, "link": LINK}
        ]
    })).with_query(&[("id", "root-folder")])
    };
    let sub_folder = || {
        Step::json("GET", "/folder/list", 200, json!({
        "status": "success", "content": [
            {"id": "sub-file", "type": "file", "name": "Fixture - 02.mkv", "size": 230, "link": LINK}
        ]
    })).with_query(&[("id", "sub-folder")])
    };

    let replay = Replay::start(ProviderKind::Premiumize, vec![
        Step::json("GET", "/account/info", 200, json!({
            "status": "success", "premium_until": 4070908800_i64, "limit_used": 0.4
        })),
        Step::json("POST", "/cache/check", 200, json!({
            "status": "success", "response": [true, false], "filename": ["Fixture Pack", null],
            "filesize": ["440", 0]
        })).with_form(&[("items[]", &hits()[0].magnet()), ("items[]", &hits()[1].magnet())]),
        Step::json("POST", "/transfer/create", 200, json!({"status": "success", "id": "transfer-a"}))
            .with_form(&[("src", MAGNET)]),
        Step::json("POST", "/transfer/create", 200, json!({"status": "success", "id": "transfer-b"})).with_upload("src"),
        poll("queued", None, None),
        poll("seeding", Some("root-folder"), None),
        root_folder(),
        sub_folder(),
        poll("seeding", Some("root-folder"), None),
        root_folder(),
        sub_folder(),
        poll("seeding", Some("root-folder"), None),
        Step::json("GET", "/item/details", 200, json!({
            "status": "success", "id": "single", "name": "Fixture.mkv", "size": 230, "link": LINK
        })).with_query(&[("id", "single")]),
        Step::json("POST", "/transfer/delete", 200, json!({"status": "success"})).with_form(&[("id", "transfer-a")]),
    ]).await;
    let provider = replay.provider.as_ref();

    let status = provider.account_status().await.unwrap();

    assert!(status.premium);
    assert_eq!(status.quota_used, Some(0.4));

    let cache = provider.check_cache(&hits()).await.unwrap();

    assert_eq!(
        cache,
        [
            CacheStatus::Hit {
                name: Some("Fixture Pack".into()),
                size: Some(440),
                files: Vec::new()
            },
            CacheStatus::Miss,
        ]
    );

    let id = provider
        .add(TorrentSource::Magnet(MAGNET), AddMode::AllowUncached)
        .await
        .unwrap();
    let uploaded = provider
        .add(TorrentSource::File(UPLOAD), AddMode::AllowUncached)
        .await
        .unwrap();

    assert_eq!(
        provider.poll(&id).await.unwrap().state,
        TorrentState::Queued
    );

    let ready = provider.poll(&id).await.unwrap();

    assert_eq!(ready.state, TorrentState::Ready);
    assert!(ready.hash.is_none());

    let selected = EpisodeFileSelector {
        season: None,
        episode: 2,
    }
    .select(&ready.files)
    .unwrap();

    assert_eq!(selected.path, "Sub/Fixture - 02.mkv");

    provider
        .select_files(&ready, std::slice::from_ref(&selected.id))
        .await
        .unwrap();

    assert_eq!(
        provider
            .file_link(&id, &selected.id)
            .await
            .unwrap()
            .url()
            .as_str(),
        LINK
    );
    assert_eq!(
        provider.poll(&uploaded).await.unwrap().files[0].id.as_str(),
        "single"
    );

    provider.delete(&id).await.unwrap();
    replay.finish().await;
}

#[test]
fn episode_selector_respects_season_and_ignores_non_video_and_samples() {
    let files = [
        torrent_file("next", "Fixture S02E03.mkv", 3_000),
        torrent_file("subtitle", "Fixture S02E02.ass", 200),
        torrent_file("sample", "Sample/Fixture S02E02 sample.mp4", 2_000),
        torrent_file("other", "Fixture S01E02.mkv", 3_000),
        torrent_file("absolute", "Fixture - 02.mkv", 4_000),
        torrent_file("right", "Fixture S02E02.MKV", 1_000),
    ];
    let selector = EpisodeFileSelector {
        season: Some(2),
        episode: 2,
    };

    assert_eq!(selector.select(&files).unwrap().id, FileId::new("right"));
    assert_eq!(selector.select(&[]), None);

    let unmatched = EpisodeFileSelector {
        episode: 9,
        ..selector
    };

    assert_eq!(unmatched.select(&files), None);
}

#[tokio::test]
async fn only_torbox_adds_cached_and_only_real_debrid_selects_every_video() {
    let mut answers = Vec::new();

    for kind in [
        ProviderKind::TorBox,
        ProviderKind::RealDebrid,
        ProviderKind::AllDebrid,
        ProviderKind::Premiumize,
    ] {
        let replay = Replay::start(kind, Vec::new()).await;

        answers.push((
            replay.provider.adds_only_cached(),
            replay.provider.selects_every_video(),
        ));
        replay.finish().await;
    }

    assert_eq!(
        answers,
        [(true, false), (false, true), (false, false), (false, false)]
    );
}
