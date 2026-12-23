use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use akaru_calendar::{
    CalendarError, FeedCache, PopularEndpoints, PopularKind, PopularSource, TimeRange,
};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient, akaru_user_agent};
use akaru_store::Store;
use akaru_types::Timestamp;
use axum::{
    Router,
    http::{HeaderMap, Uri, header},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::net::TcpListener;

const SERIES: &str = "/series/top.json";
const YEAR: &str = "/movie/year/genre=2096.json";
const NEXT: &str = "/movie/year/genre=2097.json";
const TOP: &str = "/movie/top.json";
const START: &str = "2096-08-01T00:00:00.000Z";
const END: &str = "2096-09-01T00:00:00.000Z";

fn timestamp(date: &str) -> Timestamp {
    let time = OffsetDateTime::parse(date, &Rfc3339).unwrap();

    Timestamp::from_unix_millis(time.unix_timestamp() * 1000)
}

fn august() -> TimeRange {
    TimeRange::new(timestamp(START), timestamp(END))
}

#[derive(Default)]
struct Server {
    responses: BTreeMap<&'static str, String>,
    hits: BTreeMap<String, usize>,
}

struct Fixture {
    server: Arc<Mutex<Server>>,
    cache: FeedCache,
    endpoints: PopularEndpoints,
}

impl Fixture {
    async fn start() -> Self {
        let server = Arc::new(Mutex::new(Server::default()));
        let requests = server.clone();
        let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
            let requests = requests.clone();

            async move {
                assert_eq!(headers[header::USER_AGENT], akaru_user_agent());

                let mut server = requests.lock();

                *server.hits.entry(uri.path().to_owned()).or_default() += 1;
                server
                    .responses
                    .get(uri.path())
                    .cloned()
                    .unwrap_or_else(|| r#"{"metas":[]}"#.to_owned())
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            max_body_bytes: 64 * 1024,
            ..ClientProfile::default()
        })
        .unwrap();
        let cache = FeedCache::new(
            Arc::new(Store::in_memory().unwrap()),
            client,
            Duration::ZERO,
        );

        Self {
            server,
            cache,
            endpoints: PopularEndpoints {
                catalog_url: format!("http://{addr}"),
            },
        }
    }

    fn set(&self, path: &'static str, metas: Value) {
        self.server
            .lock()
            .responses
            .insert(path, json!({"metas":metas}).to_string());
    }

    fn hits(&self, path: &str) -> usize {
        self.server
            .lock()
            .hits
            .get(path)
            .copied()
            .unwrap_or_default()
    }

    fn source(&self, online: bool) -> PopularSource {
        PopularSource::new(self.cache.clone(), self.endpoints.clone(), online)
    }

    fn age(&self, path: &str, hours: i64) {
        let url = format!("{}{path}", self.endpoints.catalog_url);
        let mut feed = self.cache.read_feed(&url).unwrap().unwrap();

        feed.fetched_at =
            Timestamp::from_unix_millis(Timestamp::now().unix_millis() - hours * 3_600_000);
        self.cache.write_feed(&url, &feed).unwrap();
    }
}

#[tokio::test]
async fn filters_and_groups_each_season_by_utc_day_within_the_half_open_range() {
    let fixture = Fixture::start().await;
    let videos = json!([
        {"season":0,"episode":1,"released":START},
        {"season":1,"episode":3,"released":"2096-08-01T13:00:00Z","name":"Third"},
        {"season":1,"episode":1,"released":START,"thumbnail":"first.jpg"},
        {"season":1,"episode":2,"released":"2096-08-02T00:30:00+02:00"},
        {"season":1,"episode":4,"released":"2096-08-02T04:00:00Z","name":"Fourth"},
        {"season":2,"episode":1,"released":"2096-08-02T05:00:00Z"},
        {"season":2,"episode":2,"released":END},
        {"season":2,"episode":3,"released":"unknown"},
        {"season":2,"episode":4}
    ]);

    fixture.set(SERIES, json!([
        {"id":"tt1","name":" Grouped ","genres":["Animation"],"country":"Canada","videos":videos,
        "imdbRating":"8.6","poster":"cover.jpg","background":"wide.jpg","popularity":2.5},
        {"id":"tt2","name":"Anime","genres":["Animation"],"country":"Canada, Japan","videos":videos},
        {"id":"tt3","name":"News","genres":["News"],"videos":videos},
        {"id":"tt4","name":"Talk","genres":["Talk-Show"],"videos":videos},
        {"id":"tt5","name":"  ","videos":videos},
        {"id":"invalid","name":"Invalid","videos":videos}
    ]));
    fixture.set(YEAR, json!([
        {"id":"tt6","name":"Movie","country":"Japan","genres":["Drama"],"released":START,"popularity":3.1},
        {"id":"tt7","name":"Anime","country":"Japan","genres":["Animation"],"released":START},
        {"id":"tt8","name":"Missing date"},
        {"id":"tt9","name":"Invalid date","released":"2096-08-40T00:00:00Z"}
    ]));

    let result = fixture.source(true).fetch(august(), false).await.unwrap();

    assert_eq!(result.releases.len(), 4);

    let movie = &result.releases[0];

    assert_eq!(movie.kind, PopularKind::Movie);
    assert_eq!(movie.rank, 1);
    assert!(movie.day_only);
    assert_eq!(movie.air_time, timestamp(START));
    assert_eq!(
        (movie.season, movie.first_episode, movie.rating),
        (None, None, None)
    );

    let show = &result.releases[1];

    assert_eq!(show.title, "Grouped");
    assert_eq!(show.kind, PopularKind::Show);
    assert_eq!(show.rank, 2);
    assert_eq!(show.rating, Some(8.6));
    assert!(!show.day_only);
    assert_eq!(show.air_time, timestamp(START));
    assert_eq!(show.season, Some(1));
    assert_eq!((show.first_episode, show.last_episode), (Some(1), Some(3)));
    assert_eq!(show.episode_title, None);
    assert_eq!(show.still.as_deref(), Some("first.jpg"));
    assert_eq!(show.poster.as_deref(), Some("cover.jpg"));
    assert_eq!(show.backdrop.as_deref(), Some("wide.jpg"));
    assert_eq!(result.releases[2].episode_title.as_deref(), Some("Fourth"));
    assert_eq!(result.releases[3].season, Some(2));
    assert_eq!(result.releases[3].last_episode, Some(1));
}

#[tokio::test]
async fn limits_distinct_titles_after_filtering_and_combines_popularity_across_lists() {
    let fixture = Fixture::start().await;
    let series: Vec<_> = (1..=34).map(|id| json!({
        "id":format!("tt{id}"), "name":"Show", "popularity":id,
        "videos":[{"season":1,"episode":1,"released":if id == 34 { END } else { START }},
                  {"season":1,"episode":2,"released":if id == 34 { END } else { "2096-08-08T00:00:00Z" }}]
    })).collect();
    let movies: Vec<_> = (1..=14)
        .map(|id| {
            json!({
                "id":format!("tt9{id}"), "name":"Movie", "popularity":id * 2, "released":START
            })
        })
        .collect();

    fixture.set(SERIES, json!(series));
    fixture.set(YEAR, json!(movies));
    fixture.set(
        TOP,
        json!([
            {"id":"tt914","name":"Duplicate","popularity":28,"released":START},
            {"id":"tt9000","name":"Top","popularity":32.5,"released":START}
        ]),
    );

    let result = fixture.source(true).fetch(august(), false).await.unwrap();
    let releases = result.releases;
    let ids: BTreeSet<_> = releases.iter().map(|item| item.imdb_id.as_str()).collect();

    assert_eq!(releases.len(), 72);
    assert_eq!(ids.len(), 42);
    assert_eq!(releases.iter().filter(|item| item.day_only).count(), 12);
    assert_eq!(releases[0].imdb_id, "tt33");
    assert_eq!(releases[1].imdb_id, "tt9000");
    assert_eq!(releases[1].rank, 2);
    assert_eq!(releases[42].rank, 1);
    assert!(ids.contains("tt4") && !ids.contains("tt3"));
    assert!(ids.contains("tt94") && !ids.contains("tt93"));
}

#[tokio::test]
async fn shares_requests_and_retains_only_reduced_data_for_six_hours_and_offline() {
    let fixture = Fixture::start().await;
    let source = fixture.source(true);
    let movie =
        json!({"id":"tt40","name":"Small","released":START,"description":"omitted".repeat(1000)});

    fixture.set(YEAR, json!([movie]));

    assert_eq!(source.cached(august()).unwrap().updated, None);
    assert_eq!(fixture.hits(YEAR), 0);

    let (a, b) = tokio::join!(source.fetch(august(), false), source.fetch(august(), true));
    let first = a.unwrap();
    let second = b.unwrap();

    assert_eq!(first.releases, second.releases);
    assert_eq!(first.releases.len(), 1);
    assert!(first.updated.is_some());
    assert_eq!(fixture.hits(YEAR), 1);
    assert_eq!(fixture.hits(SERIES), 1);
    assert_eq!(fixture.hits(TOP), 1);
    assert_eq!(fixture.hits(NEXT), 0);

    let url = format!("{}{YEAR}", fixture.endpoints.catalog_url);
    let feed = fixture.cache.read_feed(&url).unwrap().unwrap();

    assert!(feed.body.len() < 500);

    fixture.age(YEAR, 5);

    assert!(source.fetch(august(), true).await.unwrap().from_cache);
    assert_eq!(fixture.hits(YEAR), 1);

    fixture.age(YEAR, 6);

    let offline = fixture.source(false).fetch(august(), true).await.unwrap();

    assert_eq!(offline, source.cached(august()).unwrap());
    assert_eq!(offline.releases, first.releases);
    assert!(offline.from_cache);
    assert_eq!(fixture.hits(YEAR), 1);

    fixture.server.lock().responses.insert(YEAR, "{".to_owned());

    let failed = source.fetch(august(), false).await.unwrap();
    let backed_off = fixture.source(true).fetch(august(), true).await.unwrap();

    assert_eq!(failed, offline);
    assert_eq!(backed_off, offline);
    assert_eq!(fixture.hits(YEAR), 2);
    assert_eq!(fixture.hits(SERIES), 1);
}

#[tokio::test]
async fn broken_and_oversized_catalogs_back_off_without_overwriting_other_lists() {
    let fixture = Fixture::start().await;
    let source = fixture.source(true);

    for path in [SERIES, YEAR, TOP] {
        fixture
            .server
            .lock()
            .responses
            .insert(path, "{}".to_owned());
    }

    assert!(matches!(
        source.fetch(august(), false).await,
        Err(CalendarError::FeedJson { .. })
    ));
    assert!(matches!(
        source.fetch(august(), true).await,
        Err(CalendarError::FeedBackoff { .. })
    ));
    assert_eq!(fixture.hits(SERIES), 1);
    assert_eq!(fixture.hits(YEAR), 1);
    assert_eq!(fixture.hits(TOP), 1);

    let fixture = Fixture::start().await;

    fixture.set(
        YEAR,
        json!([{"id":"tt1","name":"Large","description":"x".repeat(65536),"released":START}]),
    );
    fixture.set(TOP, json!([{"id":"tt2","name":"Small","released":START}]));

    let result = fixture.source(true).fetch(august(), false).await.unwrap();

    assert!(!result.from_cache);
    assert_eq!(result.releases.len(), 1);
    assert_eq!(result.releases[0].imdb_id, "tt2");
    assert_eq!(
        fixture.source(false).cached(august()).unwrap().releases,
        result.releases
    );
}

#[tokio::test]
async fn december_preloads_the_next_year_and_past_ranges_skip_the_all_time_catalog() {
    let fixture = Fixture::start().await;
    let source = fixture.source(true);
    let december = timestamp("2096-12-01T00:00:00Z");
    let january = timestamp("2097-01-01T00:00:00Z");
    let february = timestamp("2097-02-01T00:00:00Z");

    fixture.set(
        YEAR,
        json!([{"id":"tt1","name":"Earlier","released":"2096-12-31T00:00:00Z"}]),
    );
    fixture.set(
        NEXT,
        json!([{"id":"tt2","name":"Later","released":"2097-01-01T00:00:00Z"}]),
    );

    let first = source
        .fetch(TimeRange::new(december, january), false)
        .await
        .unwrap();

    assert_eq!(first.releases.len(), 1);
    assert_eq!(first.releases[0].imdb_id, "tt1");
    assert_eq!(fixture.hits(NEXT), 1);

    let both = source.cached(TimeRange::new(december, february)).unwrap();
    let second = source
        .fetch(TimeRange::new(january, february), false)
        .await
        .unwrap();

    assert_eq!(both.releases.len(), 2);
    assert_eq!(second.releases.len(), 1);
    assert_eq!(second.releases[0].imdb_id, "tt2");
    assert!(second.from_cache);
    assert_eq!(fixture.hits(NEXT), 1);
    assert_eq!(fixture.hits(YEAR), 1);

    let past = TimeRange::new(
        timestamp("2001-01-01T00:00:00Z"),
        timestamp("2001-02-01T00:00:00Z"),
    );
    let fixture = Fixture::start().await;

    fixture.source(true).fetch(past, false).await.unwrap();

    assert_eq!(fixture.hits(TOP), 0);
    assert_eq!(fixture.hits("/movie/year/genre=2001.json"), 1);
}
