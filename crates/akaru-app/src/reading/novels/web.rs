use std::sync::Arc;

use akaru_metadata::mangabaka::{Genre, MangaBaka, Offline, Order, Origin, Search, WebNovel};
use akaru_net::ScopedClient;
use akaru_store::Store;
use futures_util::future::join_all;

use super::{CatalogueBook, CataloguePage, NovelList, pictures::Pictures};
use crate::reading::ReadingError;

#[derive(Clone)]
pub struct WebNovels {
    source: MangaBaka,
    pictures: Pictures,
}

impl WebNovels {
    pub(super) fn new(
        client: ScopedClient,
        store: Arc<Store>,
        mature: bool,
        offline: Offline,
    ) -> Self {
        let source = MangaBaka::new(client.clone(), store.clone(), mature, offline.clone());

        Self {
            pictures: Pictures::new(client, store, source.clone(), offline),
            source,
        }
    }

    pub async fn series(&self, id: u32) -> Result<WebNovel, ReadingError> {
        let mut novel = self.source.series(id).await?;

        self.pictures.recall([&mut novel]);
        Ok(novel)
    }

    pub async fn similar(&self, novel: &WebNovel) -> Result<Vec<WebNovel>, ReadingError> {
        let mut novels = self.source.similar(novel.id).await?;

        novels.retain(|other| other.id != novel.id);
        self.pictures.learn(&novels);
        self.pictures.recall(&mut novels);
        Ok(novels)
    }

    pub async fn wide_picture(&self, novel: &WebNovel) -> Option<String> {
        let mut novels = [novel.clone()];

        self.pictures.complete(&mut novels).await;

        let [novel] = novels;

        (!novel.banner.is_empty()).then_some(novel.banner)
    }

    pub(super) async fn finish_lookup(&self) -> bool {
        self.pictures.finish_lookup().await
    }

    async fn picture(&self, novels: &mut [WebNovel], lists: &[NovelList], page: u32) {
        let are_rows = page == 1
            && !lists
                .iter()
                .any(|list| matches!(list, NovelList::Search(_)));

        if are_rows && lists.iter().all(NovelList::opens_the_page) {
            self.pictures.complete(novels).await;
            return;
        }
        if are_rows {
            self.pictures.learn(novels);
        }
        self.pictures.recall(novels);
    }

    pub(super) async fn pages(
        &self,
        lists: &[NovelList],
        genre: Option<&str>,
        page: u32,
    ) -> Result<Vec<CataloguePage>, ReadingError> {
        let questions = lists
            .iter()
            .map(|list| search(list, genre, page))
            .collect::<Vec<_>>();
        let answers = join_all(questions.iter().map(|search| self.source.search(search))).await;

        let mut failure = None;
        let mut found = Vec::new();
        let mut novels = Vec::new();

        for (list, answer) in lists.iter().zip(answers) {
            match answer {
                Ok(results) => {
                    found.push((list, results.novels.len(), results.has_more));
                    novels.extend(results.novels);
                }
                Err(error) => failure = failure.or(Some(error)),
            }
        }
        if let Some(error) = failure.filter(|_| found.is_empty()) {
            return Err(error.into());
        }

        self.picture(&mut novels, lists, page).await;

        let mut novels = novels.into_iter();

        Ok(found
            .into_iter()
            .map(|(list, count, has_more)| CataloguePage {
                list: list.clone(),
                books: novels
                    .by_ref()
                    .take(count)
                    .map(CatalogueBook::Web)
                    .collect(),
                next: has_more.then_some(page + 1),
            })
            .collect())
    }
}

fn search(list: &NovelList, genre: Option<&str>, page: u32) -> Search {
    let genre = match list {
        NovelList::Genre(name) => Some(*name),
        _ => genre,
    };

    Search {
        order: match list {
            NovelList::Trending => Order::Week,
            NovelList::Popular | NovelList::Anime => Order::Popular,
            NovelList::Top => Order::Rating,
            NovelList::New => Order::Newest,
            NovelList::Korean | NovelList::Chinese | NovelList::Japanese | NovelList::Genre(_) => {
                Order::Month
            }
            NovelList::Search(_) => Order::Match,
        },
        origin: match list {
            NovelList::Korean => Some(Origin::Korean),
            NovelList::Chinese => Some(Origin::Chinese),
            NovelList::Japanese => Some(Origin::Japanese),
            _ => None,
        },
        genre: genre.and_then(Genre::named),
        query: match list {
            NovelList::Search(words) => words.clone(),
            _ => String::new(),
        },
        page,
    }
}

#[cfg(test)]
mod tests {
    use akaru_metadata::mangabaka::{Genre, Order, Origin};

    use super::{NovelList, search};
    use crate::{NOVEL_GENRES, NovelCatalogue, NovelKind};

    #[test]
    fn every_genre_can_be_chosen() {
        for genre in &NOVEL_GENRES[1..] {
            assert!(Genre::named(genre).is_some(), "{genre}");
        }
    }

    #[test]
    fn a_chosen_genre_reaches_every_list_and_page() {
        let fantasy = Genre::named("Fantasy");

        for list in NovelCatalogue::rows(NovelKind::WebNovel, Some("Fantasy")) {
            let search = search(&list, Some("Fantasy"), 2);

            assert_eq!(search.genre, fantasy, "{list:?}");
            assert_eq!(search.page, 2);
        }

        let romance = search(&NovelList::Genre("Romance"), None, 1);

        assert_eq!(romance.genre, Genre::named("Romance"));
    }

    #[test]
    fn a_country_list_asks_for_novels_first_written_there() {
        let korean = search(&NovelList::Korean, None, 1);
        let words = search(&NovelList::Search("spire".into()), None, 1);

        assert_eq!(
            (korean.origin, korean.order),
            (Some(Origin::Korean), Order::Month)
        );
        assert_eq!((words.origin, words.order), (None, Order::Match));
        assert_eq!(words.query, "spire");
    }
}
