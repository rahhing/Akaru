use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub use akaru_metadata::mangaupdates::WebNovel;
use akaru_metadata::mangaupdates::{MangaUpdates, Offline, Order, Search};
use akaru_net::ScopedClient;
use akaru_store::ReadCache;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use super::{MangaDetails, MangaTitle, NovelKind, ReadingError};
use crate::{AniListId, App, anilist_discover_document};

const RETENTION: Duration = Duration::from_secs(30 * 86400);
const PAGES_SCANNED: u32 = 3;
const BOOKS_WANTED: usize = 8;
static LIGHT_REQUEST: Mutex<()> = Mutex::const_new(());
pub const NOVEL_GENRES: &[&str] = &[
    "All",
    "Fantasy",
    "Romance",
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Mystery",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NovelList {
    Trending,
    Popular,
    Top,
    New,
    Anime,
    Korean,
    Chinese,
    Japanese,
    Genre(&'static str),
    Search(String),
}

impl ReadingError {
    pub fn is_offline(&self) -> bool {
        matches!(
            self,
            Self::Offline
                | Self::NoSavedNovels
                | Self::MangaUpdates(akaru_metadata::mangaupdates::Error::Offline)
        )
    }
}

impl NovelList {
    pub fn title(&self, kind: NovelKind) -> &'static str {
        match self {
            Self::Trending if kind == NovelKind::WebNovel => "Trending this week",
            Self::Trending => "Trending",
            Self::Popular => "Popular",
            Self::Top => "Top rated",
            Self::New => "New",
            Self::Anime => "Became an anime",
            Self::Korean => "Korean web novels",
            Self::Chinese => "Chinese web novels",
            Self::Japanese => "Japanese web novels",
            Self::Genre(title) => title,
            Self::Search(_) if kind == NovelKind::WebNovel => "Web novels",
            Self::Search(_) => "Light novels",
        }
    }

    fn web_search(&self, genre: Option<&str>, page: u32) -> Search {
        let categories = match self {
            Self::Korean => vec!["Web Novel".into(), "Korean Novel".into()],
            Self::Chinese => vec!["Web Novel".into(), "Chinese Novel".into()],
            _ => vec!["Web Novel".into()],
        };
        let genre = match self {
            Self::Genre(name) => Some(*name),
            _ => genre,
        };

        Search {
            order: match self {
                Self::Top => Order::Rating,
                Self::New => Order::Year,
                Self::Popular => Order::Reading,
                Self::Trending => Order::Weekly,
                _ => Order::Quarterly,
            },
            categories,
            genres: genre.into_iter().map(str::to_owned).collect(),
            query: if let Self::Search(text) = self {
                text.clone()
            } else {
                String::new()
            },
            year: None,
            page,
        }
    }
}

#[derive(Clone, Debug)]
pub enum CatalogueBook {
    Light(MangaTitle),
    Web(WebNovel),
}

#[derive(Debug)]
pub struct CataloguePage {
    pub list: NovelList,
    pub books: Vec<CatalogueBook>,
    pub next: Option<u32>,
}

#[derive(Clone)]
enum Source {
    AniList {
        client: ScopedClient,
        cache: Arc<ReadCache>,
        offline: Offline,
    },
    MangaUpdates(MangaUpdates),
}

#[derive(Clone)]
pub struct NovelCatalogue {
    source: Source,
}

impl App {
    pub async fn novel_catalogue(&self, kind: NovelKind) -> Result<NovelCatalogue, ReadingError> {
        let client = self.reading.client().await?;
        let synthetic = self.synthetic_catalog;
        let downloads = Arc::downgrade(&self.downloads);

        let offline: Offline = Arc::new(move || {
            synthetic
                || downloads
                    .upgrade()
                    .is_none_or(|engine| engine.is_offline_mode())
        });
        let store = self.scope.store();

        let source = match kind {
            NovelKind::LightNovel => Source::AniList {
                client,
                cache: Arc::new(ReadCache::new(
                    store,
                    "novel_discover",
                    "novel_discover_index",
                    RETENTION,
                    32 * 1024 * 1024,
                )),
                offline,
            },
            NovelKind::WebNovel => Source::MangaUpdates(MangaUpdates::new(
                client,
                store,
                self.tracking()?.allows_adult_content(),
                offline,
            )),
        };

        Ok(NovelCatalogue { source })
    }
}

impl NovelCatalogue {
    pub fn rows(kind: NovelKind, genre: Option<&str>) -> Vec<NovelList> {
        use NovelList::*;

        let mut rows = vec![Trending, Popular, Top, New];

        match kind {
            NovelKind::LightNovel => rows.push(Anime),
            NovelKind::WebNovel => rows.extend([Korean, Chinese, Japanese]),
        }
        if genre.is_none() {
            rows.extend([Genre("Fantasy"), Genre("Romance")]);
        }
        rows
    }

