use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_metadata::mangabaka::{MangaBaka, Offline, WebNovel};
use akaru_net::ScopedClient;
use akaru_store::{Record, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::{sync::Mutex, task::JoinHandle, time::timeout};

use crate::{anilist_discover_document, reading::ReadingError};

const PICTURES: TableSpec<u32, Picture> = TableSpec::new("web_novel_pictures");
const FOUND_FOR: u64 = 30 * 86400;
const MISSING_FOR: u64 = 7 * 86400;
const PATIENCE: Duration = Duration::from_secs(4);
const PER_PAGE: usize = 50;
const PAGES: usize = 4;
const SAME_STORY: [&str; 3] = ["ADAPTATION", "SOURCE", "ALTERNATIVE"];

static LOOKUP: Mutex<()> = Mutex::const_new(());

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Picture {
    address: String,
    seen: u64,
}

impl Record for Picture {}

impl Picture {
    fn is_current(&self, now: u64) -> bool {
        let kept = if self.address.is_empty() {
            MISSING_FOR
        } else {
            FOUND_FOR
        };

        now.saturating_sub(self.seen) < kept
    }
}

#[derive(Clone, Debug)]
struct Wanted {
    id: u32,
    own: Option<u32>,
    adaptations: Vec<u32>,
}

impl Wanted {
    fn of(novel: &WebNovel) -> Option<Self> {
        let linked = novel.anilist.is_some() || !novel.adaptations.is_empty();

        linked.then(|| Self {
            id: novel.id,
            own: novel.anilist,
            adaptations: novel.adaptations.clone(),
        })
    }

    fn sources(&self, links: &BTreeMap<u32, u32>) -> impl Iterator<Item = u32> {
        self.own.into_iter().chain(
            self.adaptations
                .iter()
                .filter_map(|id| links.get(id).copied()),
        )
    }
}

struct Lookup {
    task: JoinHandle<()>,
    is_mostly_new: bool,
}

#[derive(Clone)]
pub(super) struct Pictures {
    client: ScopedClient,
    store: Arc<Store>,
    links: MangaBaka,
    offline: Offline,
}

impl Pictures {
    pub(super) fn new(
        client: ScopedClient,
        store: Arc<Store>,
        links: MangaBaka,
        offline: Offline,
    ) -> Self {
        Self {
            client,
            store,
            links,
            offline,
        }
    }

    pub(super) fn recall<'a>(&self, novels: impl IntoIterator<Item = &'a mut WebNovel>) {
        let mut novels = novels.into_iter().collect::<Vec<_>>();

        let known = self.known(novels.iter().map(|novel| novel.id));

        for novel in &mut novels {
            if let Some(picture) = known.get(&novel.id) {
                novel.banner.clone_from(&picture.address);
            }
        }
    }

    pub(super) fn learn(&self, novels: &[WebNovel]) {
        self.start_lookup(novels);
    }

    pub(super) async fn complete(&self, novels: &mut [WebNovel]) {
        if let Some(lookup) = self.start_lookup(novels)
            && lookup.is_mostly_new
        {
            let _ = timeout(PATIENCE, lookup.task).await;
        }

        self.recall(novels);
    }

    pub(super) async fn finish_lookup(&self) -> bool {
        let is_running = LOOKUP.try_lock().is_err();

        if is_running {
            drop(LOOKUP.lock().await);
        }
        is_running
    }

    fn start_lookup(&self, novels: &[WebNovel]) -> Option<Lookup> {
        let linked = novels.iter().filter_map(Wanted::of).collect::<Vec<_>>();
        let known = self.known(linked.iter().map(|novel| novel.id));

        let strangers = linked
            .iter()
            .filter(|novel| !known.contains_key(&novel.id))
            .count();
        let is_mostly_new = strangers * 2 > linked.len();
        let wanted = outdated(linked, &known);

        if wanted.is_empty() || (self.offline)() {
            return None;
        }

        let pictures = self.clone();
        let task = tokio::spawn(async move {
            let _ = pictures.look_up(wanted).await;
        });

        Some(Lookup {
            task,
            is_mostly_new,
        })
    }

    async fn look_up(&self, wanted: Vec<Wanted>) -> Result<(), ReadingError> {
        let _turn = LOOKUP.lock().await;
        let known = self.known(wanted.iter().map(|novel| novel.id));
        let wanted = outdated(wanted, &known);

        if wanted.is_empty() || (self.offline)() {
            return Ok(());
        }

        let adaptations = wanted
            .iter()
            .flat_map(|novel| &novel.adaptations)
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let links = self.links.anilist_ids(&adaptations).await?;
        let sources = wanted
            .iter()
            .flat_map(|novel| novel.sources(&links))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut banners = BTreeMap::new();

        for ids in sources.chunks(PER_PAGE * PAGES) {
            let answer = anilist_discover_document(&self.client, document(ids)?).await?;

            banners.extend(decode(&answer)?);
        }

        Ok(self.save(wanted.iter().map(|novel| {
            let found = novel.sources(&links).find_map(|id| banners.get(&id));

            (novel.id, found.cloned().unwrap_or_default())
        }))?)
    }

    fn known(&self, ids: impl Iterator<Item = u32>) -> BTreeMap<u32, Picture> {
        let table = self
            .store
            .read()
            .and_then(|read| read.open_if_exists(&PICTURES));
        let Ok(Some(table)) = table else {
            return BTreeMap::new();
        };

        ids.filter_map(|id| Some((id, table.get(id).ok()??)))
            .collect()
    }

    fn save(&self, pictures: impl Iterator<Item = (u32, String)>) -> Result<(), StoreError> {
        let seen = now();
        let write = self.store.write()?;

        {
            let mut table = write.open(&PICTURES)?;

            let outdated = table
                .range(..)?
                .filter_map(Result::ok)
                .filter(|(_, picture)| !picture.is_current(seen))
                .map(|(id, _)| id.value())
                .collect::<Vec<_>>();

            for id in outdated {
                table.remove(id)?;
            }
            for (id, address) in pictures {
                table.insert(id, &Picture { address, seen })?;
            }
        }
        write.commit()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

fn outdated(novels: Vec<Wanted>, known: &BTreeMap<u32, Picture>) -> Vec<Wanted> {
    let now = now();

    novels
        .into_iter()
        .filter(|novel| {
            known
                .get(&novel.id)
                .is_none_or(|picture| !picture.is_current(now))
        })
        .collect()
}

fn document(ids: &[u32]) -> Result<Vec<u8>, ReadingError> {
    let pages = ids
        .chunks(PER_PAGE)
        .enumerate()
        .map(|(index, ids)| {
            format!(
                "page{index}: Page(perPage: {PER_PAGE}) {{ media(id_in: {}) {{
                    ...wide relations {{ edges {{ relationType(version: 2) node {{ ...wide }} }} }}
                }} }}",
                json!(ids)
            )
        })
        .collect::<String>();
    let query = format!(
        "query Pictures {{ {pages} }} fragment wide on Media {{ id type isAdult bannerImage }}"
    );

    Ok(serde_json::to_vec(&json!({ "query": query }))?)
}

