use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use axum::{
    Json, Router,
    body::Bytes,
    http::StatusCode,
    routing::{get, post},
};
use satra_debrid::{ProviderKind, connect_at};
use satra_ext_seanime::types::AnimeTorrent;
use satra_net::{AddressPolicy, ClientProfile, ScopedClient};
use satra_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use serde_json::json;
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use super::{
    BatchFilter, SearchKey, TorrentFile, TorrentQuery, convert, filter_and_rank, release,
    select_torrent_file,
};
use crate::{
    DebridProvider, ProfileId,
    streaming::{StreamingError, StreamingProvider},
};

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

#[test]
fn ranks_seeded_episode_releases_and_applies_filters() {
    let provider = StreamingProvider {
        id: "fixture".to_owned(),
        name: "Fixture".to_owned(),
        revision: Uuid::nil(),
    };
    let mut key = SearchKey {
        profile: ProfileId::new("fixture"),
        providers: vec![provider.revision],
        anilist: 7,
        episode: 2,
        query: TorrentQuery::default(),
        preferred: provider.id.clone(),
        resolution: "720p".to_owned(),
    };
    let create = |name: &str, resolution: &str, number, batch, seeders| {
        release(
            &provider,
            AnimeTorrent {
                name: name.to_owned(),
                resolution: resolution.to_owned(),
                release_group: "North Star".to_owned(),
                episode_number: number,
                is_batch: batch,
                seeders,
                ..Default::default()
            },
        )
    };
    let mut releases = vec![
        create("Missing seeds", "2160p", 2, false, 0),
        create("Single HD", "1080p", 2, false, 20),
        create("Single preferred", "720p", 2, false, 10),
        create("Next episode", "720p", 3, false, 100),
        create("Batch", "720p", 0, true, 50),
    ];

    filter_and_rank(&mut releases, &key);

    assert_eq!(
        releases
            .iter()
            .map(|release| release.name.as_str())
            .collect::<Vec<_>>(),
        ["Single preferred", "Batch", "Single HD", "Missing seeds"]
    );

    key.query = TorrentQuery {
        batch: BatchFilter::Batches,
        resolution: "720".to_owned(),
        release_group: "north star".to_owned(),
        ..TorrentQuery::default()
    };

    filter_and_rank(&mut releases, &key);

    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].name, "Batch");
}

#[test]
fn chooses_the_episode_file_without_falling_back_to_another_episode() {
    let create = |index, name: &str, bytes| TorrentFile {
        index,
        path: PathBuf::from(name),
        bytes,
    };
    let files = [
        create(0, "Skyline - 01.mkv", 1024),
        create(3, "Skyline - 02.mkv", 768),
        create(4, "Skyline - 02 sample.mp4", 2048),
        create(5, "Skyline - 03.mkv", 1024),
    ];

    assert_eq!(select_torrent_file(&files, 2).unwrap().index, 3);
    assert!(select_torrent_file(&files, 4).is_none());
}

#[tokio::test]
async fn debrid_batch_conversion_selects_and_unrestricts_the_correct_file() {
    let selected = Arc::new(AtomicBool::new(false));
    let mock = Router::new()
        .route("/torrents/addMagnet", post(|body: Bytes| async move {
            assert_eq!(url::form_urlencoded::parse(&body).next().unwrap().1, MAGNET);

            (StatusCode::CREATED, Json(json!({ "id": "Fixture" })))
        }))
        .route("/torrents/info/Fixture", get({
            let selected = selected.clone();

            move || {
                let ready = selected.load(Ordering::Relaxed);

                async move {
                    Json(json!({
                        "id": "Fixture",
                        "filename": "Skyline Pack",
                        "status": if ready { "downloaded" } else { "waiting_files_selection" },
                        "progress": if ready { 100 } else { 0 },
                        "files": [
                            {"id": 1, "path": "Skyline - 01.mkv", "bytes": 200, "selected": u8::from(ready)},
                            {"id": 2, "path": "Skyline - 02.mkv", "bytes": 230, "selected": u8::from(ready)}
                        ],
                        "links": if ready { vec!["https://fixture.invalid/file1", "https://fixture.invalid/file2"] } else { vec![] }
                    }))
                }
            }
        }))
        .route("/torrents/selectFiles/Fixture", post({
            let selected = selected.clone();

            move |body: Bytes| async move {
                assert_eq!(url::form_urlencoded::parse(&body).next().unwrap().1, "1,2");

                selected.store(true, Ordering::Relaxed);

                StatusCode::NO_CONTENT
            }
        }))
        .route("/unrestrict/link", post(|body: Bytes| async move {
            assert_eq!(url::form_urlencoded::parse(&body).next().unwrap().1, "https://fixture.invalid/file2");

            Json(json!({ "download": "https://fixture.invalid/from-debrid/02.mkv?sig=temporary" }))
        }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();

    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let secrets = Arc::new(MemorySecretStore::default());
    let id = SecretId::new("debrid/fixture").unwrap();

    secrets
        .set(&id, &SecretValue::new(b"fixture".to_vec()))
        .unwrap();

    let client = ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..Default::default()
    })
    .unwrap();
    let backend = connect_at(ProviderKind::RealDebrid, client, secrets, id, url);
    let account = DebridProvider::RealDebrid;

    assert!(matches!(
        convert(backend.as_ref(), account, MAGNET, 2, false, false).await,
        Err(StreamingError::Debrid(
            satra_debrid::DebridError::NotCached { .. }
        ))
    ));

    let stream = convert(backend.as_ref(), account, MAGNET, 2, true, false)
        .await
        .unwrap();

    assert!(selected.load(Ordering::Relaxed));
    assert_eq!(stream.file.as_str(), "2");
    assert_eq!(stream.torrent.as_str(), "Fixture");
    assert_eq!(stream.size, 230);
    assert_eq!(stream.link.url().path(), "/from-debrid/02.mkv");

    server.abort();
}
