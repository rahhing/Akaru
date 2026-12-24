use std::{collections::BTreeSet, num::NonZeroUsize, rc::Rc, sync::Arc};

use akaru_app::{NovelKind, NovelList};
use akaru_focus::{Flow, Row};
use slint::{ComponentHandle, Model, VecModel};
use tokio::task::AbortHandle;

use super::{
    Card, Discovery, NovelRequest, NovelsController, arranged, catalogue::normalized,
    discovery::ReadingHistory, model,
};
use crate::{
    AppWindow, NovelsData, focus,
    pages::{Controller, Saved, notice},
};

pub(super) const BASE: i32 = 1_000_000;
pub(super) const GRID: i32 = 61000;
pub(super) const BACK: i32 = 61001;
pub(super) const RETRY: i32 = 61002;

pub(super) struct Grid {
    pub cards: Vec<Arc<Card>>,
    list: Option<NovelList>,
    hidden: ReadingHistory,
    lifetime: Rc<()>,
    page: u32,
    resume: u32,
    saved: Saved,
    task: Option<AbortHandle>,
}

impl Drop for Grid {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl NovelsController {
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

        let (list, more, mut cards) = match catalogue {
            Some((list, more, cards)) => (Some(list), more, cards),
            None => (None, false, shelf.cards),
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
            .map(|(i, card)| self.poster(card, BASE + i as i32))
            .collect();

        let grid = Grid {
            cards,
            hidden,
            lifetime: Rc::new(()),
            list,
            page: 1,
            resume,
            saved: self.save(),
            task: None,
        };

        self.grid.replace(Some(grid));

        if let NovelRequest::Browse { expanded, .. } = &mut *self.request.borrow_mut() {
            *expanded = Some((shelf.title.clone(), 1));
        }
        data.set_grid_title(shelf.title.into());
        data.set_grid_scroll(0.);
        data.set_grid_cards(model(posters));
        data.set_grid_busy(false);
        data.set_grid_error(false);
        data.set_grid_more(more);
        data.set_grid(true);
        self.sync_focus(&ui);
        self.focus.borrow_mut().enter(&ui, focus::row(GRID), 0);
        if resume > 1 && more {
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

        if let NovelRequest::Browse { expanded, .. } = &mut *self.request.borrow_mut() {
            *expanded = None;
        }
        data.set_grid(false);
        data.set_grid_cards(Default::default());
        self.sync_focus(&ui);
        self.restore.set(Some(grid.saved));
        self.restore_scroll();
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
        let Some(list) = grid.list.clone() else {
            return;
        };
        let lifetime = Rc::downgrade(&grid.lifetime);
        let page = grid.page + 1;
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

                grid.task = None;
                match result {
                    Err(error) => {
                        notice::report("More novels", &error);
                        data.set_grid_error(true);
                    }
                    Ok(mut pages) => {
                        let Some(next) = pages.pop() else {
                            return;
                        };
                        let mut known = grid
                            .cards
                            .iter()
                            .map(|card| normalized(&card.title))
                            .collect::<BTreeSet<_>>();

                        for book in next.books {
                            let card = Card::from_book(book);

                            if !grid.hidden.contains(&card) && known.insert(normalized(&card.title))
                            {
                                let poster = this.poster(&card, BASE + grid.cards.len() as i32);

                                grid.cards.push(card);
                                added.push(poster);
                            }
                        }
                        grid.page = page;
                        data.set_grid_more(next.has_more);
                        if let NovelRequest::Browse {
                            expanded: Some((_, count)),
                            ..
                        } = &mut *this.request.borrow_mut()
                        {
                            *count = page;
                        }
                    }
                }

                let resume =
                    grid.page < grid.resume && data.get_grid_more() && !data.get_grid_error();

                drop(state);

                let cards = data.get_grid_cards();

                if let Some(model) = cards.as_any().downcast_ref::<VecModel<crate::Poster>>() {
                    model.extend(added);
                }
                data.set_grid_busy(false);
                this.sync_focus(&ui);
                if resume {
                    this.more();
                } else {
                    this.restore_scroll();
                }
            },
        ));
    }
}
