use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_ids::{CatalogId, Dataset, Entry, EntryKind, EpisodeRule, EpisodeRuleKind, SeriesId};
use akaru_metadata::{
    AnimeMetadata, AnimeQuery, ArtworkOrigin, CountDiscrepancy, EpisodeMetadata,
    EpisodeMetadataProvider, FillerKind, LoadPolicy, MarkerKind, MetadataEndpoints, MetadataError,
    MetadataPipeline, ParentMetadata, ProviderRequirement, ProviderStage, SeriesCoordinate,
};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_store::Store;
use akaru_types::{AniListId, CreditlessKind, EpisodeRef, MalId, TmdbKey, TmdbKind, TvdbId};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};

const ZIP_RECORDING: &str = include_str!("fixtures/ani-zip-cowboy-bebop.json");
const SKIP_RECORDING: &str = include_str!("fixtures/aniskip-cowboy-bebop-1.json");
const FILLER_RECORDING: &str = include_str!("fixtures/filler-cowboy-bebop.html");

struct Server {
    base: String,
    task: JoinHandle<()>,
}

impl Server {
    async fn start(handler: impl Fn(&str) -> (u16, &'static str) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let handler = Arc::clone(&handler);

                tokio::spawn(async move {
                    let mut request = String::new();
                    let mut reader = BufReader::new(&mut socket);

                    reader.read_line(&mut request).await.unwrap();

                    let target = request.split_ascii_whitespace().nth(1).unwrap();
                    let (status, body) = handler(target);

                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).await.unwrap() == 0 || header == "\r\n" {
                            break;
                        }
                    }

                    let response = format!(
                        "HTTP/1.1 {status} fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len(),
                    );

                    socket.write_all(response.as_bytes()).await.unwrap();
                });
            }
        });

        Self { base, task }
    }

    fn endpoints(&self) -> MetadataEndpoints {
        MetadataEndpoints {
            ani_zip: format!("{}zip/", self.base),
            filler_list: format!("{}filler/", self.base),
            ani_skip: format!("{}skip/", self.base),
            tmdb: format!("{}tmdb/", self.base),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn client() -> ScopedClient {
    ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })
    .unwrap()
}

fn empty_index() -> Arc<akaru_ids::Index> {
    Arc::new(Dataset::new(Vec::new(), Vec::new()).index())
}

#[tokio::test]
async fn recorded_public_responses_merge_and_snapshots_survive_reopen() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let server = Server::start(move |target| {
        observed.fetch_add(1, Ordering::SeqCst);

        if target == "/zip/mappings?anilist_id=1" {
            (200, ZIP_RECORDING)
        } else if target == "/filler/cowboy-bebop" {
            (200, FILLER_RECORDING)
        } else if target.starts_with("/skip/1/1?") {
            assert!(target.contains("types=op&types=ed"));
            (200, SKIP_RECORDING)
        } else if target.starts_with("/skip/1/") {
            (404, "{}")
        } else {
            panic!("unexpected target {target}");
        }
    })
    .await;
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("metadata.redb");
    let store = Arc::new(Store::open(&database).unwrap());

    let pipeline = MetadataPipeline::standard(
        store,
        client(),
        empty_index(),
        server.endpoints(),
        String::new(),
    );
    let id = AniListId::new(1);
    let mut query = AnimeQuery::new(id);

    query.episode_count = Some(26);

    pipeline.set_tracked(id, true).unwrap();

    let loaded = pipeline
        .load(&query, LoadPolicy::PreferCache)
        .await
        .unwrap();
    let metadata = &loaded.cached.metadata;
    let episode = &metadata.episodes["1"];

    assert!(loaded.failures.is_empty());
    assert_eq!(metadata.titles["en"], "Cowboy Bebop");
    assert_eq!(metadata.links.mal, Some(MalId::new(1)));
    assert_eq!(metadata.offset, 1);
    assert_eq!(episode.title.as_deref(), Some("Asteroid Blues"));
    assert_eq!(episode.filler, Some(FillerKind::AnimeCanon));
    assert_eq!(episode.image_origin, Some(ArtworkOrigin::AniZip));
    assert_eq!(episode.markers[0].kind, MarkerKind::Opening);
    assert_eq!(episode.markers[0].start.as_millis(), 57_397);
    assert_eq!(episode.markers[1].kind, MarkerKind::Ending);
    assert_eq!(metadata.episodes["2"].image, metadata.banner);
    assert_eq!(
        metadata.episodes["2"].image_origin,
        Some(ArtworkOrigin::Banner)
    );
    assert!(loaded.cached.tracked);

    let count = calls.load(Ordering::SeqCst);

    assert_eq!(count, 28);

    let cached = pipeline
        .load(&query, LoadPolicy::PreferCache)
        .await
        .unwrap();

    assert_eq!(cached.cached.metadata, *metadata);
    assert_eq!(calls.load(Ordering::SeqCst), count);

    drop(pipeline);
    drop(server);

    let reopened = MetadataPipeline::new(
        Arc::new(Store::open(database).unwrap()),
        Duration::from_secs(60),
    );
    let persisted = reopened.load(&query, LoadPolicy::Offline).await.unwrap();

    assert_eq!(persisted.cached.metadata, *metadata);

    reopened.set_tracked(id, false).unwrap();

    assert!(
        matches!(reopened.load(&query, LoadPolicy::Offline).await, Err(MetadataError::MissingSnapshot(missing)) if missing == id)
    );
}

