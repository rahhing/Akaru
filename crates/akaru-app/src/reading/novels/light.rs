use std::{collections::BTreeMap, sync::Arc, time::Duration};

use akaru_metadata::mangabaka::Offline;
use akaru_net::ScopedClient;
use akaru_store::{ReadCache, Store};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use super::{CatalogueBook, CataloguePage, NovelList};
use crate::{
    AniListId, anilist_discover_document,
    reading::{MangaDetails, MangaTitle, ReadingError},
};

const RETENTION: Duration = Duration::from_secs(30 * 86400);

static REQUEST: Mutex<()> = Mutex::const_new(());

#[derive(Clone)]
pub(super) struct LightNovels {
    client: ScopedClient,
    cache: Arc<ReadCache>,
    offline: Offline,
}

impl LightNovels {
    pub(super) fn new(client: ScopedClient, store: Arc<Store>, offline: Offline) -> Self {
        Self {
            client,
            cache: Arc::new(ReadCache::new(
                store,
                "novel_discover",
                "novel_discover_index",
                RETENTION,
                32 * 1024 * 1024,
            )),
            offline,
        }
    }

    pub(super) async fn pages(
        &self,
        lists: &[NovelList],
        genre: Option<&str>,
        page: u32,
    ) -> Result<Vec<CataloguePage>, ReadingError> {
        let body = document(lists, genre, page)?;
        let key = String::from_utf8_lossy(&body).into_owned();

        if let Some(rows) = self.saved(&key, lists, page, akaru_metadata::DEFAULT_TTL) {
            return Ok(rows);
        }
        if let Some(rows) = self.saved(&key, lists, page, RETENTION) {
            if !(self.offline)() {
                let novels = self.clone();
                let lists = lists.to_vec();

                tokio::spawn(async move {
                    let _ = novels.fetch(&lists, page, &key, body).await;
                });
            }
            return Ok(rows);
        }

        self.fetch(lists, page, &key, body).await
    }

    fn saved(
        &self,
        key: &str,
        lists: &[NovelList],
        page: u32,
        age: Duration,
    ) -> Option<Vec<CataloguePage>> {
        decode(lists, page, &self.cache.get(key, age)?).ok()
    }

    async fn fetch(
        &self,
        lists: &[NovelList],
        page: u32,
        key: &str,
        body: Vec<u8>,
    ) -> Result<Vec<CataloguePage>, ReadingError> {
        if (self.offline)() {
            return Err(ReadingError::NoSavedNovels);
        }

        let _turn = REQUEST.lock().await;

        if let Some(rows) = self.saved(key, lists, page, akaru_metadata::DEFAULT_TTL) {
            return Ok(rows);
        }
        if (self.offline)() {
            return Err(ReadingError::NoSavedNovels);
        }

        let response = anilist_discover_document(&self.client, body).await?;
        let rows = decode(lists, page, &response)?;

        self.cache.put(key, response);
        Ok(rows)
    }
}

fn document(lists: &[NovelList], genre: Option<&str>, page: u32) -> Result<Vec<u8>, ReadingError> {
    let mut query = String::from("query Novels {");

    for (index, list) in lists.iter().enumerate() {
        let sort = match list {
            NovelList::Trending => "TRENDING_DESC, POPULARITY_DESC",
            NovelList::Top => "SCORE_DESC, POPULARITY_DESC",
            NovelList::New => "START_DATE_DESC",
            NovelList::Search(_) => "SEARCH_MATCH",
            _ => "POPULARITY_DESC",
        };
        let selected = match list {
            NovelList::Genre(g) => Some(*g),
            _ => genre,
        };
        let mut filters = String::new();

        if let Some(name) = selected {
            filters.push_str(&format!(", genre: {}", json!(name)));
        }
        if let NovelList::Search(text) = list {
            filters.push_str(&format!(", search: {}", json!(text)));
        }
        if *list == NovelList::New {
            filters.push_str(", status_not: NOT_YET_RELEASED");
        }

        let adapted = *list == NovelList::Anime;
        let limit = if adapted { 50 } else { 25 };
        let relations = if adapted {
            "relations { edges { relationType(version: 2) node { type status } } }"
        } else {
            ""
        };

        query.push_str(&format!("row{index}: Page(page:{page}, perPage:{limit}) {{
            pageInfo {{ hasNextPage }}
            media(type:MANGA, format:NOVEL, isAdult:false, genre_not_in:[\"Hentai\",\"Ecchi\"], sort:[{sort}]{filters}) {{
                ...novel {relations}
            }}
        }}"));
    }
    query.push_str(
        "} fragment novel on Media {
        id title { english romaji native } startDate { year } volumes chapters genres
        bannerImage coverImage { extraLarge large } description(asHtml:false)
    }",
    );

    Ok(serde_json::to_vec(&json!({"query":query}))?)
}

