mod search;
mod series;
mod turns;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, SystemTime},
};

use akaru_net::{FetchError, FetchRequest, RetryAfter, ScopedClient};
use akaru_store::{ReadCache, Store};
use futures_util::future::try_join_all;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use self::search::{Genre, Order, Origin, Search};
use self::{
    search::Question,
    turns::{Turns, Urgency},
};

const ENDPOINT: &str = "https://api.mangabaka.org/v2/series/";
const RETENTION: Duration = Duration::from_secs(30 * 86400);
const DETAILS: Duration = Duration::from_secs(3 * 86400);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(12);
const SIMILAR: u32 = 24;
const PER_BATCH: usize = 50;
const NOT_FOUND: u16 = 404;
const TOO_MANY_REQUESTS: u16 = 429;

static LIMITS: Limits = Limits::new();

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("MangaBaka is unreachable")]
    Network(#[from] FetchError),
    #[error("MangaBaka returned HTTP {0}")]
    Status(u16),
    #[error("invalid MangaBaka response")]
    Json(#[from] serde_json::Error),
    #[error("this novel isn’t saved for offline use")]
    Offline,
    #[error("this novel is unavailable")]
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WebNovel {
    pub id: u32,
    pub title: String,
    pub url: String,
    pub cover: String,
    #[serde(skip)]
    pub banner: String,
    pub description: String,
    pub year: String,
    pub score: String,
    pub votes: u32,
    pub genres: Vec<String>,
    pub aliases: Vec<String>,
    pub authors: Vec<String>,
    pub status: String,
    pub chapters: Option<u32>,
    pub anilist: Option<u32>,
    pub adaptations: Vec<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Results {
    pub novels: Vec<WebNovel>,
    pub has_more: bool,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
enum Found {
    Novel(Box<WebNovel>),
    Moved(u32),
    Nothing,
}

pub type Offline = Arc<dyn Fn() -> bool + Send + Sync>;

struct Limits {
    searches: Turns,
    lookups: Turns,
}

impl Limits {
    const fn new() -> Self {
        Self {
            searches: Turns::every(Duration::from_secs(2)),
            lookups: Turns::every(Duration::from_millis(334)),
        }
    }
}

struct Request<T> {
    path: String,
    turns: &'static Turns,
    fresh: Duration,
    read: fn(&[u8], bool) -> Result<T, Error>,
}

#[derive(Clone)]
pub struct MangaBaka {
    client: ScopedClient,
    endpoint: String,
    cache: Arc<ReadCache>,
    limits: &'static Limits,
    mature: bool,
    offline: Offline,
}

impl MangaBaka {
    pub fn new(client: ScopedClient, store: Arc<Store>, mature: bool, offline: Offline) -> Self {
        Self {
            client,
            endpoint: ENDPOINT.into(),
            cache: Arc::new(ReadCache::new(
                store,
                "mangabaka_series",
                "mangabaka_index",
                RETENTION,
                32 * 1024 * 1024,
            )),
            limits: &LIMITS,
            mature,
            offline,
        }
    }

    pub async fn search(&self, search: &Search) -> Result<Results, Error> {
        self.ask(Request {
            path: search.path(self.mature),
            turns: &self.limits.searches,
            fresh: crate::DEFAULT_TTL,
            read: series::results,
        })
        .await
    }

    pub async fn series(&self, id: u32) -> Result<WebNovel, Error> {
        let mut found = self.details(id).await?;

        if let Found::Moved(id) = found {
            found = self.details(id).await?;
        }

        match found {
            Found::Novel(novel) => Ok(*novel),
            Found::Moved(_) | Found::Nothing => Err(Error::Unavailable),
        }
    }

    pub async fn similar(&self, id: u32) -> Result<Vec<WebNovel>, Error> {
        let path = similar_to(id, self.mature);

        self.ask(self.lookup(path, series::similar)).await
    }

    pub async fn anilist_ids(&self, ids: &[u32]) -> Result<BTreeMap<u32, u32>, Error> {
        let batches = ids
            .chunks(PER_BATCH)
            .map(|ids| self.ask(self.lookup(batch_of(ids), series::anilist_ids)));

        Ok(try_join_all(batches).await?.into_iter().flatten().collect())
    }

    async fn details(&self, id: u32) -> Result<Found, Error> {
        let path = Question::new(&id.to_string()).full();

        match self.ask(self.lookup(path, series::details)).await {
            Err(Error::Status(NOT_FOUND)) => Err(Error::Unavailable),
            found => found,
        }
    }

    fn lookup<T>(&self, path: String, read: fn(&[u8], bool) -> Result<T, Error>) -> Request<T> {
        Request {
            path,
            turns: &self.limits.lookups,
            fresh: DETAILS,
            read,
        }
    }

    async fn ask<T: Serialize + DeserializeOwned + Send + 'static>(
        &self,
        request: Request<T>,
    ) -> Result<T, Error> {
        if let Some(saved) = self.saved(&request, request.fresh) {
            return Ok(saved);
        }
        if let Some(saved) = self.saved(&request, RETENTION) {
            if !(self.offline)() {
                let client = self.clone();

                tokio::spawn(async move {
                    let _ = client.fetch(&request, Urgency::Background).await;
                });
            }
            return Ok(saved);
        }

        self.fetch(&request, Urgency::Reader).await
    }

    fn key<T>(&self, request: &Request<T>) -> String {
        let audience = if self.mature { "mature" } else { "general" };

        format!("{audience} {}", request.path)
    }

    fn saved<T: DeserializeOwned>(&self, request: &Request<T>, age: Duration) -> Option<T> {
        serde_json::from_slice(&self.cache.get(&self.key(request), age)?).ok()
    }

    async fn fetch<T: Serialize + DeserializeOwned>(
        &self,
        request: &Request<T>,
        urgency: Urgency,
    ) -> Result<T, Error> {
        let mut was_paused = false;

        loop {
            if (self.offline)() {
                return Err(Error::Offline);
            }
            request.turns.take(urgency).await;

            if let Some(saved) = self.saved(request, request.fresh) {
                return Ok(saved);
            }
            if (self.offline)() {
                return Err(Error::Offline);
            }

            let address = format!("{}{}", self.endpoint, request.path);
            let response = self.client.fetch(FetchRequest::get(address)).await?;

            if response.status == TOO_MANY_REQUESTS {
                let pause = response
                    .header("retry-after")
                    .and_then(RetryAfter::parse)
                    .map_or(LONGEST_WAIT, |after| after.delay_from(SystemTime::now()))
                    .min(LONGEST_PAUSE);

                request.turns.pause(pause);
                if !was_paused && pause <= LONGEST_WAIT {
                    was_paused = true;
                    continue;
                }
            }
            if !response.is_success() {
                return Err(Error::Status(response.status));
            }

            let answer = (request.read)(&response.body, self.mature)?;

            self.cache
                .put(&self.key(request), serde_json::to_vec(&answer)?);

            return Ok(answer);
        }
    }
}

fn similar_to(id: u32, mature: bool) -> String {
    let mut path = Question::new(&format!("{id}/similar"));

    path.ask("limit", SIMILAR);
    path.safe(mature).full()
}

fn batch_of(ids: &[u32]) -> String {
    let mut path = Question::new("batch");

    for id in ids {
        path.ask("id", id);
    }
    path.plain()
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
    use akaru_store::Store;
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        task::JoinHandle,
    };

    use super::{Error, Limits, MangaBaka, Offline, Search};

    fn entry(id: u32) -> Value {
        json!({
            "id": id, "type": "novel", "content_rating": "safe",
            "titles": [{"language": "en", "title": "The Quiet Spire", "is_primary": true}]
        })
    }

    fn page(entries: Value) -> (u16, Value) {
        let next = "https://api.example.invalid/2";

        (200, json!({"pagination": {"next": next}, "data": entries}))
    }

    async fn serve(answers: Vec<(u16, Value)>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();

            for (status, body) in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];

                let size = stream.read(&mut request).await.unwrap();
                let body = body.to_string();

                let answer = format!(
                    "HTTP/1.1 {status} Answer\r\nRetry-After: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );

                stream.write_all(answer.as_bytes()).await.unwrap();
                asked.push(
                    String::from_utf8_lossy(&request[..size])
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .to_owned(),
                );
            }

            asked
        });

        (format!("http://{address}/"), asked)
    }

    fn service(store: &Arc<Store>, endpoint: &str, mature: bool, offline: Offline) -> MangaBaka {
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..Default::default()
        })
        .unwrap();

        MangaBaka {
            endpoint: endpoint.into(),
            limits: Box::leak(Box::new(Limits::new())),
            ..MangaBaka::new(client, store.clone(), mature, offline)
        }
    }

    fn online() -> Offline {
        Arc::new(|| false)
    }

    #[tokio::test]
    async fn a_saved_answer_is_not_asked_for_again_and_survives_offline() {
        let store = Arc::new(Store::in_memory().unwrap());
        let (endpoint, asked) = serve(vec![
            page(json!([entry(1), entry(2)])),
            (200, json!({"data": entry(1)})),
        ])
        .await;

        let open = service(&store, &endpoint, false, online());
        let list = Search::default();

        let found = open.search(&list).await.unwrap();
        let again = open.search(&list).await.unwrap();
        let novel = open.series(1).await.unwrap();

        assert!(found.has_more);
        assert_eq!(found.novels.len(), 2);
        assert_eq!(found.novels, again.novels);
        assert_eq!(novel, found.novels[0]);
        assert_eq!(
            asked.await.unwrap(),
            [
                format!("/{}", list.path(false)),
                "/1?schema=full".to_owned()
            ]
        );

        let closed = service(&store, &endpoint, false, Arc::new(|| true));

        assert_eq!(closed.search(&list).await.unwrap().novels, found.novels);
        assert_eq!(closed.series(1).await.unwrap(), novel);
        assert!(matches!(closed.series(2).await, Err(Error::Offline)));
    }

    #[tokio::test]
    async fn an_answer_for_one_audience_is_not_shown_to_the_other() {
        let store = Arc::new(Store::in_memory().unwrap());
        let mut bold = entry(1);

        bold["content_rating"] = json!("suggestive");

        let answer = (200, json!({"data": bold}));
        let (endpoint, asked) = serve(vec![answer.clone(), answer]).await;

        let general = service(&store, &endpoint, false, online()).series(1).await;
        let mature = service(&store, &endpoint, true, online()).series(1).await;

        assert!(matches!(general, Err(Error::Unavailable)));
        assert_eq!(mature.unwrap().id, 1);
        assert_eq!(asked.await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_merged_novel_is_followed_once() {
        let store = Arc::new(Store::in_memory().unwrap());
        let moved = |from: u32, to: u32| {
            let mut entry = entry(from);

            entry["state"] = json!("merged");
            entry["merged_with"] = json!(to);
            (200, json!({"data": entry}))
        };
        let (endpoint, asked) = serve(vec![
            moved(1, 2),
            (200, json!({"data": entry(2)})),
            moved(3, 4),
            moved(4, 3),
        ])
        .await;

        let service = service(&store, &endpoint, false, online());

        assert_eq!(service.series(1).await.unwrap().id, 2);
        assert!(matches!(service.series(3).await, Err(Error::Unavailable)));
        assert_eq!(asked.await.unwrap().len(), 4);
    }

    #[tokio::test]
    async fn a_busy_server_is_asked_once_more() {
        let store = Arc::new(Store::in_memory().unwrap());
        let busy = || (429, json!({}));
        let (endpoint, asked) = serve(vec![
            busy(),
            (200, json!({"data": entry(1)})),
            busy(),
            busy(),
        ])
        .await;

        let service = service(&store, &endpoint, false, online());

        assert_eq!(service.series(1).await.unwrap().id, 1);
        assert!(matches!(service.series(2).await, Err(Error::Status(429))));
        assert_eq!(asked.await.unwrap().len(), 4);
    }

    #[tokio::test]
    async fn nothing_is_sent_after_offline_mode_was_turned_on() {
        let store = Arc::new(Store::in_memory().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let times = asked.clone();
        let offline = Arc::new(move || times.fetch_add(1, Ordering::Relaxed) > 0);

        let service = service(&store, "http://127.0.0.1:9/", false, offline);

        assert!(matches!(service.series(7).await, Err(Error::Offline)));
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn linked_ids_are_asked_for_in_batches() {
        let store = Arc::new(Store::in_memory().unwrap());
        let linked = |id: u32| json!([{"id": id, "source": {"anilist": {"id": id + 1000}}}]);
        let (endpoint, asked) = serve(vec![page(linked(1)), page(linked(51))]).await;
        let ids = (1..=60).collect::<Vec<_>>();

        let known = service(&store, &endpoint, false, online())
            .anilist_ids(&ids)
            .await
            .unwrap();
        let asked = asked.await.unwrap();

        assert_eq!(
            known.into_iter().collect::<Vec<_>>(),
            [(1, 1001), (51, 1051)]
        );
        assert_eq!(asked[0].matches("id=").count(), 50);
        assert_eq!(asked[1].matches("id=").count(), 10);
    }
}