#[test]
fn normalization_uses_akaru_episode_count_rules_and_only_main_progress() {
    use CountDiscrepancy::{AniDbHasMore, AniListCountsEpisodeZero, AniListCountsSpecials, None};

    struct Case {
        movie: bool,
        count: u32,
        discrepancy: CountDiscrepancy,
        main_progress: u32,
        last_special_slot: Option<u32>,
    }

    for case in [
        Case {
            movie: false,
            count: 2,
            discrepancy: None,
            main_progress: 1,
            last_special_slot: Option::None,
        },
        Case {
            movie: false,
            count: 3,
            discrepancy: AniListCountsEpisodeZero,
            main_progress: 2,
            last_special_slot: Option::None,
        },
        Case {
            movie: false,
            count: 4,
            discrepancy: AniListCountsSpecials,
            main_progress: 1,
            last_special_slot: Some(3),
        },
        Case {
            movie: false,
            count: 1,
            discrepancy: AniDbHasMore,
            main_progress: 1,
            last_special_slot: Option::None,
        },
        Case {
            movie: true,
            count: 1,
            discrepancy: None,
            main_progress: 1,
            last_special_slot: Option::None,
        },
    ] {
        let mut query = AnimeQuery::new(AniListId::new(1));

        query.movie = case.movie;
        query.episode_count = Some(case.count);
        query.aired_episode_count = Some(1);

        let mut metadata = AnimeMetadata::from_query(&query);

        metadata.episode_count = if case.movie { 1 } else { 2 };
        for code in ["1", "S1", "S2", "OP1", "ED2"] {
            metadata
                .episodes
                .insert(code.to_owned(), EpisodeMetadata::default());
        }
        metadata.episodes.get_mut("1").unwrap().absolute_number = Some(13);
        metadata.normalize(&query);

        assert_eq!(metadata.offset, 12);
        assert_eq!(metadata.discrepancy, case.discrepancy);
        assert_eq!(metadata.episodes["1"].progress, Some(case.main_progress));
        assert_eq!(metadata.anilist_slot("S2"), case.last_special_slot);
        assert_eq!(metadata.episodes["S1"].progress, Option::None);
        assert_eq!(metadata.episodes["S2"].progress, Option::None);
        assert_eq!(metadata.episodes["OP1"].progress, Option::None);
        assert_eq!(
            metadata.episode_ref("OP1"),
            Some(EpisodeRef::Creditless {
                kind: CreditlessKind::Opening,
                index: 1
            })
        );
        assert_eq!(
            metadata.episode_ref("ED2"),
            Some(EpisodeRef::Creditless {
                kind: CreditlessKind::Ending,
                index: 2
            })
        );

        if case.movie {
            assert_eq!(metadata.episode_ref("1"), Some(EpisodeRef::Movie));
        } else {
            assert_eq!(metadata.episodes["2"].absolute_number, Some(14));
        }
        if case.discrepancy == AniListCountsEpisodeZero {
            assert_eq!(
                metadata.episode_ref("0"),
                Some(EpisodeRef::Main { number: 0 })
            );
            assert_eq!(metadata.episodes["0"].progress, Some(1));
            assert_eq!(metadata.anilist_slot("S1"), Some(1));
        }
    }
}

