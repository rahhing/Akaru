use std::{collections::BTreeSet, mem, sync::Arc};

use akaru_app::{
    CatalogueBook, CataloguePage, NOVEL_GENRES, NovelCatalogue, NovelKind, NovelList, ReadingError,
};
use tokio::task::AbortHandle;

use super::{
    CONTINUE, Card, ENOUGH_WIDE_PICTURES, NovelRequest, NovelsController, Shelf,
    catalogue::normalized,
};
use crate::{
    AppWindow, NovelsData,
    navigation::Page,
    pages::{notice, reading},
    styles::ShelfState,
    text,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Ready,
    Failed,
    Missing,
}

impl Phase {
    fn shelf_state(self) -> ShelfState {
        match self {
            Self::Waiting => ShelfState::Loading,
            Self::Failed => ShelfState::Retry,
            Self::Ready | Self::Missing => ShelfState::Ready,
        }
    }
}

struct List {
    key: NovelList,
    phase: Phase,
    shelf: Shelf,
    next: Option<u32>,
}

#[derive(Default)]
struct Fetches(Vec<AbortHandle>);

impl Drop for Fetches {
    fn drop(&mut self) {
        for fetch in &self.0 {
            fetch.abort();
        }
    }
}

#[derive(Default)]
pub(super) struct Discovery {
    rows: Vec<List>,
    later: Vec<Vec<NovelList>>,
    fetches: Fetches,
}

#[derive(Default)]
pub(super) struct ReadingHistory {
    names: BTreeSet<String>,
    ids: BTreeSet<u32>,
}

impl ReadingHistory {
    pub(super) fn from_shelves(local: &[Shelf]) -> Self {
        let mut history = Self::default();

        for card in local
            .iter()
            .filter(|s| matches!(s.title.as_str(), CONTINUE | "Completed" | "New chapters"))
            .flat_map(|s| &s.cards)
        {
            history.names.insert(normalized(&card.title));
            history.ids.extend(card.anilist_id());
        }

        history
    }

    pub(super) fn contains(&self, card: &Card) -> bool {
        self.names.contains(&normalized(&card.title))
            || card.anilist_id().is_some_and(|id| self.ids.contains(&id))
    }
}

impl List {
    fn preview(&self, history: &ReadingHistory, displayed: &mut BTreeSet<String>) -> Shelf {
        let mut shelf = self.shelf.clone();

        if self.key.opens_the_page() {
            shelf.cards = shelf
                .cards
                .into_iter()
                .filter(|card| self.key != NovelList::Trending || !history.contains(card))
                .filter(|card| displayed.insert(normalized(&card.title)))
                .take(14)
                .collect();
        }
        shelf
    }
}

impl Discovery {
    pub(super) fn genre(index: i32) -> Option<&'static str> {
        (index > 0)
            .then(|| NOVEL_GENRES.get(index as usize).copied())
            .flatten()
    }

    fn waiting_for(keys: Vec<NovelList>, kind: NovelKind) -> Self {
        let rows = keys
            .into_iter()
            .map(|key| List {
                phase: Phase::Waiting,
                shelf: Shelf::waiting(key.title(kind)),
                next: None,
                key,
            })
            .collect();

        Self {
            rows,
            ..Self::default()
        }
    }

    fn first_batch(&mut self, kind: NovelKind) -> Vec<NovelList> {
        let lists = self.rows.iter().map(|row| row.key.clone()).collect();
        let mut batches = NovelCatalogue::batches(kind, lists).into_iter();

        let first = batches.next().unwrap_or_default();

        self.later = batches.collect();
        first
    }

    pub(super) fn started(&self) -> bool {
        self.rows
            .iter()
            .find(|row| row.phase != Phase::Missing)
            .is_none_or(|row| row.phase != Phase::Waiting)
    }

    pub(super) fn waiting(&self) -> bool {
        self.rows.iter().any(|row| row.phase == Phase::Waiting)
    }

    pub(super) fn list(&self, shelf: &Shelf) -> Option<(NovelList, Option<u32>, Vec<Arc<Card>>)> {
        let loaded = self.rows.iter().find(|row| {
            shelf
                .cards
                .first()
                .is_some_and(|first| row.shelf.cards.iter().any(|card| Arc::ptr_eq(first, card)))
        });

        loaded
            .map(|row| (row.key.clone(), row.next, row.shelf.cards.clone()))
            .or_else(|| {
                self.rows
                    .iter()
                    .find(|row| row.phase == Phase::Waiting && row.shelf.title == shelf.title)
                    .map(|row| (row.key.clone(), Some(1), Vec::new()))
            })
    }

    pub(super) fn shelves(
        &self,
        controller: &NovelsController,
        data: &NovelsData<'_>,
        local: Vec<Shelf>,
    ) -> Vec<Shelf> {
        let history = ReadingHistory::from_shelves(&local);
        let mut shelves = local;

        if controller.genre.get() > 0 {
            for shelf in &mut shelves {
                shelf.cards.retain(|card| card.anilist_id().is_some());
            }
            shelves.retain(|shelf| !shelf.cards.is_empty());
        }

        let mut chips = 0;
        let mut filters = false;
        let mut displayed = BTreeSet::new();

        for row in &self.rows {
            if row.phase == Phase::Missing
                || matches!(row.key, NovelList::Search(_))
                    && row.phase == Phase::Ready
                    && row.shelf.cards.is_empty()
            {
                continue;
            }

            let mut shelf = row.preview(&history, &mut displayed);

            shelf.state = row.phase.shelf_state();

            if row.key == NovelList::Trending {
                filters = true;
            }
            if filters && row.key != NovelList::Trending && chips == 0 {
                chips = shelves.len() as i32 + 1;
            }

            shelves.push(shelf);
        }
        controller.append_sources(data, &mut shelves);
        data.set_filter_before(chips);
        shelves
    }
}

