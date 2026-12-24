use std::{sync::Arc, time::Duration};

use akaru_net::{FetchError, FetchRequest, ScopedClient};
use akaru_store::{ReadCache, Store};
use scraper::Html;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep_until},
};

const ENDPOINT: &str = "https://api.mangaupdates.com/v1";
const RETENTION: Duration = Duration::from_secs(30 * 86400);
const DETAILS: Duration = Duration::from_secs(3 * 86400);
const SPACING: Duration = Duration::from_millis(1100);
const BRIEF_STATUS: usize = 32;
const EXCLUDED: [&str; 7] = [
    "Adult",
    "Hentai",
    "Smut",
    "Lolicon",
    "Shotacon",
    "Doujinshi",
    "Ecchi",
];

static NEXT_REQUEST: Mutex<Option<Instant>> = Mutex::const_new(None);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("MangaUpdates is unreachable")]
    Network(#[from] FetchError),
    #[error("MangaUpdates returned HTTP {0}")]
    Status(u16),
    #[error("invalid MangaUpdates response")]
    Json(#[from] serde_json::Error),
    #[error("this novel isn’t saved for offline use")]
    Offline,
    #[error("this novel is unavailable")]
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Weekly,
    Quarterly,
    Year,
    Rating,
    Reading,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub order: Order,
    pub categories: Vec<String>,
    pub genres: Vec<String>,
    pub query: String,
    pub year: Option<i32>,
    pub page: u32,
}

impl Search {
    fn body(&self, mature: bool) -> Result<Vec<u8>, Error> {
        let mut excluded = EXCLUDED.to_vec();
        let order = match self.order {
            Order::Weekly => "week_pos",
            Order::Quarterly => "month3_pos",
            Order::Year => "year",
            Order::Rating => "rating",
            Order::Reading => "list_reading",
        };

        if !mature {
            excluded.push("Mature");
        }

        let mut body = json!({
            "type": ["Novel"],
            "category": self.categories,
            "genre": self.genres,
            "exclude_genre": excluded,
            "orderby": order,
            "perpage": 25,
            "page": self.page.max(1),
        });

        if !self.query.trim().is_empty() {
            body["search"] = json!(self.query.trim());
        }
        if let Some(year) = self.year {
            body["year"] = json!(year);
        }

        Ok(serde_json::to_vec(&body)?)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebNovel {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub cover: String,
    pub description: String,
    pub year: String,
    pub score: String,
    pub votes: u32,
    pub genres: Vec<String>,
    pub aliases: Vec<String>,
    pub authors: Vec<String>,
    pub status: String,
    pub recommendations: Vec<u64>,
    pub japanese: bool,
}

#[derive(Debug)]
pub struct Results {
    pub novels: Vec<WebNovel>,
    pub has_more: bool,
}

pub type Offline = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone)]
pub struct MangaUpdates {
    client: ScopedClient,
    endpoint: String,
    cache: Arc<ReadCache>,
    mature: bool,
    offline: Offline,
}

impl MangaUpdates {
    pub fn new(client: ScopedClient, store: Arc<Store>, mature: bool, offline: Offline) -> Self {
        Self {
            client,
            endpoint: ENDPOINT.into(),
            cache: Arc::new(ReadCache::new(
                store,
                "mangaupdates_series",
                "mangaupdates_index",
                RETENTION,
                32 * 1024 * 1024,
            )),
            mature,
            offline,
        }
    }

    pub async fn search(&self, search: &Search) -> Result<Results, Error> {
        let body = search.body(self.mature)?;
        let key = String::from_utf8_lossy(&body).into_owned();
        let request = FetchRequest {
            method: "POST".into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: Some(body),
            ..FetchRequest::get(format!("{}/series/search", self.endpoint))
        };

        let page: Page = self.read(key, request, crate::DEFAULT_TTL).await?;

        Ok(Results {
            has_more: page.page == search.page.max(1)
                && page.page.saturating_mul(page.per_page) < page.total_hits,
            novels: page
                .results
                .into_iter()
                .filter_map(|hit| hit.record.novel(self.mature))
                .collect(),
        })
    }

    pub async fn series(&self, id: u64) -> Result<WebNovel, Error> {
        let request = FetchRequest::get(format!("{}/series/{id}", self.endpoint));
        let series: Series = self.read(id.to_string(), request, DETAILS).await?;

        series
            .novel(self.mature)
            .filter(|novel| novel.id == id)
            .ok_or(Error::Unavailable)
    }

    async fn read<T: DeserializeOwned + Send + 'static>(
        &self,
        key: String,
        request: FetchRequest,
        age: Duration,
    ) -> Result<T, Error> {
        if let Some(value) = self.cached(&key, age) {
            return Ok(value);
        }
        if let Some(value) = self.cached(&key, RETENTION) {
            if !(self.offline)() {
                let client = self.clone();

                tokio::spawn(async move {
                    let _ = client.refresh::<T>(key, request, age).await;
                });
            }
            return Ok(value);
        }

        self.refresh(key, request, age).await
    }

    fn cached<T: DeserializeOwned>(&self, key: &str, age: Duration) -> Option<T> {
        serde_json::from_slice(&self.cache.get(key, age)?).ok()
    }

    async fn refresh<T: DeserializeOwned>(
        &self,
        key: String,
        request: FetchRequest,
        age: Duration,
    ) -> Result<T, Error> {
        if (self.offline)() {
            return Err(Error::Offline);
        }

        let mut next = NEXT_REQUEST.lock().await;

        if let Some(value) = self.cached(&key, age) {
            return Ok(value);
        }
        if let Some(at) = *next {
            sleep_until(at).await;
        }
        if (self.offline)() {
            return Err(Error::Offline);
        }
        *next = Some(Instant::now() + SPACING);

        let response = self.client.fetch(request).await?;

        if !response.is_success() {
            return Err(Error::Status(response.status));
        }

        let value = serde_json::from_slice(&response.body)?;

        self.cache.put(&key, response.body.to_vec());
        Ok(value)
    }
}