#[tokio::test]
async fn split_cours_use_index_coordinates_for_tmdb_stills_and_keep_credible_titles() {
    let server = Server::start(|target| match target {
        "/zip/mappings?anilist_id=2" => (200, r#"{
            "episodeCount":2,"titles":{"en":"Fixture Part Two"},
            "episodes":{"1":{"absoluteEpisodeNumber":13,"anidbTitle":"Episode 1","tvdbTitle":"TVDB title"},
            "2":{"anidbTitle":"AniDB title","tvdbTitle":"Other title"}},
            "mappings":{"anidb_id":5}
        }"#),
        "/tmdb/tv/9?api_key=fixture-key&append_to_response=credits" => (200, r#"{
            "name":"Fixture","credits":{"cast":[{"id":99,"name":"Fixture Performer","character":"Lead"}]}
        }"#),
        "/tmdb/tv/9/season/2?api_key=fixture-key" => (200, r#"{
            "episodes":[{"episode_number":13,"name":"TMDB title","still_path":"/still.jpg"}]
        }"#),
        "/filler/fixture-part-two" => (404, "{}"),
        _ => panic!("unexpected target {target}"),
    }).await;
    let dataset = Dataset::new(
        vec![Entry {
            ids: vec![
                CatalogId::AniDb(5),
                CatalogId::AniList(2),
                CatalogId::TvdbSeries(8),
                CatalogId::TmdbSeries(9),
            ],
            kind: EntryKind::Tv,
            tvdb_season: Some(2),
            tmdb_season: Some(2),
        }],
        vec![
            EpisodeRule {
                series: SeriesId::Tvdb(8),
                series_season: 2,
                anidb: 5,
                anidb_season: 1,
                kind: EpisodeRuleKind::SeasonDefault { offset: 12 },
            },
            EpisodeRule {
                series: SeriesId::Tmdb(9),
                series_season: 2,
                anidb: 5,
                anidb_season: 1,
                kind: EpisodeRuleKind::SeasonDefault { offset: 12 },
            },
        ],
    );

    let pipeline = MetadataPipeline::standard(
        Arc::new(Store::in_memory().unwrap()),
        client(),
        Arc::new(dataset.index()),
        server.endpoints(),
        "fixture-key".to_owned(),
    );
    let mut query = AnimeQuery::new(AniListId::new(2));

    query.banner = Some("https://example.test/banner.jpg".to_owned());

    let result = pipeline.load(&query, LoadPolicy::Refresh).await.unwrap();
    let metadata = result.cached.metadata;

    assert!(result.failures.is_empty());
    assert_eq!(metadata.offset, 12);
    assert_eq!(
        metadata.links.tmdb,
        Some(TmdbKey {
            id: 9,
            kind: TmdbKind::Tv
        })
    );
    assert!(
        metadata.episodes["1"]
            .series
            .contains(&SeriesCoordinate::Tvdb {
                id: TvdbId::new(8),
                season: 2,
                number: 13
            })
    );
    assert!(
        metadata.episodes["1"]
            .series
            .contains(&SeriesCoordinate::Tmdb {
                id: 9,
                season: 2,
                number: 13
            })
    );
    assert_eq!(metadata.episodes["1"].title.as_deref(), Some("TVDB title"));
    assert_eq!(
        metadata.episodes["1"].image_origin,
        Some(ArtworkOrigin::Tmdb)
    );
    assert_eq!(metadata.episodes["2"].title.as_deref(), Some("AniDB title"));
    assert_eq!(metadata.episodes["2"].image, metadata.banner);
    assert_eq!(metadata.people[0].role, "Lead");
}