impl Card {
    fn anilist_id(&self) -> Option<u32> {
        if let Page::Novel(request) = &self.page
            && let NovelRequest::AniList { id, .. } = request.as_ref()
        {
            return Some(id.get());
        }
        None
    }

    pub(super) fn from_book(book: CatalogueBook) -> Arc<Self> {
        Arc::new(match book {
            CatalogueBook::Web(book) => Self::web(book),
            CatalogueBook::Light(book) => {
                let note = reading::cover_note(&book);
                let mut card = Self::anilist(book.id, book.title, note, book.cover, book.banner);

                card.description = text::strip_markup(&book.description);
                card
            }
        })
    }
}

impl NovelsController {
    pub(super) fn discover(&self, kind: NovelKind, query: &str) {
        let genre = Discovery::genre(self.genre.get());
        let keys = if query.is_empty() {
            NovelCatalogue::rows(kind, genre)
        } else {
            vec![NovelList::Search(query.into())]
        };

        let mut discovery = Discovery::waiting_for(keys, kind);

        let lists = discovery.first_batch(kind);

        self.discovery.replace(discovery);
        self.fetch_batch(kind, lists);
    }

    #[cfg(test)]
    pub(crate) fn wait_for_a_slow_catalogue(&self, ui: &AppWindow) {
        let kind = NovelKind::LightNovel;
        let keys = NovelCatalogue::rows(kind, None);

        self.discovery.replace(Discovery::waiting_for(keys, kind));
        self.be_patient();
        self.render(ui);
    }

    fn fetch_batch(&self, kind: NovelKind, lists: Vec<NovelList>) {
        let app = self.ctx.app.clone();
        let genre = Discovery::genre(self.genre.get());
        let asked = lists.clone();

        self.fetch(
            async move {
                let catalogue = app.novel_catalogue(kind).await?;

                catalogue.pages(&asked, genre, 1).await
            },
            move |this, ui, result| {
                let later = {
                    let mut discovery = this.discovery.borrow_mut();

                    discovery.accept(&lists, result);
                    discovery.later_batches()
                };

                this.render(ui);
                if !later.is_empty() && this.lacks_wide_pictures() {
                    this.await_pictures(kind, lists);
                }
                for lists in later {
                    this.fetch_batch(kind, lists);
                }
            },
        );
    }

    fn await_pictures(&self, kind: NovelKind, lists: Vec<NovelList>) {
        let app = self.ctx.app.clone();
        let genre = Discovery::genre(self.genre.get());
        let asked = lists.clone();

        self.fetch(
            async move {
                let catalogue = app.novel_catalogue(kind).await.ok()?;

                catalogue.pages_with_late_pictures(&asked, genre).await
            },
            move |this, ui, pages| {
                if let Some(pages) = pages {
                    this.discovery.borrow_mut().accept(&lists, Ok(pages));
                    this.render(ui);
                }
            },
        );
    }

    fn lacks_wide_pictures(&self) -> bool {
        let shelves = self.shelves.borrow();
        let wide = shelves
            .iter()
            .flat_map(|shelf| &shelf.cards)
            .filter(|card| !card.banner.url.is_empty());

        wide.count() < ENOUGH_WIDE_PICTURES
    }

    fn fetch<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&Self, &AppWindow, T) + 'static,
    ) {
        let weak = self.me.clone();
        let generation = self.generation.get();

        let fetch = self.ctx.spawn(work, move |found| {
            if let Some(this) = weak
                .upgrade()
                .filter(|this| generation == this.generation.get())
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                then(&this, &ui, found);
            }
        });

        self.discovery.borrow_mut().fetches.0.push(fetch);
    }
}

impl Discovery {
    fn accept(&mut self, lists: &[NovelList], result: Result<Vec<CataloguePage>, ReadingError>) {
        let (pages, unanswered) = match result {
            Ok(pages) => (pages, Phase::Failed),
            Err(error) if error.is_offline() => (Vec::new(), Phase::Missing),
            Err(error) => {
                notice::report("Novel catalogue", &error);
                (Vec::new(), Phase::Failed)
            }
        };

        for row in self.rows.iter_mut().filter(|row| lists.contains(&row.key)) {
            row.phase = unanswered;
        }
        for page in pages {
            if let Some(row) = self.rows.iter_mut().find(|row| row.key == page.list) {
                row.phase = Phase::Ready;
                row.next = page.next;
                row.shelf.cards = page.books.into_iter().map(Card::from_book).collect();
            }
        }
    }

