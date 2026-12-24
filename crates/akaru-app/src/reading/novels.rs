mod light;
mod pictures;
mod web;

use std::sync::Arc;

pub use akaru_metadata::mangabaka::WebNovel;
use akaru_metadata::mangabaka::{self, Offline};

use self::light::LightNovels;
pub use self::web::WebNovels;
use super::{MangaTitle, NovelKind, ReadingError};
use crate::App;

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
            Self::Offline | Self::NoSavedNovels | Self::MangaBaka(mangabaka::Error::Offline)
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

    pub fn opens_the_page(&self) -> bool {
        matches!(self, Self::Trending | Self::Popular | Self::Top | Self::New)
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
    Light(LightNovels),
    Web(Box<WebNovels>),
}

#[derive(Clone)]
pub struct NovelCatalogue {
    source: Source,
}

impl App {
    pub async fn novel_catalogue(&self, kind: NovelKind) -> Result<NovelCatalogue, ReadingError> {
        let source = match kind {
            NovelKind::LightNovel => Source::Light(LightNovels::new(
                self.reading.client().await?,
                self.scope.store(),
                self.novels_are_offline(),
            )),
            NovelKind::WebNovel => Source::Web(Box::new(self.web_novels().await?)),
        };

        Ok(NovelCatalogue { source })
    }

    pub async fn web_novels(&self) -> Result<WebNovels, ReadingError> {
        Ok(WebNovels::new(
            self.reading.client().await?,
            self.scope.store(),
            self.tracking()?.allows_adult_content(),
            self.novels_are_offline(),
        ))
    }

    fn novels_are_offline(&self) -> Offline {
        let synthetic = self.synthetic_catalog;
        let downloads = Arc::downgrade(&self.downloads);

        Arc::new(move || {
            synthetic
                || downloads
                    .upgrade()
                    .is_none_or(|engine| engine.is_offline_mode())
        })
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

    pub fn batches(kind: NovelKind, lists: Vec<NovelList>) -> Vec<Vec<NovelList>> {
        let (together, apart) = match kind {
            NovelKind::LightNovel => (lists, Vec::new()),
            NovelKind::WebNovel => lists.into_iter().partition(NovelList::opens_the_page),
        };

        std::iter::once(together)
            .chain(apart.into_iter().map(|list| vec![list]))
            .filter(|batch| !batch.is_empty())
            .collect()
    }

    pub async fn pages(
        &self,
        lists: &[NovelList],
        genre: Option<&str>,
        page: u32,
    ) -> Result<Vec<CataloguePage>, ReadingError> {
        let page = page.max(1);

        match &self.source {
            Source::Light(novels) => novels.pages(lists, genre, page).await,
            Source::Web(novels) => novels.pages(lists, genre, page).await,
        }
    }

    pub async fn pages_with_late_pictures(
        &self,
        lists: &[NovelList],
        genre: Option<&str>,
    ) -> Option<Vec<CataloguePage>> {
        match &self.source {
            Source::Web(novels) if novels.finish_lookup().await => {
                novels.pages(lists, genre, 1).await.ok()
            }
            Source::Light(_) | Source::Web(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NovelCatalogue, NovelKind, NovelList};

    #[test]
    fn the_rows_that_open_the_page_arrive_together() {
        let light = NovelCatalogue::rows(NovelKind::LightNovel, None);
        let web = NovelCatalogue::rows(NovelKind::WebNovel, None);

        assert_eq!(
            NovelCatalogue::batches(NovelKind::LightNovel, light.clone()),
            [light]
        );

        let batches = NovelCatalogue::batches(NovelKind::WebNovel, web.clone());

        assert_eq!(batches[0], web[..4]);
        assert_eq!(batches[1..].concat(), web[4..]);
        assert!(batches[1..].iter().all(|batch| batch.len() == 1));
    }

    #[test]
    fn a_search_is_a_batch_of_its_own() {
        let search = vec![NovelList::Search("spire".into())];

        for kind in [NovelKind::LightNovel, NovelKind::WebNovel] {
            assert_eq!(
                NovelCatalogue::batches(kind, search.clone()),
                std::slice::from_ref(&search)
            );
        }
    }
}
