use std::{collections::BTreeSet, sync::Arc};

use akaru_app::{
    CatalogueBook, CataloguePage, NOVEL_GENRES, NovelCatalogue, NovelKind, NovelList, ReadingError,
};
use slint::Model;
use tokio::task::AbortHandle;

use super::{Card, NovelRequest, NovelsController, Shelf, catalogue::normalized, model};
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
    more: bool,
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

impl Discovery {
    pub(super) fn genre(index: i32) -> Option<&'static str> {
        (index > 0)
            .then(|| NOVEL_GENRES.get(index as usize).copied())
            .flatten()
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

    pub(super) fn list(&self, title: &str) -> Option<(NovelList, bool, Vec<Arc<Card>>)> {
        self.rows
            .iter()
            .find(|row| row.shelf.title == title)
            .map(|row| (row.key.clone(), row.more, row.shelf.cards.clone()))
    }

    pub(super) fn shelves(&self, data: &NovelsData<'_>, local: Vec<Shelf>) -> Vec<Shelf> {
        let local_titles = local
            .iter()
            .filter(|s| {
                matches!(
                    s.title.as_str(),
                    "Continue reading" | "Completed" | "New chapters"
                )
            })
            .flat_map(|s| &s.cards)
            .collect::<Vec<_>>();
        let hidden = local_titles
            .iter()
            .map(|card| normalized(&card.title))
            .collect::<BTreeSet<_>>();
        let ids = local_titles
            .iter()
            .filter_map(|card| card.anilist_id())
            .collect::<BTreeSet<_>>();
        let (mut shelves, providers): (Vec<_>, Vec<_>) = local.into_iter().partition(|shelf| {
            matches!(
                shelf.title.as_str(),
                "Continue reading"
                    | "Completed"
                    | "New chapters"
                    | "On hold"
                    | "Planned"
                    | "Dropped"
                    | "Planning"
                    | "On this device"
            )
        });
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

            let mut shelf = row.shelf.clone();

            if matches!(
                row.key,
                NovelList::Trending | NovelList::Popular | NovelList::Top | NovelList::New
            ) {
                shelf.cards = shelf
                    .cards
                    .into_iter()
                    .filter(|card| {
                        let name = normalized(&card.title);

                        if row.key == NovelList::Trending
                            && (hidden.contains(&name)
                                || card.anilist_id().is_some_and(|id| ids.contains(&id)))
                        {
                            return false;
                        }
                        displayed.insert(name)
                    })
                    .take(14)
                    .collect();
            }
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
        shelves.extend(providers);
        phases.resize(shelves.len(), 0);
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
        let rows = keys
            .into_iter()
            .map(|key| List {
                phase: Phase::Waiting,
                shelf: Shelf {
                    title: key.title(kind).into(),
                    cards: Vec::new(),
                },
                more: false,
                key,
            })
            .collect();

        self.discovery.replace(Discovery { rows, task: None });
        self.fetch_lists(kind);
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
                        row.more = page.has_more;
                        row.shelf.cards = page.books.into_iter().map(Card::from_book).collect();
                    }
                }
            }
            Err(error) => {
                let phase = if error.missing_novel_cache() {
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