    fn later_batches(&mut self) -> Vec<Vec<NovelList>> {
        mem::take(&mut self.later)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, sync::Arc};

    use akaru_app::{
        AniListId, CatalogueBook, CataloguePage, NovelKind, NovelList, ReadingError, WebNovel,
    };

    use super::{Card, Discovery, List, NovelCatalogue, Phase, ReadingHistory, Shelf};

    fn row(key: NovelList, titles: &[(u32, &str)]) -> List {
        let title = key.title(NovelKind::LightNovel).to_owned();
        let cards = titles
            .iter()
            .map(|(id, name)| {
                Arc::new(Card::anilist(
                    AniListId::new(*id),
                    name.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                ))
            })
            .collect();

        List {
            key,
            phase: Phase::Waiting,
            shelf: Shelf::ready(title, cards),
            next: None,
        }
    }

    #[test]
    fn trending_skips_reading_and_completed_works_by_identity_or_name() {
        let mut current = row(NovelList::Trending, &[(1, "The Lighthouse")]).shelf;
        let mut finished = row(NovelList::Trending, &[(2, "The Harbor")]).shelf;

        current.title = "Continue reading".into();
        finished.title = "Completed".into();

        let history = ReadingHistory::from_shelves(&[current, finished]);
        let mut seen = BTreeSet::new();
        let trending = row(
            NovelList::Trending,
            &[
                (1, "Different spelling"),
                (5, "The Harbor (Novel)"),
                (6, "Western Snow"),
            ],
        );
        let popular = row(
            NovelList::Popular,
            &[(6, "Western snow"), (7, "An Open Door")],
        );

        let first = trending.preview(&history, &mut seen);
        let second = popular.preview(&history, &mut seen);

        assert_eq!(first.cards.len(), 1);
        assert_eq!(first.cards[0].title, "Western Snow");
        assert_eq!(second.cards.len(), 1);
        assert_eq!(second.cards[0].title, "An Open Door");
    }

    #[test]
    fn later_lists_keep_their_slots_after_a_missing_or_failed_row() {
        let mut discovery = Discovery {
            rows: vec![
                row(NovelList::Trending, &[]),
                row(NovelList::Popular, &[]),
                row(NovelList::Top, &[]),
            ],
            ..Discovery::default()
        };

        discovery.accept(&[NovelList::Trending], Err(ReadingError::NoSavedNovels));

        assert!(!discovery.started());

        discovery.accept(&[NovelList::Popular], Err(ReadingError::UnknownManga));

        assert!(discovery.started());
        assert!(discovery.waiting());

        let shown = row(NovelList::Top, &[(1, "Another book")]).shelf;
        let (list, next, cards) = discovery.list(&shown).expect("a list that is on its way");

        assert_eq!((list, next, cards.len()), (NovelList::Top, Some(1), 0));

        discovery.accept(
            &[NovelList::Top],
            Ok(vec![CataloguePage {
                list: NovelList::Top,
                next: Some(2),
                books: vec![CatalogueBook::Web(WebNovel {
                    id: 123,
                    title: "Ink and Paper".into(),
                    ..Default::default()
                })],
            }]),
        );

        assert!(!discovery.waiting());
        assert_eq!(discovery.rows[0].phase, Phase::Missing);
        assert_eq!(discovery.rows[1].phase, Phase::Failed);
        assert_eq!(discovery.rows[2].phase, Phase::Ready);
        assert_eq!(discovery.rows[2].shelf.cards[0].title, "Ink and Paper");
        assert_eq!(discovery.list(&discovery.rows[2].shelf).unwrap().1, Some(2));
        assert!(discovery.list(&shown).is_none());
    }

    #[test]
    fn the_rows_further_down_are_asked_for_after_the_top_of_the_page() {
        let kind = NovelKind::WebNovel;
        let lists = NovelCatalogue::rows(kind, None);

        let mut discovery = Discovery::waiting_for(lists.clone(), kind);

        let first = discovery.first_batch(kind);
        let later = discovery.later_batches();

        assert!(first.iter().all(NovelList::opens_the_page));
        assert_eq!([first, later.concat()].concat(), lists);
        assert!(!later.is_empty());
        assert!(discovery.later_batches().is_empty());
    }

    #[test]
    fn a_list_without_an_answer_offers_another_try() {
        let lists = [NovelList::Trending, NovelList::Popular];
        let mut discovery = Discovery {
            rows: lists.clone().map(|key| row(key, &[])).into(),
            ..Discovery::default()
        };

        discovery.accept(
            &lists,
            Ok(vec![CataloguePage {
                list: NovelList::Popular,
                next: None,
                books: Vec::new(),
            }]),
        );

        assert_eq!(discovery.rows[0].phase, Phase::Failed);
        assert_eq!(discovery.rows[1].phase, Phase::Ready);
        assert!(!discovery.waiting());
    }
}