#[tokio::test]
async fn parent_borrowing_keeps_child_identity_and_uses_special_offset() {
    let server = Server::start(|target| match target {
        "/zip/mappings?anilist_id=2" => (404, "{}"),
        "/zip/mappings?anilist_id=1" => (200, r#"{
            "mappings":{"anilist_id":1,"mal_id":8,"anidb_id":100},
            "episodes":{"S2":{"title":{"en":"Extra Story"},"absoluteEpisodeNumber":99,"anidbEid":30}}
        }"#),
        _ => panic!("unexpected target {target}"),
    }).await;
    let pipeline = MetadataPipeline::standard(
        Arc::new(Store::in_memory().unwrap()),
        client(),
        empty_index(),
        server.endpoints(),
        String::new(),
    );
    let mut query = AnimeQuery::new(AniListId::new(2));

    query.movie = true;
    query.parent = Some(ParentMetadata {
        id: AniListId::new(1),
        special_offset: 1,
    });

    let metadata = pipeline
        .load(&query, LoadPolicy::Refresh)
        .await
        .unwrap()
        .cached
        .metadata;
    let episode = &metadata.episodes["1"];

    assert_eq!(metadata.id, AniListId::new(2));
    assert_eq!(metadata.links.mal, None);
    assert_eq!(metadata.offset, 0);
    assert_eq!(episode.anidb_episode_id, None);
    assert_eq!(
        episode.borrowed_from,
        Some((AniListId::new(1), "S2".to_owned()))
    );
    assert_eq!(episode.title.as_deref(), Some("Extra Story"));
    assert_eq!(episode.progress, Some(1));
}

struct FixtureProvider {
    title: &'static str,
    failing: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

impl EpisodeMetadataProvider for FixtureProvider {
    fn name(&self) -> &str {
        "fixture"
    }

    fn apply<'a>(
        &'a self,
        _query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.failing.load(Ordering::SeqCst) {
                return Err(MetadataError::Status(503));
            }

            metadata.titles = BTreeMap::from([("en".to_owned(), self.title.to_owned())]);

            Ok(())
        })
    }
}

#[tokio::test]
async fn replacement_refreshes_stale_entries_and_returns_last_good_snapshot_on_failure() {
    let failing = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));

    let provider = |title| FixtureProvider {
        title,
        failing: Arc::clone(&failing),
        calls: Arc::clone(&calls),
    };
    let mut pipeline = MetadataPipeline::new(Arc::new(Store::in_memory().unwrap()), Duration::ZERO);
    let query = AnimeQuery::new(AniListId::new(12));

    pipeline
        .add_provider(
            ProviderStage::Episodes,
            ProviderRequirement::Required,
            provider("original"),
        )
        .unwrap();
    pipeline.set_tracked(query.id, true).unwrap();

    let original = pipeline
        .load(&query, LoadPolicy::PreferCache)
        .await
        .unwrap();

    assert_eq!(original.cached.metadata.titles["en"], "original");

    pipeline
        .replace_provider("fixture", provider("replacement"))
        .unwrap();

    let updated = pipeline
        .load(&query, LoadPolicy::PreferCache)
        .await
        .unwrap();

    assert_eq!(updated.cached.metadata.titles["en"], "replacement");

    failing.store(true, Ordering::SeqCst);

    let stale = pipeline.load(&query, LoadPolicy::Refresh).await.unwrap();

    assert!(stale.stale);
    assert_eq!(stale.cached.metadata.titles["en"], "replacement");
    assert!(matches!(
        stale.failures[0].error,
        MetadataError::Status(503)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        pipeline
            .snapshot(query.id)
            .unwrap()
            .unwrap()
            .metadata
            .titles["en"],
        "replacement"
    );
}