#[derive(Deserialize)]
struct Document {
    data: BTreeMap<String, MediaPage>,
}

#[derive(Deserialize)]
struct MediaPage {
    media: Vec<Option<Linked>>,
}

#[derive(Deserialize)]
struct Linked {
    #[serde(flatten)]
    media: Media,
    relations: Option<Relations>,
}

#[derive(Deserialize)]
struct Relations {
    edges: Vec<Option<Edge>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edge {
    relation_type: Option<String>,
    node: Option<Media>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: u32,
    r#type: Option<String>,
    is_adult: Option<bool>,
    banner_image: Option<String>,
}

impl Media {
    fn banner(&self) -> Option<&str> {
        self.banner_image
            .as_deref()
            .filter(|address| !address.is_empty() && self.is_adult != Some(true))
    }
}

impl Linked {
    fn banner(&self) -> Option<&str> {
        let related = || {
            self.relations
                .iter()
                .flat_map(|relations| &relations.edges)
                .flatten()
                .filter(|edge| {
                    edge.relation_type
                        .as_deref()
                        .is_some_and(|relation| SAME_STORY.contains(&relation))
                })
                .filter_map(|edge| edge.node.as_ref())
        };
        let filmed = || related().filter(|media| media.r#type.as_deref() == Some("ANIME"));

        self.media
            .banner()
            .or_else(|| filmed().find_map(Media::banner))
            .or_else(|| related().find_map(Media::banner))
    }
}

fn decode(answer: &[u8]) -> Result<BTreeMap<u32, String>, ReadingError> {
    let document: Document = serde_json::from_slice(answer)?;

    Ok(document
        .data
        .into_values()
        .flat_map(|page| page.media)
        .flatten()
        .filter_map(|linked| Some((linked.media.id, linked.banner()?.to_owned())))
        .collect())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use akaru_metadata::mangabaka::{MangaBaka, WebNovel};
    use akaru_net::{ClientProfile, ScopedClient};
    use akaru_store::Store;
    use serde_json::{Value, json};

    use super::{
        FOUND_FOR, LOOKUP, MISSING_FOR, Picture, Pictures, Wanted, decode, document, now, outdated,
    };

    fn pictures(offline: bool) -> Pictures {
        let client = ScopedClient::new(ClientProfile::default()).unwrap();
        let store = Arc::new(Store::in_memory().unwrap());
        let offline = Arc::new(move || offline);

        let links = MangaBaka::new(client.clone(), store.clone(), false, offline.clone());

        Pictures::new(client, store, links, offline)
    }

    fn novel(id: u32, anilist: Option<u32>) -> WebNovel {
        WebNovel {
            id,
            anilist,
            ..Default::default()
        }
    }

    fn media(id: u32, kind: &str, banner: Value) -> Value {
        json!({"id": id, "type": kind, "isAdult": false, "bannerImage": banner})
    }

    fn related(relation: &str, node: Value) -> Value {
        json!({"relationType": relation, "node": node})
    }

    fn banner_of(own: Value, relations: Value) -> Option<String> {
        let mut entry = media(7, "MANGA", own);

        entry["relations"] = json!({"edges": relations});

        let answer = json!({"data": {"page0": {"media": [null, entry]}}});

        decode(answer.to_string().as_bytes()).unwrap().remove(&7)
    }

    #[test]
    fn a_picture_belongs_to_the_same_story() {
        let film = || related("ADAPTATION", media(8, "ANIME", json!("film")));
        let comic = || related("ADAPTATION", media(9, "MANGA", json!("comic")));
        let guest = || related("CHARACTER", media(10, "ANIME", json!("guest")));
        let picture = |own: Value, relations: Value| banner_of(own, relations);

        assert_eq!(picture(json!("own"), json!([film()])).unwrap(), "own");
        assert_eq!(
            picture(Value::Null, json!([comic(), film()])).unwrap(),
            "film"
        );
        assert_eq!(picture(json!(""), json!([null, comic()])).unwrap(), "comic");
        assert_eq!(picture(Value::Null, json!([guest()])), None);

        let mut adult = film();

        adult["node"]["isAdult"] = json!(true);

        assert_eq!(picture(Value::Null, json!([adult])), None);
    }

    #[test]
    fn one_document_asks_for_fifty_titles_on_each_page() {
        let ids = (1..=120).collect::<Vec<_>>();
        let body: Value = serde_json::from_slice(&document(&ids).unwrap()).unwrap();
        let query = body["query"].as_str().unwrap();

        assert_eq!(query.matches("Page(perPage: 50)").count(), 3);
        assert!(query.contains("page2: "));
        assert!(query.contains("[101,102,"));
    }

    #[test]
    fn the_picture_of_the_novel_comes_before_those_of_its_adaptations() {
        let wanted = Wanted {
            id: 1,
            own: Some(10),
            adaptations: vec![2, 3, 4],
        };
        let links = BTreeMap::from([(2, 20), (4, 40)]);

        assert_eq!(wanted.sources(&links).collect::<Vec<_>>(), [10, 20, 40]);
    }

    #[test]
    fn a_picture_is_looked_for_again_after_a_while() {
        let now = now();
        let picture = |address: &str, age: u64| Picture {
            address: address.into(),
            seen: now - age,
        };
        let known = BTreeMap::from([
            (1, picture("found", MISSING_FOR)),
            (2, picture("found", FOUND_FOR)),
            (3, picture("", 0)),
            (4, picture("", MISSING_FOR)),
        ]);
        let wanted = (1..=5)
            .filter_map(|id| Wanted::of(&novel(id, Some(id))))
            .collect();

        assert_eq!(
            outdated(wanted, &known)
                .iter()
                .map(|novel| novel.id)
                .collect::<Vec<_>>(),
            [2, 4, 5]
        );
        assert!(Wanted::of(&novel(6, None)).is_none());
    }

    #[tokio::test]
    async fn saved_pictures_are_shown_offline() {
        let pictures = pictures(true);
        let mut novels = [novel(1, Some(10)), novel(2, Some(20)), novel(3, None)];

        pictures
            .save([(1, "wide".to_owned()), (2, String::new())].into_iter())
            .unwrap();
        pictures.complete(&mut novels).await;

        assert_eq!(novels.map(|novel| novel.banner), ["wide", "", ""]);
    }

    #[tokio::test]
    async fn a_page_can_wait_for_the_lookup_under_way() {
        let pictures = pictures(true);

        assert!(!pictures.finish_lookup().await);

        let turn = LOOKUP.lock().await;
        let waiting = pictures.clone();
        let waiting = tokio::spawn(async move { waiting.finish_lookup().await });

        tokio::task::yield_now().await;

        assert!(!waiting.is_finished());

        drop(turn);

        assert!(waiting.await.unwrap());
    }
}