#[derive(Deserialize)]
struct Document {
    data: BTreeMap<String, LightPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LightPage {
    page_info: PageInfo,
    media: Vec<Option<LightBook>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LightBook {
    id: u32,
    title: Names,
    start_date: Option<Published>,
    cover_image: Option<Cover>,
    banner_image: Option<String>,
    volumes: Option<u32>,
    chapters: Option<u32>,
    description: Option<String>,
    genres: Option<Vec<String>>,
    relations: Option<Relations>,
}

#[derive(Deserialize)]
struct Names {
    english: Option<String>,
    romaji: Option<String>,
    native: Option<String>,
}

#[derive(Deserialize)]
struct Published {
    year: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cover {
    extra_large: Option<String>,
    large: Option<String>,
}

#[derive(Deserialize)]
struct Relations {
    edges: Vec<Option<Edge>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edge {
    relation_type: Option<String>,
    node: Option<Related>,
}

#[derive(Deserialize)]
struct Related {
    r#type: String,
    status: Option<String>,
}

impl LightBook {
    fn title(self, adapted: bool) -> Option<CatalogueBook> {
        if adapted
            && !self.relations.is_some_and(|relations| {
                relations.edges.into_iter().flatten().any(|edge| {
                    edge.relation_type.as_deref() == Some("ADAPTATION")
                        && edge.node.is_some_and(|node| {
                            node.r#type == "ANIME"
                                && node.status.as_deref() != Some("NOT_YET_RELEASED")
                        })
                })
            })
        {
            return None;
        }

        let aliases: Vec<_> = [self.title.english, self.title.romaji, self.title.native]
            .into_iter()
            .flatten()
            .collect();
        let title = aliases.first()?.clone();

        Some(CatalogueBook::Light(MangaTitle {
            id: AniListId::new(self.id),
            title,
            aliases,
            description: self.description.unwrap_or_default(),
            cover: self
                .cover_image
                .and_then(|cover| cover.extra_large.or(cover.large))
                .unwrap_or_default(),
            banner: self.banner_image.unwrap_or_default(),
            year: self
                .start_date
                .and_then(|date| date.year)
                .unwrap_or_default(),
            total: self.chapters,
            volumes: self.volumes,
            novel: true,
            origin: None,
            details: MangaDetails {
                genres: self.genres.unwrap_or_default(),
                ..Default::default()
            },
        }))
    }
}

fn decode(
    lists: &[NovelList],
    page: u32,
    bytes: &[u8],
) -> Result<Vec<CataloguePage>, ReadingError> {
    let mut document: Document = serde_json::from_slice(bytes)?;

    lists
        .iter()
        .enumerate()
        .map(|(index, list)| {
            let row = document
                .data
                .remove(&format!("row{index}"))
                .ok_or(ReadingError::MissingNovelRow { row: index })?;
            let more = row.page_info.has_next_page.unwrap_or_default();
            let books = row
                .media
                .into_iter()
                .flatten()
                .filter_map(|book| book.title(*list == NovelList::Anime))
                .collect();

            Ok(CataloguePage {
                list: list.clone(),
                books,
                next: more.then_some(page + 1),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{CatalogueBook, NovelList, ReadingError, decode, document};
    use crate::{NovelCatalogue, NovelKind};

    #[test]
    fn one_document_holds_all_the_light_novel_rows() {
        let lists = NovelCatalogue::rows(NovelKind::LightNovel, None);
        let body = document(&lists, None, 1).unwrap();
        let data: Value = serde_json::from_slice(&body).unwrap();
        let query = data["query"].as_str().unwrap();

        assert_eq!(query.matches("Page(page:").count(), 7);
        assert_eq!(query.matches("relations {").count(), 1);
        assert_eq!(query.matches("format:NOVEL").count(), 7);

        let filtered = NovelCatalogue::rows(NovelKind::LightNovel, Some("Fantasy"));
        let body = document(&filtered, Some("Fantasy"), 3).unwrap();
        let data: Value = serde_json::from_slice(&body).unwrap();
        let query = data["query"].as_str().unwrap();

        assert_eq!(query.matches("genre: \"Fantasy\"").count(), 5);
        assert_eq!(query.matches("page:3,").count(), 5);
    }

    #[test]
    fn adaptations_are_confirmed_and_have_a_next_page() {
        let response = json!({"data":{"row0":{"pageInfo":{"hasNextPage":true},"media":[
            {"id":1,"title":{"romaji":"The First Path"}},
            {"id":2,"title":{"english":"The Second Path"},"relations":{"edges":[{"relationType":"ADAPTATION","node":{"type":"ANIME","status":"FINISHED"}}]}},
            {"id":3,"title":{"english":"The Third Path"},"relations":{"edges":[{"relationType":"ADAPTATION","node":{"type":"MANGA"}}]}}
        ]}}});
        let body = serde_json::to_vec(&response).unwrap();
        let pages = decode(&[NovelList::Anime], 4, &body).unwrap();

        assert_eq!(pages[0].books.len(), 1);
        assert_eq!(pages[0].next, Some(5));
        assert!(matches!(&pages[0].books[0],CatalogueBook::Light(title) if title.id.get()==2));
    }

    #[test]
    fn a_reply_without_a_row_is_a_failure_and_not_offline_mode() {
        let lists = [NovelList::Trending, NovelList::Popular];
        let row = json!({"pageInfo":{"hasNextPage":false},"media":[]});

        for (reply, missing) in [(json!({"data":{}}), 0), (json!({"data":{"row0":row}}), 1)] {
            let body = serde_json::to_vec(&reply).unwrap();
            let error = decode(&lists, 1, &body).unwrap_err();

            assert!(matches!(error, ReadingError::MissingNovelRow { row } if row == missing));
            assert!(!error.is_offline());
        }
    }
}
