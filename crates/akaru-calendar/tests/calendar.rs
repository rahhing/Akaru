use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_calendar::{
    CalendarEntry, CalendarQuery, CalendarSource, CalendarSourceKind, DubEndpoints, FeedCache,
    ReleaseFilter, ReleaseFlags, ReleaseKind, RockinChaosDubSource, TimeRange, TrackedTitle,
    merge_and_filter, parse_dub_feeds,
};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_store::Store;
use akaru_types::{AniListId, ArtworkSet, Timestamp, TitleKey, TmdbKey, TmdbKind};
use axum::{
    Router,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use tokio::net::TcpListener;

const SCHEDULE_FIXTURE: &[u8] = include_bytes!("fixtures/dub-schedule.json");
const FEED_FIXTURE: &[u8] = include_bytes!("fixtures/dub-episode-feed.json");

fn ts(seconds: i64) -> Timestamp {
    Timestamp::from_unix_millis(seconds * 1000)
}

fn tracked(id: u32) -> TrackedTitle {
    let id = AniListId::new(id);

    TrackedTitle {
        title_key: TitleKey::AniList(id),
        anilist_id: Some(id),
        mal_id: None,
        title: None,
        artwork: ArtworkSet::default(),
        episode_count: None,
        is_movie: false,
    }
}

fn entry(
    anilist_id: Option<u32>,
    title: &str,
    episode: u32,
    seconds: i64,
    kind: ReleaseKind,
    delayed: bool,
) -> CalendarEntry {
    CalendarEntry {
        title_key: anilist_id.map(|id| TitleKey::AniList(AniListId::new(id))),
        anilist_id: anilist_id.map(AniListId::new),
        mal_id: None,
        title: title.to_owned(),
        episode_number: episode,
        total_episodes: Some(12),
        air_time: ts(seconds),
        release_kind: kind,
        flags: ReleaseFlags::default(),
        delayed,
        artwork: ArtworkSet::default(),
        source: match kind {
            ReleaseKind::Sub => CalendarSourceKind::AniListAiring,
            ReleaseKind::Dub => CalendarSourceKind::RockinChaosDub,
            ReleaseKind::Recording => CalendarSourceKind::LiveTv,
        },
        is_movie: false,
    }
}

#[test]
fn parses_rockinchaos_fixtures_with_feed_precedence_and_indefinite_delays() {
    let (entries, delayed_indefinitely) =
        parse_dub_feeds(SCHEDULE_FIXTURE, FEED_FIXTURE, &[]).unwrap();

    assert_eq!(delayed_indefinitely, 1);
    assert!(entries.iter().any(|item| {
        item.anilist_id == Some(AniListId::new(152677))
            && item.episode_number == 8
            && item.title == "The Detective Is Already Dead Season 2"
            && item.release_kind == ReleaseKind::Dub
    }));
    assert!(entries.iter().any(|item| {
        item.anilist_id == Some(AniListId::new(152677))
            && item.episode_number == 13
            && item.flags.finale
    }));
}

#[test]
fn parses_delayed_dub_flag_and_tracks_matching() {
    let schedule = br#"[{
        "id": 999,
        "idMal": 888,
        "title": { "english": "Delayed Show", "romaji": "Delayed Show" },
        "format": "TV",
        "episodes": 12,
        "airingSchedule": {
            "nodes": [
                { "episode": 1, "airingAt": 1797354000, "delayed": true },
                { "episode": 2, "airingAt": 1797958800, "delayed": false }
            ]
        }
    }]"#;
    let feed = br#"[{
        "id": 999,
        "idMal": 888,
        "format": "TV",
        "episode": { "aired": 1, "airedAt": "2026-12-10T10:00:00Z" }
    }]"#;

    let tracked = vec![TrackedTitle {
        title_key: TitleKey::AniList(AniListId::new(999)),
        anilist_id: Some(AniListId::new(999)),
        mal_id: None,
        title: Some("Tracked Delayed Show".to_owned()),
        artwork: ArtworkSet::default(),
        episode_count: Some(12),
        is_movie: false,
    }];

    let (entries, delayed_indefinitely) = parse_dub_feeds(schedule, feed, &tracked).unwrap();

    assert_eq!(delayed_indefinitely, 0);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].episode_number, 1);
    assert_eq!(entries[0].title, "Tracked Delayed Show");
    assert!(entries[0].flags.premiere);
    assert!(!entries[0].delayed);
    assert_eq!(entries[1].episode_number, 2);
    assert!(!entries[1].delayed);

    let (schedule_only, _) = parse_dub_feeds(schedule, b"[]", &tracked).unwrap();

    assert!(schedule_only[0].delayed);
}

