use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use akaru_debrid::{ProviderKind, connect_at};
use akaru_ext_seanime::types::AnimeTorrent;
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use axum::{
    Json, Router,
    body::Bytes,
    http::StatusCode,
    routing::{get, post},
};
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
    streaming::{AnimeMedia, StreamingEpisode, StreamingError, StreamingProvider},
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
        movie: false,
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
    let episode = fixture_episode(2);

    assert!(matches!(
        convert(backend.as_ref(), account, MAGNET, &episode, false, false).await,
        Err(StreamingError::Debrid(
            akaru_debrid::DebridError::NotCached { .. }
        ))
    ));

    let stream = convert(backend.as_ref(), account, MAGNET, &episode, true, false)
        .await
        .unwrap();

    assert!(selected.load(Ordering::Relaxed));
    assert_eq!(stream.file.as_str(), "2");
    assert_eq!(stream.torrent.as_str(), "Fixture");
    assert_eq!(stream.size, 230);
    assert_eq!(stream.link.url().path(), "/from-debrid/02.mkv");

    server.abort();
}

fn fixture_provider(id: &str) -> StreamingProvider {
    StreamingProvider {
        id: id.into(),
        name: id.into(),
        revision: Uuid::new_v4(),
    }
}

#[test]
fn release_numeric_sorts_keep_unknowns_last_and_preserve_original_row_indices() {
    use super::{TorrentRelease, TorrentSort};
    let provider = fixture_provider("fixture");
    let row = |resolution: &str, size: &str, date: &str, seeders| {
        release(
            &provider,
            AnimeTorrent {
                name: "Skyline".to_owned(),
                resolution: resolution.into(),
                formatted_size: size.into(),
                date: date.into(),
                seeders,
                ..Default::default()
            },
        )
    };
    let rows = [
        row("1920x1080p", "1.5 GiB", "2024-12-01T10:00:00-03:00", 2),
        row("", "", "unknown", -1),
        row("4K", "950 MiB", "2024-12-01 11:00:00", 0),
        row("720p", "1.53GB", "Sun, 01 Dec 2024 15:00:00 +0000", 11),
        row("HD", "2 GiB", "1733169600000", 11),
    ];
    let order = |sort, ascending| TorrentRelease::sorted_indices(&rows, sort, ascending);
    assert_eq!(order(TorrentSort::Recommended, false), [0, 1, 2, 3, 4]);
    assert_eq!(order(TorrentSort::Seeders, false), [3, 4, 0, 2, 1]);
    assert_eq!(order(TorrentSort::Seeders, true), [2, 0, 3, 4, 1]);
    assert_eq!(order(TorrentSort::Date, true), [2, 0, 3, 4, 1]);
    assert_eq!(order(TorrentSort::Date, false), [4, 3, 0, 2, 1]);
    assert_eq!(order(TorrentSort::Size, true), [2, 3, 0, 4, 1]);
    assert_eq!(order(TorrentSort::Size, false), [4, 0, 3, 2, 1]);
    assert_eq!(order(TorrentSort::Resolution, false), [2, 0, 3, 4, 1]);
    assert_eq!(order(TorrentSort::Resolution, true), [3, 4, 0, 2, 1]);
    assert_eq!(rows[0].date, "2024-12-01");
    assert_eq!(rows[0].size_bytes, Some(1_610_612_736));
    assert_eq!(rows[1].size, "");
}