    pub async fn pages(
        &self,
        lists: &[NovelList],
        genre: Option<&str>,
        page: u32,
    ) -> Result<Vec<CataloguePage>, ReadingError> {
        let page = page.max(1);

        match &self.source {
            Source::AniList {
                client,
                cache,
                offline,
            } => {
                let body = document(lists, genre, page)?;
                let key = String::from_utf8_lossy(&body).into_owned();
                let cached = |age| {
                    cache
                        .get(&key, age)
                        .and_then(|bytes| decode(lists, page, &bytes).ok())
                };

                if let Some(rows) = cached(akaru_metadata::DEFAULT_TTL) {
                    return Ok(rows);
                }
                if let Some(rows) = cached(RETENTION) {
                    if !offline() {
                        let client = client.clone();
                        let cache = cache.clone();
                        let offline = offline.clone();
                        let lists = lists.to_vec();

                        tokio::spawn(async move {
                            let _ =
                                fetch(&client, &cache, &offline, (&lists, page), key, body).await;
                        });
                    }
                    return Ok(rows);
                }

                fetch(client, cache, offline, (lists, page), key, body).await
            }
            Source::MangaUpdates(client) => {
                let mut rows = Vec::new();

                for list in lists {
                    rows.push(web_page(client, list, genre, page).await?);
                }
                Ok(rows)
            }
        }
    }

    pub async fn series(&self, id: u64) -> Result<WebNovel, ReadingError> {
        let Source::MangaUpdates(client) = &self.source else {
            return Err(ReadingError::UnknownManga);
        };

        Ok(client.series(id).await?)
    }

    pub async fn similar(&self, novel: &WebNovel) -> Result<Vec<WebNovel>, ReadingError> {
        let Source::MangaUpdates(client) = &self.source else {
            return Err(ReadingError::UnknownManga);
        };
        let genre = novel
            .genres
            .iter()
            .find(|genre| NOVEL_GENRES.contains(&genre.as_str()))
            .map(String::as_str);

        let mut results = client
            .search(&NovelList::Popular.web_search(genre, 1))
            .await?
            .novels;

        results.retain(|book| book.id != novel.id);
        results.sort_by_key(|book| {
            let shared = book
                .genres
                .iter()
                .filter(|g| novel.genres.contains(g))
                .count();

            (
                !novel.recommendations.contains(&book.id),
                std::cmp::Reverse(shared),
            )
        });
        Ok(results)
    }
}

async fn web_page(
    client: &MangaUpdates,
    list: &NovelList,
    genre: Option<&str>,
    page: u32,
) -> Result<CataloguePage, ReadingError> {
    let chosen_here = *list == NovelList::Japanese;
    let mut books = Vec::new();
    let mut at = page;

    loop {
        let result = client.search(&list.web_search(genre, at)).await?;

        books.extend(
            result
                .novels
                .into_iter()
                .filter(|book| !chosen_here || book.japanese)
                .map(CatalogueBook::Web),
        );
        at += 1;

        let enough = !chosen_here || books.len() >= BOOKS_WANTED || at >= page + PAGES_SCANNED;

        if enough || !result.has_more {
            return Ok(CataloguePage {
                list: list.clone(),
                books,
                next: result.has_more.then_some(at),
            });
        }
    }
}

async fn fetch(
    client: &ScopedClient,
    cache: &ReadCache,
    offline: &Offline,
    (lists, page): (&[NovelList], u32),
    key: String,
    body: Vec<u8>,
) -> Result<Vec<CataloguePage>, ReadingError> {
    if offline() {
        return Err(ReadingError::NoSavedNovels);
    }

    let _turn = LIGHT_REQUEST.lock().await;

    if let Some(saved) = cache.get(&key, akaru_metadata::DEFAULT_TTL)
        && let Ok(rows) = decode(lists, page, &saved)
    {
        return Ok(rows);
    }
    if offline() {
        return Err(ReadingError::NoSavedNovels);
    }

    let response = anilist_discover_document(client, body).await?;
    let rows = decode(lists, page, &response)?;

    cache.put(&key, response);
    Ok(rows)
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

    use super::{
        CatalogueBook, NovelCatalogue, NovelKind, NovelList, Order, ReadingError, decode, document,
    };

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

    #[test]
    fn recent_web_novels_are_ordered_by_year_across_pages() {
        let search = NovelList::New.web_search(None, 2);

        assert_eq!(search.order, Order::Year);
        assert_eq!(search.year, None);
        assert_eq!(search.page, 2);
    }

    #[test]
    fn genre_selection_reaches_web_novel_country_lists() {
        let lists = NovelCatalogue::rows(NovelKind::WebNovel, Some("Fantasy"));

        for list in lists {
            let query = list.web_search(Some("Fantasy"), 2);

            assert_eq!(query.genres, ["Fantasy"]);
            assert_eq!(query.page, 2);
            assert_eq!(query.categories[0], "Web Novel");
            if list == NovelList::Chinese {
                assert_eq!(query.categories[1], "Chinese Novel");
            }
        }
    }
}