#[test]
fn dub_matching_uses_authoritative_ids() {
    let none = [tracked(999)];
    let (entries, _) = parse_dub_feeds(SCHEDULE_FIXTURE, FEED_FIXTURE, &none).unwrap();

    assert!(entries.is_empty());

    let mut other = tracked(999);

    other.mal_id = Some(akaru_types::MalId::new(21));

    let (entries, _) = parse_dub_feeds(SCHEDULE_FIXTURE, FEED_FIXTURE, &[other]).unwrap();

    assert!(entries.is_empty());
}

#[test]
fn merge_and_filter_covers_all_modes_and_unmatched_entries() {
    let mut unmatched_tmdb = entry(None, "Severance", 4, 1_797_300_000, ReleaseKind::Sub, false);

    unmatched_tmdb.title_key = Some(TitleKey::Tmdb(TmdbKey {
        id: 95396,
        kind: TmdbKind::Tv,
    }));
    unmatched_tmdb.source = CalendarSourceKind::TmdbTv;

    let unmatched_raw = entry(
        None,
        "Original Special",
        1,
        1_797_400_000,
        ReleaseKind::Dub,
        true,
    );

    let items = vec![
        entry(
            Some(21),
            "ONE PIECE",
            1164,
            1_797_100_000,
            ReleaseKind::Sub,
            false,
        ),
        entry(
            Some(21),
            "ONE PIECE",
            1164,
            1_797_200_000,
            ReleaseKind::Dub,
            true,
        ),
        entry(
            Some(200),
            "Dub Only Show",
            5,
            1_797_250_000,
            ReleaseKind::Dub,
            false,
        ),
        unmatched_tmdb,
        unmatched_raw,
    ];

    let both = merge_and_filter(items.clone(), |entry| entry, None, ReleaseFilter::Both);

    assert_eq!(both.len(), 5);

    let prefer_sub = merge_and_filter(items.clone(), |entry| entry, None, ReleaseFilter::PreferSub);

    assert_eq!(prefer_sub.len(), 4);
    assert!(
        !prefer_sub
            .iter()
            .any(|e| e.anilist_id == Some(AniListId::new(21)) && e.release_kind == ReleaseKind::Dub)
    );
    assert!(
        prefer_sub.iter().any(
            |e| e.anilist_id == Some(AniListId::new(200)) && e.release_kind == ReleaseKind::Dub
        )
    );

    let prefer_dub = merge_and_filter(items.clone(), |entry| entry, None, ReleaseFilter::PreferDub);

    assert_eq!(prefer_dub.len(), 4);
    assert!(
        !prefer_dub
            .iter()
            .any(|e| e.anilist_id == Some(AniListId::new(21)) && e.release_kind == ReleaseKind::Sub)
    );
    assert!(
        prefer_dub
            .iter()
            .any(|e| e.anilist_id == Some(AniListId::new(21))
                && e.release_kind == ReleaseKind::Dub
                && e.delayed)
    );
    assert!(prefer_dub.iter().any(|e| e.title == "Severance"));

    let sub_only = merge_and_filter(items.clone(), |entry| entry, None, ReleaseFilter::SubOnly);

    assert_eq!(sub_only.len(), 2);
    assert!(sub_only.iter().all(|e| e.release_kind == ReleaseKind::Sub));

    let dub_only = merge_and_filter(items, |entry| entry, None, ReleaseFilter::DubOnly);

    assert_eq!(dub_only.len(), 3);
    assert!(dub_only.iter().all(|e| e.release_kind == ReleaseKind::Dub));
}

#[test]
fn preference_is_per_title_across_episode_numbers() {
    let (mut entries, _) = parse_dub_feeds(
        SCHEDULE_FIXTURE,
        FEED_FIXTURE,
        &[tracked(21), tracked(152677)],
    )
    .unwrap();
    let range = TimeRange::new(ts(1_797_354_000), ts(1_797_428_000));

    entries.push(entry(
        Some(21),
        "ONE PIECE",
        1168,
        1_797_354_001,
        ReleaseKind::Sub,
        false,
    ));

    let both = merge_and_filter(
        entries.clone(),
        |entry| entry,
        Some(range),
        ReleaseFilter::Both,
    );
    let prefer_sub = merge_and_filter(
        entries.clone(),
        |entry| entry,
        Some(range),
        ReleaseFilter::PreferSub,
    );
    let prefer_dub = merge_and_filter(
        entries,
        |entry| entry,
        Some(range),
        ReleaseFilter::PreferDub,
    );

    assert_eq!(both.len(), 3);
    assert_eq!(
        prefer_sub
            .iter()
            .map(|entry| entry.episode_number)
            .collect::<Vec<_>>(),
        [1168, 9]
    );
    assert_eq!(
        prefer_dub
            .iter()
            .map(|entry| entry.episode_number)
            .collect::<Vec<_>>(),
        [1164, 9]
    );
}