#[test]
fn release_normalization_only_shows_evidenced_badges_and_keeps_distinct_releases() {
    let provider = fixture_provider("fixture");
    let row = |hash: &str| {
        release(
            &provider,
            AnimeTorrent {
                name: "[NorthStar] Skyline - 02 [1080p] [HEVC] [Dual Audio] [Multi Subs].mkv"
                    .to_owned(),
                info_hash: hash.into(),
                size: 2_147_483_648,
                seeders: 3,
                is_best_release: true,
                ..Default::default()
            },
        )
    };
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let mut releases = vec![row(&a), row(&a.to_uppercase()), row(&b)];
    let mut unmarked = release(
        &provider,
        AnimeTorrent {
            name: "Skyline - 02.mkv".into(),
            ..Default::default()
        },
    );
    assert!(
        unmarked.audio.is_empty() && unmarked.subtitles.is_empty() && unmarked.codec.is_empty()
    );
    assert!(!unmarked.confirmed && !unmarked.best_release);
    unmarked.release_group = "NorthStar".into();
    unmarked.resolution_height = 1080;
    releases.push(unmarked);
    let key = SearchKey {
        profile: ProfileId::new("fixture"),
        providers: vec![provider.revision],
        anilist: 7,
        movie: false,
        episode: 2,
        query: TorrentQuery {
            best_only: true,
            release_group: "northstar".into(),
            resolution: "FHD".into(),
            ..Default::default()
        },
        preferred: provider.id.clone(),
        resolution: String::new(),
    };
    filter_and_rank(&mut releases, &key);
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0].episode, Some(2));
    assert_eq!(releases[0].size, "2.0 GiB");
    assert_eq!(releases[0].codec, "HEVC");
    assert_eq!(releases[0].audio, "Dual audio");
    assert_eq!(releases[0].subtitles, "Multi subs");
    assert!(!releases[0].confirmed);
    assert_eq!(releases[1].torrent.info_hash, b);
}

#[test]
fn release_provider_scopes_never_fall_back_to_unrelated_sources() {
    let available = || ["one", "two", "three"].map(fixture_provider).to_vec();
    let mut query = TorrentQuery {
        provider: Some("two".into()),
        additional_providers: ["two", "one", "one", "gone"].map(String::from).to_vec(),
        ..Default::default()
    };
    let mut subset = available();
    assert_eq!(query.select_providers(&mut subset).unwrap(), ["gone"]);
    assert_eq!(
        subset.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["one", "two"]
    );
    assert_eq!(query.additional_providers, ["gone", "one"]);
    query.provider = Some("gone".into());
    query.additional_providers.clear();
    assert!(matches!(
        query.select_providers(&mut available()),
        Err(StreamingError::ProviderUnavailable)
    ));
    assert!(matches!(
        query.select_providers(&mut Vec::new()),
        Err(StreamingError::NoTorrentProviders)
    ));
    query.provider = None;
    let mut all = available();
    assert!(query.select_providers(&mut all).unwrap().is_empty());
    assert_eq!(all.len(), 3);
}

fn fixture_episode(number: u32) -> StreamingEpisode {
    StreamingEpisode {
        media: AnimeMedia {
            id: 7,
            romaji_title: "Skyline".to_owned(),
            ..Default::default()
        },
        number,
    }
}

#[test]
fn automatic_playback_needs_episode_evidence_and_never_joins_an_ambiguous_batch() {
    let provider = fixture_provider("fixture");
    let mut episode = fixture_episode(2);
    let mut row = release(
        &provider,
        AnimeTorrent {
            name: "Skyline".into(),
            seeders: 8,
            ..Default::default()
        },
    );
    assert!(!row.automatic_candidate(&episode, false));
    row.episode = Some(3);
    assert!(!row.automatic_candidate(&episode, true));
    row.episode = Some(2);
    assert!(row.automatic_candidate(&episode, false));
    row.seeders = 0;
    assert!(!row.automatic_candidate(&episode, false));
    assert!(row.automatic_candidate(&episode, true));
    row.batch = true;
    assert!(!row.automatic_candidate(&episode, true));
    row.batch = false;
    row.episode = None;
    episode.number = 1;
    episode.media.format = "MOVIE".into();
    assert!(row.automatic_candidate(&episode, true));
}

