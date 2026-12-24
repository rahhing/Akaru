use std::{collections::BTreeSet, sync::Arc};

use akaru_app::{
    CatalogueBook, CataloguePage, NOVEL_GENRES, NovelCatalogue, NovelKind, NovelList, ReadingError,
};
use slint::Model;
use tokio::task::AbortHandle;

use super::{CONTINUE, Card, NovelRequest, NovelsController, Shelf, catalogue::normalized, model};
#[cfg(test)]
use crate::AppWindow;
use crate::{
    NovelsData,
    navigation::Page,
    pages::{notice, reading},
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

struct List {
    key: NovelList,
    phase: Phase,
    shelf: Shelf,
    next: Option<u32>,
}

#[derive(Default)]
pub(super) struct Discovery {
    rows: Vec<List>,
    task: Option<AbortHandle>,
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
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

        if matches!(
            self.key,
            NovelList::Trending | NovelList::Popular | NovelList::Top | NovelList::New
        ) {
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
                shelf: Shelf {
                    title: key.title(kind).into(),
                    cards: Vec::new(),
                },
                next: None,
                key,
            })
            .collect();

        Self { rows, task: None }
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

        let mut phases = vec![0; shelves.len()];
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

            let shelf = row.preview(&history, &mut displayed);

            if row.key == NovelList::Trending {
                filters = true;
            }
            if filters && row.key != NovelList::Trending && chips == 0 {
                chips = shelves.len() as i32 + 1;
            }

            phases.push(match row.phase {
                Phase::Waiting => 1,
                Phase::Failed => 2,
                _ => 0,
            });
            shelves.push(shelf);
        }
        controller.append_sources(data, &mut shelves, &mut phases);
        data.set_filter_before(chips);
        if !data.get_shelf_states().iter().eq(phases.iter().copied()) {
            data.set_shelf_states(model(phases));
        }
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

        self.discovery.replace(Discovery::waiting_for(keys, kind));
        self.fetch_lists(kind);
    }

    #[cfg(test)]
    pub(crate) fn wait_for_a_slow_catalogue(&self, ui: &AppWindow) {
        let kind = NovelKind::LightNovel;
        let keys = NovelCatalogue::rows(kind, None);

        self.discovery.replace(Discovery::waiting_for(keys, kind));
        self.be_patient();
        self.render(ui);
    }

    fn fetch_lists(&self, kind: NovelKind) {
        let app = self.ctx.app.clone();
        let weak = self.me.clone();
        let generation = self.generation.get();
        let genre = Discovery::genre(self.genre.get());
        let limit = if kind == NovelKind::WebNovel {
            1
        } else {
            usize::MAX
        };
        let lists = self
            .discovery
            .borrow()
            .rows
            .iter()
            .filter(|row| row.phase == Phase::Waiting)
            .map(|row| row.key.clone())
            .take(limit)
            .collect::<Vec<_>>();

        if lists.is_empty() {
            return;
        }

        let count = lists.len();
        let task = self.ctx.spawn(
            async move {
                let client = app.novel_catalogue(kind).await?;

                client.pages(&lists, genre, 1).await
            },
            move |result| {
                let Some(this) = weak
                    .upgrade()
                    .filter(|this| generation == this.generation.get())
                else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };

                this.discovery.borrow_mut().accept(count, result);
                this.render(&ui);
                this.fetch_lists(kind);
            },
        );

        self.discovery.borrow_mut().task = Some(task);
    }
}

impl Discovery {
    fn accept(&mut self, count: usize, result: Result<Vec<CataloguePage>, ReadingError>) {
        self.task = None;

        match result {
            Ok(pages) => {
                for page in pages {
                    if let Some(row) = self.rows.iter_mut().find(|row| row.key == page.list) {
                        row.phase = Phase::Ready;
                        row.next = page.next;
                        row.shelf.cards = page.books.into_iter().map(Card::from_book).collect();
                    }
                }
            }
            Err(error) => {
                let phase = if error.is_offline() {
                    Phase::Missing
                } else {
                    notice::report("Novel catalogue", &error);
                    Phase::Failed
                };

                for row in self
                    .rows
                    .iter_mut()
                    .filter(|row| row.phase == Phase::Waiting)
                    .take(count)
                {
                    row.phase = phase;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, sync::Arc};

    use akaru_app::{
        AniListId, CatalogueBook, CataloguePage, NovelKind, NovelList, ReadingError, WebNovel,
    };

    use super::{Card, Discovery, List, Phase, ReadingHistory, Shelf};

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
            shelf: Shelf { title, cards },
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
            task: None,
        };

        discovery.accept(1, Err(ReadingError::NoSavedNovels));

        assert!(!discovery.started());

        discovery.accept(1, Err(ReadingError::UnknownManga));

        assert!(discovery.started());
        assert!(discovery.waiting());

        let shown = row(NovelList::Top, &[(1, "Another book")]).shelf;
        let (list, next, cards) = discovery.list(&shown).expect("a list that is on its way");

        assert_eq!((list, next, cards.len()), (NovelList::Top, Some(1), 0));

        discovery.accept(
            1,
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
}