#[test]
fn merge_and_filter_respects_half_open_time_range_boundaries() {
    let range = TimeRange::new(ts(1_797_000_000), ts(1_797_200_000));
    let items = vec![
        entry(Some(1), "Before", 1, 1_796_999_999, ReleaseKind::Sub, false),
        entry(
            Some(2),
            "AtStart",
            1,
            1_797_000_000,
            ReleaseKind::Sub,
            false,
        ),
        entry(Some(3), "Inside", 1, 1_797_100_000, ReleaseKind::Dub, false),
        entry(Some(4), "AtEnd", 1, 1_797_200_000, ReleaseKind::Sub, false),
    ];

    let filtered = merge_and_filter(items, |entry| entry, Some(range), ReleaseFilter::Both);
    let titles: Vec<_> = filtered.iter().map(|item| item.title.as_str()).collect();

    assert_eq!(titles, vec!["AtStart", "Inside"]);
}

#[tokio::test]
async fn dub_source_caches_with_etag_and_serves_offline() {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_schedule = hits.clone();

    let app = Router::new()
        .route(
            "/dub-schedule.json",
            get(move |headers: HeaderMap| {
                let hits = hits_schedule.clone();
                async move {
                    let previous = hits.fetch_add(1, Ordering::SeqCst);

                    if previous >= 2 {
                        return (StatusCode::OK, "broken JSON").into_response();
                    }

                    if headers
                        .get(header::IF_NONE_MATCH)
                        .is_some_and(|v| v == "\"v1\"")
                        && headers.get(header::IF_MODIFIED_SINCE).is_some()
                    {
                        return StatusCode::NOT_MODIFIED.into_response();
                    }

                    (
                        StatusCode::OK,
                        [
                            (header::ETAG, HeaderValue::from_static("\"v1\"")),
                            (
                                header::LAST_MODIFIED,
                                HeaderValue::from_static("Wed, 10 Dec 2026 00:00:00 GMT"),
                            ),
                        ],
                        SCHEDULE_FIXTURE,
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/dub-episode-feed.json",
            get(|| async move { (StatusCode::OK, FEED_FIXTURE) }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let store = Arc::new(Store::in_memory().unwrap());
    let client = ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })
    .unwrap();
    let endpoints = DubEndpoints {
        schedule_url: format!("http://{addr}/dub-schedule.json"),
        feed_url: format!("http://{addr}/dub-episode-feed.json"),
    };

    let cache = FeedCache::new(store.clone(), client.clone(), Duration::from_secs(3600));
    let source = RockinChaosDubSource::new(cache.clone(), endpoints.clone(), true);
    let query = CalendarQuery {
        tracked: vec![tracked(21), tracked(152677)],
        ..CalendarQuery::default()
    };

    let (first, parallel) = tokio::join!(source.fetch(&query), source.fetch(&query));

    let first = first.unwrap();
    let parallel = parallel.unwrap();

    assert_eq!(first.entries, parallel.entries);
    assert!(!first.entries.is_empty());
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let empty = source.fetch(&CalendarQuery::default()).await.unwrap();

    assert!(empty.entries.is_empty());

    let second = source.fetch(&query).await.unwrap();

    assert!(second.from_cache);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let forced = source
        .fetch(&CalendarQuery {
            force_refresh: true,
            ..query.clone()
        })
        .await
        .unwrap();

    assert!(forced.from_cache);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let mut stale = cache.read_feed(&endpoints.schedule_url).unwrap().unwrap();

    stale.fetched_at = ts(1_750_000_000);
    cache.write_feed(&endpoints.schedule_url, &stale).unwrap();

    let revalidated = source.fetch(&query).await.unwrap();

    assert!(!revalidated.from_cache);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert_eq!(revalidated.entries, first.entries);

    cache.write_feed(&endpoints.schedule_url, &stale).unwrap();

    let failed = source.fetch(&query).await.unwrap();
    let backed_off = source.fetch(&query).await.unwrap();

    assert!(failed.from_cache);
    assert_eq!(failed.entries, first.entries);
    assert_eq!(backed_off.entries, failed.entries);
    assert_eq!(hits.load(Ordering::SeqCst), 3);
    assert_eq!(
        cache.read_feed(&endpoints.schedule_url).unwrap().unwrap(),
        stale
    );

    let offline_source = RockinChaosDubSource::new(
        FeedCache::new(store, client, Duration::from_secs(3600)),
        endpoints,
        false,
    );
    let offline = offline_source.fetch(&query).await.unwrap();

    assert!(offline.from_cache);
    assert_eq!(offline.entries.len(), first.entries.len());
}