#[tokio::test]
async fn best_effort_sources_retain_cached_flags_and_markers_on_refresh_failure() {
    let failing = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&failing);
    let server = Server::start(move |target| {
        if target == "/zip/mappings?anilist_id=1" {
            return (
                200,
                r#"{
                "episodeCount":1,"episodes":{"1":{"title":{"en":"Asteroid Blues"}}},
                "titles":{"en":"Cowboy Bebop"},"mappings":{"mal_id":1}
            }"#,
            );
        }
        if observed.load(Ordering::SeqCst) {
            return (503, "{}");
        }
        if target.starts_with("/skip/1/1?") {
            return (200, SKIP_RECORDING);
        }
        if target == "/filler/cowboy-bebop" {
            return (200, FILLER_RECORDING);
        }

        panic!("unexpected target {target}");
    })
    .await;
    let pipeline = MetadataPipeline::standard(
        Arc::new(Store::in_memory().unwrap()),
        client(),
        empty_index(),
        server.endpoints(),
        String::new(),
    );
    let query = AnimeQuery::new(AniListId::new(1));

    pipeline.set_tracked(query.id, true).unwrap();

    let first = pipeline.load(&query, LoadPolicy::Refresh).await.unwrap();

    assert_eq!(first.cached.metadata.episodes["1"].markers.len(), 2);

    failing.store(true, Ordering::SeqCst);

    let refreshed = pipeline.load(&query, LoadPolicy::Refresh).await.unwrap();

    assert!(!refreshed.stale);
    assert_eq!(refreshed.failures.len(), 2);
    assert_eq!(refreshed.cached.metadata, first.cached.metadata);
    assert_eq!(
        pipeline.snapshot(query.id).unwrap().unwrap().metadata,
        first.cached.metadata
    );
}

#[tokio::test]
async fn tmdb_season_metadata_maps_fields_and_caches_in_store() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let server = Server::start(move |target| {
        if target == "/tmdb/tv/44/season/2?api_key=fixture-key" {
            observed.fetch_add(1, Ordering::SeqCst);
            return (
                200,
                r#"{
                    "name": "The Storm Gate",
                    "overview": "Season two journeys beyond the northern barrier.",
                    "air_date": "2024-04-06",
                    "poster_path": "/season2.jpg",
                    "episodes": [
                        {"episode_number": 1, "name": "Gatefall"},
                        {"episode_number": 2, "name": "Signal"}
                    ]
                }"#,
            );
        }

        panic!("unexpected target {target}");
    })
    .await;
    let pipeline = MetadataPipeline::standard(
        Arc::new(Store::in_memory().unwrap()),
        client(),
        empty_index(),
        server.endpoints(),
        "fixture-key".to_owned(),
    );

    let season = pipeline
        .load_tmdb_season(44, 2, LoadPolicy::PreferCache)
        .await
        .unwrap()
        .unwrap();
    let cached = pipeline
        .load_tmdb_season(44, 2, LoadPolicy::PreferCache)
        .await
        .unwrap()
        .unwrap();
    let offline = pipeline
        .load_tmdb_season(44, 2, LoadPolicy::Offline)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(season.title.as_deref(), Some("The Storm Gate"));
    assert_eq!(
        season.overview.as_deref(),
        Some("Season two journeys beyond the northern barrier.")
    );
    assert_eq!(
        season.poster.as_deref(),
        Some("https://image.tmdb.org/t/p/w500/season2.jpg")
    );
    assert_eq!(season.year, Some(2024));
    assert_eq!(season.air_date.as_deref(), Some("2024-04-06"));
    assert_eq!(season.episode_count, Some(2));
    assert_eq!(cached, season);
    assert_eq!(offline, season);
}
