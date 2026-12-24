use std::{collections::BTreeSet, num::NonZeroUsize, rc::Rc, sync::Arc};

use akaru_app::{NovelKind, NovelList};
use akaru_focus::{Flow, Row, RowId};
use slint::{ComponentHandle, Image, Model, VecModel};
use tokio::task::AbortHandle;

use super::{
    Card, Discovery, ImageSource, NovelRequest, NovelsController, Shelf, arranged,
    catalogue::normalized, discovery::ReadingHistory, model,
};
use crate::{
    AppWindow, NovelsData, Poster,
    artwork::Kind,
    focus,
    pages::{Controller, Saved, library::Window, notice, reading},
};

pub(super) const BASE: i32 = 1_000_000;
pub(super) const GRID: i32 = 61000;
pub(super) const BACK: i32 = 61001;
pub(super) const RETRY: i32 = 61002;
const BARREN_PAGES: u32 = 4;

pub(super) struct Grid {
    pub cards: Vec<Arc<Card>>,
    list: Option<NovelList>,
    hidden: ReadingHistory,
    lifetime: Rc<()>,
    page: u32,
    next: Option<u32>,
    barren: u32,
    resume: u32,
    saved: Saved,
    window: Window,
    pictured: BTreeSet<usize>,
    task: Option<AbortHandle>,
}

fn heading_of(shelves: &[Shelf], title: &str) -> Option<RowId> {
    shelves
        .iter()
        .position(|shelf| shelf.title == title)
        .map(|index| RowId(reading::LISTS + index as u64 + 1))
}

fn last_page(asked: u32, next: Option<u32>) -> u32 {
    next.map_or(asked, |next| next.saturating_sub(1).max(asked))
}

impl Drop for Grid {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Grid {
    fn accept(&mut self, page: u32, cards: Vec<Arc<Card>>, next: Option<u32>) -> usize {
        let before = self.cards.len();
        let mut known = self
            .cards
            .iter()
            .map(|card| normalized(&card.title))
            .collect::<BTreeSet<_>>();

        self.cards.extend(
            cards
                .into_iter()
                .filter(|card| !self.hidden.contains(card))
                .filter(|card| known.insert(normalized(&card.title))),
        );

        let added = self.cards.len() - before;

        self.page = last_page(page, next);
        self.barren = if added == 0 { self.barren + 1 } else { 0 };
        self.next = next.filter(|_| self.barren < BARREN_PAGES);
        added
    }

    fn turn_window(&mut self, columns: usize) -> (Vec<usize>, Vec<usize>) {
        let fetch = self.window.fetch(columns, self.cards.len());
        let keep = self.window.keep(columns, self.cards.len());

        let released = self
            .pictured
            .iter()
            .copied()
            .filter(|index| !keep.contains(index))
            .collect::<Vec<_>>();

        self.pictured.retain(|index| keep.contains(index));

        let wanted = fetch.filter(|index| self.pictured.insert(*index)).collect();

        (released, wanted)
    }
}

impl NovelsController {
    pub(super) fn open_list(&self, row: i32) {
        self.restore.take();
        self.expand(row, 1);
    }

    pub(super) fn expand(&self, row: i32, resume: u32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let Some(shelf) = self
            .shelves
            .borrow()
            .get(row.saturating_sub(1) as usize)
            .cloned()
        else {
            return;
        };
        let catalogue = self.discovery.borrow().list(&shelf);

        let (list, next, mut cards) = match catalogue {
            Some((list, next, cards)) => (Some(list), next, cards),
            None => (None, None, shelf.cards),
        };
        let hidden = if list == Some(NovelList::Trending) {
            ReadingHistory::from_shelves(&arranged(&self.sources.borrow(), true))
        } else {
            ReadingHistory::default()
        };

        cards.retain(|card| !hidden.contains(card));

        let posters = cards
            .iter()
            .enumerate()
            .map(|(index, card)| self.grid_poster(card, index))
            .collect();

        let page = last_page(1, next);
        let incomplete = cards.is_empty() || resume > page;
        let grid = Grid {
            cards,
            hidden,
            lifetime: Rc::new(()),
            list,
            page,
            next,
            barren: 0,
            resume,
            saved: self.save(),
            window: Window::default(),
            pictured: BTreeSet::new(),
            task: None,
        };

        self.grid.replace(Some(grid));

        if let NovelRequest::Browse { expanded, .. } = &mut *self.request.borrow_mut() {
            *expanded = Some((shelf.title.clone(), page));
        }
        data.set_grid_title(shelf.title.into());
        data.set_grid_scroll(0.);
        data.set_grid_cards(model(posters));
        data.set_grid_busy(false);
        data.set_grid_error(false);
        data.set_grid_more(next.is_some());
        data.set_grid(true);
        self.sync_focus(&ui);
        self.focus.borrow_mut().enter(&ui, focus::row(GRID), 0);
        if incomplete {
            self.more();
        }
    }