#[derive(Deserialize)]
struct Page {
    total_hits: u32,
    page: u32,
    per_page: u32,
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    record: Series,
}

#[derive(Deserialize)]
struct Series {
    series_id: u64,
    title: String,
    url: String,
    r#type: String,
    description: Option<String>,
    image: Option<Picture>,
    year: Option<String>,
    bayesian_rating: Option<f64>,
    rating_votes: Option<u32>,
    genres: Vec<Genre>,
    associated: Option<Vec<Alias>>,
    authors: Option<Vec<Author>>,
    status: Option<String>,
    completed: Option<bool>,
    recommendations: Option<Vec<Recommendation>>,
    category_recommendations: Option<Vec<Recommendation>>,
}

#[derive(Deserialize)]
struct Picture {
    url: Option<Links>,
}

#[derive(Deserialize)]
struct Links {
    original: Option<String>,
}

#[derive(Deserialize)]
struct Genre {
    genre: String,
}

#[derive(Deserialize)]
struct Alias {
    title: String,
}

#[derive(Deserialize)]
struct Author {
    name: String,
    r#type: String,
}

#[derive(Deserialize)]
struct Recommendation {
    series_id: u64,
}

impl Series {
    fn novel(self, mature: bool) -> Option<WebNovel> {
        let genres: Vec<_> = self.genres.into_iter().map(|g| g.genre).collect();

        if self.r#type != "Novel"
            || genres.iter().any(|g| {
                EXCLUDED.iter().any(|name| g.eq_ignore_ascii_case(name))
                    || (!mature && g.eq_ignore_ascii_case("Mature"))
            })
        {
            return None;
        }

        let raw = self.description.unwrap_or_default();
        let lower = raw.to_ascii_lowercase();
        let japanese = [
            "syosetu.com/",
            "kakuyomu.jp/",
            "original japanese",
            "official japanese web novel",
            "alphapolis.co.jp/",
        ]
        .iter()
        .any(|s| lower.contains(s));
        let votes = self.rating_votes.unwrap_or_default();
        let status = self
            .status
            .and_then(|s| s.lines().map(clean).find(|line| !line.is_empty()))
            .and_then(|line| brief_status(&line))
            .unwrap_or_else(|| match self.completed {
                Some(true) => "Complete".into(),
                Some(false) => "Ongoing".into(),
                None => String::new(),
            });

        Some(WebNovel {
            id: self.series_id,
            title: title(&self.title),
            url: self.url,
            cover: self
                .image
                .and_then(|i| i.url)
                .and_then(|u| u.original)
                .unwrap_or_default(),
            year: self.year.unwrap_or_default(),
            description: clean(&raw),
            genres,
            score: self
                .bayesian_rating
                .filter(|_| votes > 0)
                .map(|rating| format!("{rating:.2}"))
                .unwrap_or_default(),
            votes,
            aliases: self
                .associated
                .unwrap_or_default()
                .into_iter()
                .map(|a| title(&a.title))
                .collect(),
            authors: self
                .authors
                .unwrap_or_default()
                .into_iter()
                .filter(|a| a.r#type == "Author")
                .map(|a| a.name)
                .collect(),
            status,
            recommendations: self
                .recommendations
                .into_iter()
                .chain(self.category_recommendations)
                .flatten()
                .map(|r| r.series_id)
                .collect(),
            japanese,
        })
    }
}

fn title(raw: &str) -> String {
    raw.trim().trim_end_matches(" (Novel)").trim().to_owned()
}

fn brief_status(line: &str) -> Option<String> {
    let brief = |text: &str| (1..=BRIEF_STATUS).contains(&text.chars().count());

    if brief(line) {
        return Some(line.to_owned());
    }

    let count = ["//", " | ", " + ", "; "]
        .into_iter()
        .fold(line, |rest, mark| rest.split(mark).next().unwrap_or(rest))
        .trim();
    let state = line
        .rsplit_once('(')
        .and_then(|(_, rest)| rest.split(')').next())
        .unwrap_or_default()
        .trim();

    let whole = if state.is_empty() || count.contains('(') {
        count.to_owned()
    } else {
        format!("{count} ({state})")
    };

    [whole.as_str(), state]
        .into_iter()
        .find(|text| brief(text))
        .map(str::to_owned)
}

fn clean(raw: &str) -> String {
    let mut lines = Vec::new();

    for line in raw.lines() {
        let lower = line.to_ascii_lowercase();
        let heading = lower.trim().trim_matches(['*', '_', ' ', '[', ':']);

        if heading.starts_with("original web")
            || heading.starts_with("official translation")
            || heading.starts_with("color=")
            || matches!(
                heading,
                "links" | "original novel" | "official english" | "raws"
            )
        {
            break;
        }
        if let Some(at) = lower.find("https://").or_else(|| lower.find("http://")) {
            let prefix = &line[..at];
            let prose = prefix
                .rsplit_once('[')
                .map_or(prefix, |(text, _)| text)
                .trim_end();

            if !prose.is_empty() && !prose.ends_with(':') {
                lines.push(prose);
            }
            break;
        }
        lines.push(line);
    }

    let text = ["**", "[b]", "[/b]", "[i]", "[/i]", "[u]", "[/u]"]
        .into_iter()
        .fold(lines.join(" "), |s, markup| s.replace(markup, ""));

    Html::parse_fragment(&text)
        .root_element()
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
    use akaru_store::Store;
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{Error, MangaUpdates, Order, SPACING, Search, Series};

    fn record() -> Value {
        json!({
            "type": "Novel", "series_id": 51000000001u64, "title": "The Quiet Spire (Novel)",
            "url": "https://www.mangaupdates.com/series/1",
            "genres": [{"genre": "Fantasy"}], "year": "2023", "bayesian_rating": 7.67, "rating_votes": 18,
            "associated": [{"title":"Still Towers (Novel)"}],
            "authors": [{"type":"Artist","name":"Ink"},{"type":"Author","name":"Cloud"}],
            "description": "A <b>lost</b> **tower** &amp; a key.\n\n[Original Japanese Web Novel](https://example.invalid)",
            "status":"109 Chapters (Complete)",
            "category_recommendations":[{"series_id":234}]
        })
    }

    #[test]
    fn search_sends_paging_filters_and_exclusions() {
        let search = Search {
            order: Order::Reading,
            categories: vec!["Web Novel".into()],
            genres: vec!["Fantasy".into()],
            query: " Spire ".into(),
            year: Some(2023),
            page: 2,
        };
        let request: Value = serde_json::from_slice(&search.body(false).unwrap()).unwrap();

        assert_eq!(request["page"], 2);
        assert_eq!(request["search"], "Spire");
        assert_eq!(request["genre"], json!(["Fantasy"]));
        assert_eq!(request["category"], json!(["Web Novel"]));
        assert_eq!(request["orderby"], "list_reading");
        assert!(
            request["exclude_genre"]
                .as_array()
                .unwrap()
                .contains(&json!("Mature"))
        );
    }

    #[test]
    fn prose_survives_link_lists_with_or_without_a_line_break() {
        for suffix in [
            "\n**Original Novel:**  \n[Read](https://example.invalid)",
            " [Original Web Novel](https://example.invalid)",
            "\n[color=red] **  Links **  [/color]",
            "\nRaws: https://example.invalid",
        ] {
            let text = format!("A bird returns.{suffix}");

            assert_eq!(super::clean(&text), "A bird returns.");
        }
    }

    #[test]
    fn a_long_status_keeps_its_first_line() {
        let status = |text: Value| {
            let mut item = record();

            item["status"] = text;
            item["completed"] = json!(true);
            serde_json::from_value::<Series>(item)
                .unwrap()
                .novel(false)
                .unwrap()
                .status
        };

        assert_eq!(
            status(json!(
                "\n**551 WN Chapters** (Complete)\n23 Digital Volumes\n\nParts:\nPart 1: Ch. 1–188"
            )),
            "551 WN Chapters (Complete)"
        );
        assert_eq!(status(json!(" \n ")), "Complete");
        assert_eq!(status(Value::Null), "Complete");
    }

    #[test]
    fn a_status_is_short_enough_to_stand_beside_the_other_facts() {
        for (line, brief) in [
            (
                "8 Volumes // 244 Chapters + 8 Extras (Complete)",
                Some("8 Volumes (Complete)"),
            ),
            (
                "12 Volumes (Ongoing) | 340 Chapters in the web version (Complete)",
                Some("12 Volumes (Ongoing)"),
            ),
            (
                "The author stopped after the second book of the series (Hiatus)",
                Some("Hiatus"),
            ),
            ("1,204 Chapters (Ongoing)", Some("1,204 Chapters (Ongoing)")),
            ("The author wrote this story in three separate parts", None),
        ] {
            assert_eq!(super::brief_status(line).as_deref(), brief, "{line}");
        }
    }

    #[test]
    fn unsafe_results_are_filtered_even_if_returned_by_the_server() {
        for genre in super::EXCLUDED.into_iter().chain(["Mature"]) {
            let mut item = record();

            item["genres"] = json!([{"genre":genre}]);

            let novel = |mature| {
                serde_json::from_value::<Series>(item.clone())
                    .unwrap()
                    .novel(mature)
            };

            assert!(novel(false).is_none());
            assert_eq!(novel(true).is_some(), genre == "Mature");
        }
    }

    fn local_client() -> ScopedClient {
        ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..Default::default()
        })
        .unwrap()
    }

    #[tokio::test]
    async fn a_repeated_page_ends_the_list() {
        let store = Arc::new(Store::in_memory().unwrap());
        let mut service = MangaUpdates::new(local_client(), store, false, Arc::new(|| false));
        let page = |number: u32| Search {
            page: number,
            ..Search::default()
        };
        let answer = json!({"page":1,"per_page":25,"total_hits":100,"results":[]}).to_string();

        for number in [1, 2] {
            let body = page(number).body(false).unwrap();

            service.cache.put(
                &String::from_utf8(body).unwrap(),
                answer.clone().into_bytes(),
            );
        }
        service.endpoint = "http://127.0.0.1:9".into();

        assert!(service.search(&page(1)).await.unwrap().has_more);
        assert!(!service.search(&page(2)).await.unwrap().has_more);
    }

    #[tokio::test]
    async fn nothing_is_sent_after_offline_mode_was_turned_on() {
        let store = Arc::new(Store::in_memory().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let times = asked.clone();
        let offline = Arc::new(move || times.fetch_add(1, Ordering::Relaxed) > 0);

        let mut service = MangaUpdates::new(local_client(), store, false, offline);

        service.endpoint = "http://127.0.0.1:9".into();

        assert!(matches!(service.series(7).await, Err(Error::Offline)));
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn concurrent_search_is_shared_and_details_survive_offline() {
        let store = Arc::new(Store::in_memory().unwrap());
        let client = local_client();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut previous = None;

            for body in [
                json!({"page":1,"per_page":25,"total_hits":40,"results":[{"record":record()}]}),
                record(),
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = [0; 4096];
                let now = tokio::time::Instant::now();

                if let Some(start) = previous {
                    assert!(now - start >= SPACING - Duration::from_millis(100));
                }
                previous = Some(now);
                stream.readable().await.unwrap();

                let size = stream.read(&mut request).await.unwrap();
                let body = body.to_string();

                assert!(size > 0);

                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).as_bytes()).await.unwrap();
            }
        });

        let mut service =
            MangaUpdates::new(client.clone(), store.clone(), false, Arc::new(|| false));

        service.endpoint = format!("http://{address}");

        let query = Search::default();
        let (first, second) = tokio::join!(service.search(&query), service.search(&query));
        let page = first.unwrap();
        let id = page.novels[0].id;

        assert!(page.has_more);
        assert_eq!(page.novels, second.unwrap().novels);

        let details = service.series(id).await.unwrap();

        server.await.unwrap();

        assert_eq!(details.title, "The Quiet Spire");
        assert_eq!(details.description, "A lost tower & a key.");
        assert_eq!(details.aliases, ["Still Towers"]);
        assert_eq!(details.authors, ["Cloud"]);
        assert_eq!(details.recommendations, [234]);
        assert!(details.japanese);

        let offline = MangaUpdates::new(client, store, false, Arc::new(|| true));

        assert_eq!(offline.series(id).await.unwrap(), details);
        assert!(matches!(offline.series(99).await, Err(Error::Offline)));
        assert_eq!(offline.search(&query).await.unwrap().novels, page.novels);
    }
}