#[test]
fn explicit_and_single_file_choices_guard_episode_identity_but_not_movie_titles() {
    use super::{check_file_episode, choose_file};
    let mut episode = fixture_episode(2);
    let file = |index, name: &str| TorrentFile {
        index,
        path: name.into(),
        bytes: 42,
    };
    let files = [
        file(3, "Skyline - 03.mkv"),
        file(9, "Skyline - 02 [1080p].mkv"),
    ];
    assert!(matches!(
        choose_file(&files[..1], &episode, None),
        Err(StreamingError::EpisodeMismatch)
    ));
    assert!(matches!(
        choose_file(&files, &episode, Some(3)),
        Err(StreamingError::EpisodeMismatch)
    ));
    assert_eq!(choose_file(&files, &episode, Some(9)).unwrap().index, 9);
    assert!(matches!(
        choose_file(&files, &episode, Some(1)),
        Err(StreamingError::FileRequired)
    ));
    assert!(matches!(
        check_file_episode("Archive/Skyline S01E03.mkv", &episode),
        Err(StreamingError::EpisodeMismatch)
    ));
    for path in [
        "Skyline [1080p].mkv",
        "Skyline (2024).mp4",
        "Skyline [9ACC2391].mkv",
        "Skyline.mkv",
        "Skyline - 14 (02).mkv",
    ] {
        assert!(check_file_episode(path, &episode).is_ok(), "{path}");
    }
    episode.media.format = "MOVIE".into();
    assert!(check_file_episode("Skyline - 03.mkv", &episode).is_ok());
}

#[tokio::test]
async fn timed_out_subsearch_keeps_its_successful_sibling() {
    use super::{Deadline, ProviderPage, provider_call};
    let timeout = provider_call(Deadline::now(), async {
        Err::<Vec<AnimeTorrent>, StreamingError>(StreamingError::Offline)
    })
    .await;
    assert!(matches!(timeout, Err(StreamingError::ProviderTimeout)));
    let found = ProviderPage::merge(
        Ok(vec![AnimeTorrent {
            name: "Skyline".into(),
            ..Default::default()
        }]),
        timeout,
    )
    .unwrap();
    assert!(found.partial);
    assert_eq!(found.rows[0].name, "Skyline");
    assert!(matches!(
        ProviderPage::merge(
            Err(StreamingError::ProviderTimeout),
            Err(StreamingError::ProviderUnavailable)
        ),
        Err(StreamingError::ProviderTimeout)
    ));
}

#[test]
fn empty_and_large_release_pages_remain_retryable_without_retaining_payloads() {
    use super::browse::cacheable;
    let provider = fixture_provider("fixture");
    let row = |size| {
        release(
            &provider,
            AnimeTorrent {
                name: "Skyline - 02.mkv".into(),
                link: "x".repeat(size),
                ..Default::default()
            },
        )
    };
    assert!(!cacheable(&[]));
    assert!(cacheable(&[row(32)]));
    assert!(!cacheable(&[row(512 * 1024)]));
    assert!(!cacheable(&[row(280 * 1024), row(280 * 1024)]));
}

#[test]
fn refreshing_a_search_bypasses_its_page_and_rejects_late_results() {
    use super::SearchCache;
    let provider = fixture_provider("fixture");
    let row = release(
        &provider,
        AnimeTorrent {
            name: "Skyline - 02.mkv".into(),
            ..Default::default()
        },
    );
    let key = SearchKey {
        profile: ProfileId::new("fixture"),
        providers: vec![provider.revision],
        anilist: 7,
        movie: false,
        episode: 2,
        query: TorrentQuery::default(),
        preferred: provider.id,
        resolution: String::new(),
    };
    let other = SearchKey {
        episode: 3,
        ..key.clone()
    };
    let mut cache = SearchCache::default();
    let (old, saved) = cache.lookup(&key, false);
    assert!(saved.is_none());
    cache.save(key.clone(), old, Arc::from([row.clone()]));
    cache.save(other.clone(), old, Arc::from([row.clone()]));
    let hit = cache.lookup(&key, false).1.unwrap();
    assert!(Arc::ptr_eq(&hit[0].torrent, &row.torrent));
    let (fresh, saved) = cache.lookup(&key, true);
    assert!(saved.is_none());
    assert!(cache.lookup(&other, false).1.is_some());
    cache.save(key.clone(), old, Arc::clone(&hit));
    assert!(cache.lookup(&key, false).1.is_none());
    cache.save(key.clone(), fresh, hit);
    assert!(cache.lookup(&key, false).1.is_some());
}