    pub(super) fn close_grid(&self) -> bool {
        let Some(grid) = self.grid.take() else {
            return false;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<NovelsData>();
        let heading = heading_of(&self.shelves.borrow(), &data.get_grid_title());

        if let NovelRequest::Browse { expanded, .. } = &mut *self.request.borrow_mut() {
            *expanded = None;
        }
        data.set_grid(false);
        data.set_grid_cards(Default::default());
        self.sync_focus(&ui);
        self.restore.set(Some(grid.saved));
        self.restore_scroll();
        if let Some(heading) = heading {
            self.focus.borrow_mut().enter(&ui, heading, 0);
        }
        true
    }

    pub(super) fn restore_grid(&self) {
        if self.grid.borrow().is_some() {
            return;
        }

        let expanded = match &*self.request.borrow() {
            NovelRequest::Browse { expanded, .. } => expanded.clone(),
            _ => None,
        };

        if let Some((title, resume)) = expanded {
            let at = self
                .shelves
                .borrow()
                .iter()
                .position(|s| s.title == title && !s.cards.is_empty());

            if let Some(index) = at {
                self.expand(index as i32 + 1, resume);
            }
        }
        if self
            .grid
            .borrow()
            .as_ref()
            .is_none_or(|grid| grid.task.is_none())
        {
            self.restore_scroll();
        }
    }

    fn grid_poster(&self, card: &Card, index: usize) -> Poster {
        Poster {
            cover: Image::default(),
            ..self.poster(card, BASE + index as i32)
        }
    }

    pub(super) fn grid_window(&self, first: i32, last: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if let Some(grid) = self.grid.borrow_mut().as_mut() {
            grid.window = Window {
                first: usize::try_from(first).unwrap_or_default(),
                last: usize::try_from(last).unwrap_or_default(),
            };
        }
        self.picture_grid(&ui);
        self.grid_focus(&ui);
    }

    fn picture_grid(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();
        let columns = data.get_columns().max(1) as usize;
        let posters = data.get_grid_cards();

        let (released, wanted) = match self.grid.borrow_mut().as_mut() {
            Some(grid) => grid.turn_window(columns),
            None => return,
        };
        let show = |index: usize, cover: Image| {
            if let Some(mut poster) = posters.row_data(index) {
                poster.cover = cover;
                posters.set_row_data(index, poster);
            }
        };

        for index in released {
            show(index, Image::default());
        }
        for index in wanted {
            let Some(source) = self.card(BASE + index as i32, |card| card.cover.clone()) else {
                continue;
            };
            let known = self.cached(&source);

            if known.size().width > 0 {
                show(index, known);
            } else {
                self.request_image(source, Kind::Cover);
            }
        }
    }

    pub(super) fn paint_grid(&self, data: &NovelsData<'_>, source: &ImageSource, image: &Image) {
        let grid = self.grid.borrow();
        let Some(grid) = grid.as_ref() else {
            return;
        };
        let posters = data.get_grid_cards();

        for &index in &grid.pictured {
            if grid
                .cards
                .get(index)
                .is_some_and(|card| &card.cover == source)
                && let Some(mut poster) = posters.row_data(index)
            {
                poster.cover = image.clone();
                posters.set_row_data(index, poster);
            }
        }
    }

    pub(super) fn grid_focus(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();
        let columns = NonZeroUsize::new(data.get_columns().max(1) as usize).unwrap();

        let rows = [
            Row::new(focus::row(BACK), Flow::Horizontal, focus::indexed(1)),
            Row::new(
                focus::row(GRID),
                Flow::Grid { columns },
                focus::indexed(data.get_grid_cards().row_count()),
            ),
            Row::new(
                focus::row(RETRY),
                Flow::Horizontal,
                focus::indexed(usize::from(data.get_grid_error())),
            ),
        ];
        let mut focus = self.focus.borrow_mut();

        focus.set_notice(Default::default());
        if focus.set_rows(rows) {
            focus.sync(ui);
        }
    }

    fn enter_grid(&self, ui: &AppWindow) {
        let mut focus = self.focus.borrow_mut();

        if focus
            .focus()
            .is_some_and(|focus| focus.row == focus::row(BACK))
        {
            focus.enter(ui, focus::row(GRID), 0);
        }
    }

    pub(super) fn more(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        if !data.get_grid_more() || data.get_grid_busy() {
            return;
        }

        let mut state = self.grid.borrow_mut();

        let Some(grid) = state.as_mut() else {
            return;
        };
        let (Some(list), Some(page)) = (grid.list.clone(), grid.next) else {
            return;
        };
        let lifetime = Rc::downgrade(&grid.lifetime);
        let kind = if data.get_tab() == 1 {
            NovelKind::WebNovel
        } else {
            NovelKind::LightNovel
        };
        let genre = Discovery::genre(self.genre.get());
        let weak = self.me.clone();
        let app = self.ctx.app.clone();

        data.set_grid_busy(true);
        data.set_grid_error(false);
        grid.task = Some(self.ctx.spawn(
            async move {
                let client = app.novel_catalogue(kind).await?;

                client.pages(&[list], genre, page).await
            },
            move |result| {
                let Some(this) = weak.upgrade().filter(|_| lifetime.upgrade().is_some()) else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<NovelsData>();
                let mut state = this.grid.borrow_mut();

                let Some(grid) = state.as_mut() else {
                    return;
                };

                let mut added = Vec::new();
                let opening = grid.cards.is_empty();

                grid.task = None;
                match result {
                    Err(error) => {
                        notice::report("More novels", &error);
                        data.set_grid_error(true);
                    }
                    Ok(pages) => {
                        let answer = pages.into_iter().next();
                        let next = answer.as_ref().and_then(|answer| answer.next);
                        let books = answer.map(|answer| answer.books).unwrap_or_default();

                        let cards = books.into_iter().map(Card::from_book).collect();
                        let count = grid.accept(page, cards, next);
                        let first = grid.cards.len() - count;

                        added.extend(
                            grid.cards[first..]
                                .iter()
                                .enumerate()
                                .map(|(index, card)| this.grid_poster(card, first + index)),
                        );
                        data.set_grid_more(grid.next.is_some());
                        if let NovelRequest::Browse {
                            expanded: Some((_, loaded)),
                            ..
                        } = &mut *this.request.borrow_mut()
                        {
                            *loaded = grid.page;
                        }
                    }
                }

                let resume =
                    grid.next.is_some_and(|next| next <= grid.resume) && !data.get_grid_error();

                let opened = opening && !grid.cards.is_empty();

                drop(state);

                let cards = data.get_grid_cards();

                if let Some(model) = cards.as_any().downcast_ref::<VecModel<Poster>>() {
                    model.extend(added);
                }
                data.set_grid_busy(false);
                this.picture_grid(&ui);
                this.sync_focus(&ui);
                if opened {
                    this.enter_grid(&ui);
                }
                if resume {
                    this.more();
                } else {
                    this.restore_scroll();
                }
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, rc::Rc, sync::Arc};

    use akaru_app::AniListId;

    use super::{
        BARREN_PAGES, Card, Grid, ReadingHistory, RowId, Saved, Shelf, Window, heading_of, reading,
    };

    fn cards(titles: &[&str]) -> Vec<Arc<Card>> {
        titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                Arc::new(Card::anilist(
                    AniListId::new(index as u32 + 1),
                    (*title).into(),
                    String::new(),
                    String::new(),
                    String::new(),
                ))
            })
            .collect()
    }

    fn grid(titles: &[&str]) -> Grid {
        Grid {
            cards: cards(titles),
            list: None,
            hidden: ReadingHistory::default(),
            lifetime: Rc::new(()),
            page: 1,
            next: Some(2),
            barren: 0,
            resume: 1,
            saved: Saved::default(),
            window: Window::default(),
            pictured: BTreeSet::new(),
            task: None,
        }
    }

    #[test]
    fn a_closed_list_leads_back_to_the_heading_that_opened_it() {
        let shelves = ["Continue reading", "Trending", "Popular"].map(|title| Shelf {
            title: title.into(),
            cards: Vec::new(),
        });

        assert_eq!(
            heading_of(&shelves, "Popular"),
            Some(RowId(reading::LISTS + 3))
        );
        assert_eq!(heading_of(&shelves, "Completed"), None);
    }

    #[test]
    fn a_list_that_brings_nothing_new_ends_after_a_few_pages() {
        let mut grid = grid(&["The Lighthouse", "The Harbor"]);

        assert_eq!(grid.accept(2, cards(&["The Harbor", "Snow"]), Some(5)), 1);
        assert_eq!(grid.page, 4);

        for page in 5..4 + BARREN_PAGES {
            assert_eq!(grid.accept(page, cards(&["The harbor"]), Some(page + 1)), 0);
            assert!(grid.next.is_some());
        }

        assert_eq!(grid.accept(8, cards(&["Snow"]), Some(9)), 0);
        assert_eq!((grid.page, grid.next), (8, None));
        assert_eq!(grid.cards.len(), 3);
    }

    #[test]
    fn only_the_covers_around_the_window_are_held() {
        let titles = (0..400).map(|n| format!("Book {n}")).collect::<Vec<_>>();
        let titles = titles.iter().map(String::as_str).collect::<Vec<_>>();
        let mut grid = grid(&titles[..20]);

        grid.window = Window { first: 0, last: 29 };

        let (released, wanted) = grid.turn_window(10);

        assert!(released.is_empty());
        assert_eq!(wanted, (0..20).collect::<Vec<_>>());

        grid.accept(2, cards(&titles[20..]), None);

        let (released, wanted) = grid.turn_window(10);

        assert!(released.is_empty());
        assert_eq!(wanted, (20..50).collect::<Vec<_>>());

        grid.window = Window {
            first: 200,
            last: 229,
        };

        let (released, wanted) = grid.turn_window(10);

        assert_eq!(released, (0..50).collect::<Vec<_>>());
        assert_eq!(wanted, (200..250).collect::<Vec<_>>());
        assert_eq!(grid.pictured.len(), 50);
    }
}
