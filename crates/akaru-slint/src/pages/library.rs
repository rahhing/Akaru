use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    num::NonZeroUsize,
    ops::Range,
    rc::{Rc, Weak},
};

use akaru_app::{
    Card, CollectionStatus, CollectionView, LibraryQuery, LibrarySort, ServerLibrary,
    ServerLibraryQuery, ServerLibrarySort,
};
use akaru_focus::{Flow, Focus, ItemKey, Row, RowId, Target};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use super::{Context, Controller, Saved, backdrop::Backdrop, libraries::Shelf, notice};
use crate::{
    AppWindow, Episode, HomeRail, Ids, LibraryData, Notice, NoticeAct, NoticeKind, Poster,
    artwork::Kind,
    cards::{Fetch, install_episode_art},
    diff_model::{Binding, DiffModel, RowChange, bind},
    focus::{self, Exit, PageFocus},
    navigation::Page,
};

const SORTS: [LibrarySort; 4] = [
    LibrarySort::CatalogOrder,
    LibrarySort::Title,
    LibrarySort::Newest,
    LibrarySort::Score,
];
const SORT_NAMES: [&str; 4] = ["Library order", "Title", "Newest", "Score"];

pub enum Source {
    Offline(Shelf),
    Server(ServerLibrary),
}

impl Source {
    fn name(&self) -> &str {
        match self {
            Self::Offline(shelf) => shelf.name,
            Self::Server(library) => &library.name,
        }
    }

    fn searchable(&self) -> bool {
        matches!(self, Self::Offline(_))
    }

    fn sorts(&self) -> usize {
        if self.searchable() {
            SORTS.len()
        } else {
            SORTS.len() - 1
        }
    }
}
const PREFETCH_ROWS: usize = 2;
const KEEP_ROWS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub first: usize,
    pub last: usize,
}

impl Window {
    pub fn fetch(self, columns: usize, len: usize) -> Range<usize> {
        let end = self
            .last
            .saturating_add(1 + columns * PREFETCH_ROWS)
            .min(len);

        self.first.min(end)..end
    }

    pub fn needs_more(self, columns: usize, len: usize) -> bool {
        self.last.saturating_add(1 + columns * PREFETCH_ROWS) > len
    }

    pub fn keep(self, columns: usize, len: usize) -> Range<usize> {
        let start = self.first.saturating_sub(columns * KEEP_ROWS);
        let end = self.last.saturating_add(1 + columns * KEEP_ROWS).min(len);

        start.min(end)..end
    }
}

pub struct LibraryController {
    ctx: Rc<Context>,
    me: Weak<Self>,
    focus: RefCell<PageFocus>,
    source: Source,
    continue_row: RowId,
    sorts_row: RowId,
    grid_row: RowId,
    model: Rc<DiffModel<Poster>>,
    resume: Rc<DiffModel<Episode>>,
    collection: RefCell<Option<CollectionView>>,
    binding: RefCell<Option<Binding<Card>>>,
    resume_binding: RefCell<Option<Binding<Card>>>,
    paging: RefCell<Option<Binding<CollectionStatus>>>,
    paging_model: Rc<DiffModel<CollectionStatus>>,
    query_task: RefCell<Option<tokio::task::AbortHandle>>,
    resume_task: RefCell<Option<tokio::task::AbortHandle>>,
    generation: Cell<u64>,
    query_failed: Cell<bool>,
    window: Cell<Window>,
    columns: Cell<usize>,
    cover: Cell<Kind>,
    pictured: RefCell<BTreeSet<usize>>,
    backdrop: Rc<Backdrop>,
    pending_scroll: Cell<Option<f32>>,
}

fn ui_search(ctx: &Context) -> bool {
    ctx.ui
        .upgrade()
        .is_some_and(|ui| !ui.global::<LibraryData>().get_search().is_empty())
}

fn cover_kind(ui: &AppWindow) -> Kind {
    Kind::for_card(u32::try_from(ui.get_library_cover_pixels()).unwrap_or_default())
}

impl LibraryController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        source: Source,
        initial: Option<CollectionView>,
    ) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let data = ui.global::<LibraryData>();

        let controller = Rc::new_cyclic(|me: &Weak<Self>| {
            let model = DiffModel::new();
            let weak = me.clone();

            model.observe(move |changes: &[RowChange]| {
                if let Some(controller) = weak.upgrade() {
                    controller.changed(changes);
                }
            });

            let paging_model = DiffModel::<CollectionStatus>::new();
            let weak_paging = me.clone();

            paging_model.observe(move |_| {
                if let Some(controller) = weak_paging.upgrade() {
                    controller.update_paging_status();
                }
            });

            let resume = DiffModel::new();
            let weak = me.clone();

            resume.observe(move |_| {
                if let Some(controller) = weak.upgrade() {
                    controller.rebuild();
                    controller.backdrop.refresh();
                }
            });

            let weak = me.clone();
            let subject_owner = me.clone();

            let backdrop = Backdrop::new(
                ui,
                ctx.cards.artwork.clone(),
                |ui, image| show_banner(&ui.global::<LibraryData>(), image),
                move || {
                    weak.upgrade()
                        .map_or_else(Vec::new, |library| library.backdrop_candidates())
                },
                move |url| {
                    subject_owner
                        .upgrade()
                        .map_or_else(crate::Slide::default, |library| {
                            library.spotlight_subject(url)
                        })
                },
            );

            Self {
                ctx: ctx.clone(),
                me: me.clone(),
                focus: RefCell::new(PageFocus::with_chrome(
                    ui,
                    focus::section(ids.get_library()),
                    Exit::ToHistory,
                )),
                source,
                continue_row: focus::row(ids.get_library_continue_row()),
                sorts_row: focus::row(ids.get_library_sorts_row()),
                grid_row: focus::row(ids.get_library_grid_row()),
                model,
                resume,
                collection: RefCell::new(None),
                binding: RefCell::new(None),
                resume_binding: RefCell::new(None),
                paging: RefCell::new(None),
                paging_model,
                query_task: RefCell::new(None),
                resume_task: RefCell::new(None),
                generation: Cell::new(0),
                query_failed: Cell::new(false),
                window: Cell::new(Window::default()),
                columns: Cell::new(usize::try_from(data.get_columns()).unwrap_or(1).max(1)),
                cover: Cell::new(cover_kind(ui)),
                pictured: RefCell::new(BTreeSet::new()),
                backdrop,
                pending_scroll: Cell::new(None),
            }
        });

        let searchable = controller.source.searchable();

        data.set_name(controller.source.name().into());
        data.set_searchable(searchable);
        data.set_sorts(ModelRc::new(VecModel::from(
            SORT_NAMES[..controller.source.sorts()]
                .iter()
                .copied()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        data.set_notice(Notice::default());
        controller.backdrop.connect(ui, String::new());
        data.set_sort(0);
        data.set_search(SharedString::new());
        data.set_scroll(0.0);
        data.set_posters(ModelRc::from(controller.model.clone()));
        data.set_continue_watching(HomeRail {
            kind: 1,
            row: ids.get_library_continue_row(),
            title: "Continue watching".into(),
            episodes: ModelRc::from(controller.resume.clone()),
            ..Default::default()
        });
        controller.connect(ui);
        controller.load_continue_watching();

        if let Some(collection) = initial {
            controller.bind_collection(collection);
        } else {
            controller.requery();
        }

        let content = controller.focus.borrow().content();

        controller
            .focus
            .borrow_mut()
            .prefer(Target::row(content, controller.grid_row));
        controller
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<LibraryData>();
        let weak = Rc::downgrade(self);

        data.on_open_title(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.open_title(id);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_episode(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.ctx.resume(id, &controller.resume);
            }
        });

        let weak = Rc::downgrade(&self.backdrop);

        data.on_focus_backdrop(move |url| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.focus(url.as_str());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_window_changed(move |first, last| {
            if let Some(controller) = weak.upgrade() {
                controller.window_changed(first, last);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_covers_resized(move || {
            if let Some(controller) = weak.upgrade() {
                controller.covers_resized();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_sort_selected(move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.requery();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search_edited(move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.requery();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_field_claimed(move |key| {
            if let Some(controller) = weak.upgrade() {
                controller.claim_field(key);
            }
        });
    }

    fn load_continue_watching(&self) {
        match &self.source {
            Source::Offline(shelf) => {
                self.bind_continue_watching(self.ctx.app.continue_watching(shelf.kind));
            }
            Source::Server(library) => {
                let app = self.ctx.app.clone();
                let library = library.clone();
                let weak = self.me.clone();

                let task = self.ctx.spawn(
                    async move {
                        app.server_library_continue(library.server, library.id)
                            .await
                    },
                    move |result| {
                        if let Some(controller) = weak.upgrade()
                            && let Ok(collection) = result
                        {
                            controller.bind_continue_watching(collection);
                        }
                    },
                );

                *self.resume_task.borrow_mut() = Some(task);
            }
        }
    }

    fn bind_continue_watching(&self, collection: CollectionView) {
        let cards = self.ctx.cards.clone();

        *self.resume_binding.borrow_mut() = bind(&self.resume, collection.view(), move |card| {
            cards.wide(&card)
        })
        .ok();
    }

    fn requery(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<LibraryData>();
        let sort = usize::try_from(data.get_sort())
            .ok()
            .and_then(|index| SORTS.get(index))
            .copied()
            .unwrap_or_default();

        match &self.source {
            Source::Offline(shelf) => {
                let query = LibraryQuery {
                    search: data.get_search().to_string(),
                    sort,
                    ..shelf.query()
                };

                self.bind_collection(self.ctx.app.library(query));
            }
            Source::Server(library) => {
                let sort = match sort {
                    LibrarySort::Title => ServerLibrarySort::Title,
                    LibrarySort::Newest => ServerLibrarySort::Newest,
                    _ => ServerLibrarySort::CatalogOrder,
                };
                let query = ServerLibraryQuery {
                    sort,
                    ..Default::default()
                };
                let generation = self.generation.get() + 1;
                let weak = self.me.clone();
                let app = self.ctx.app.clone();
                let library = library.clone();

                if let Some(task) = self.query_task.borrow_mut().take() {
                    task.abort();
                }

                self.generation.set(generation);
                self.query_failed.set(false);
                self.notify(notice::loading());

                let task = self.ctx.spawn(
                    async move { app.server_library(library.server, library.id, query).await },
                    move |result| {
                        if let Some(controller) = weak
                            .upgrade()
                            .filter(|controller| controller.generation.get() == generation)
                        {
                            match result {
                                Ok(collection) => controller.bind_collection(collection),
                                Err(error) => {
                                    controller.query_failed.set(true);
                                    controller.notify(notice::failure("This library", &error));
                                }
                            }
                        }
                    },
                );

                *self.query_task.borrow_mut() = Some(task);
            }
        }
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<LibraryData>().set_notice(notice.clone());
            notice::offer(&self.focus, &ui, &notice);
        }
    }

    fn bind_collection(&self, collection: CollectionView) {
        let cards = self.ctx.cards.clone();

        self.binding.borrow_mut().take();
        self.paging.borrow_mut().take();
        self.pictured.borrow_mut().clear();
        *self.binding.borrow_mut() = bind(&self.model, collection.view(), move |card| {
            let mut poster = cards.poster(&card, Fetch::Later);

            if poster.cover.size().width == 0 {
                poster.cover = cards.artwork.card_stand_in(&poster.cover_url);
            }
            poster
        })
        .ok();

        *self.paging.borrow_mut() = collection
            .paging_status()
            .and_then(|status| bind(&self.paging_model, status, std::convert::identity).ok());
        *self.collection.borrow_mut() = Some(collection);
        self.update_paging_status();
    }

    fn backdrop_candidates(&self) -> Vec<String> {
        let protect = super::backdrop::protecting(&self.ctx);
        let window = self.window.get();
        let posters = self.model.rows();
        let resume = self.resume.rows();

        posters
            .iter()
            .skip(window.first)
            .take(window.last.saturating_sub(window.first).saturating_add(1))
            .filter(|poster| !self.ctx.cards.conceals(poster.id, &poster.title))
            .map(|poster| poster.banner_url.to_string())
            .chain(
                resume
                    .iter()
                    .filter(|episode| !protect || !episode.unseen)
                    .filter(|episode| !self.ctx.cards.conceals(episode.id, &episode.series))
                    .map(|episode| episode.backdrop_url.to_string()),
            )
            .collect()
    }

    fn spotlight_subject(&self, url: &str) -> crate::Slide {
        if let Some(poster) = self
            .model
            .rows()
            .iter()
            .find(|poster| poster.banner_url == url)
        {
            return super::backdrop::poster_subject(&self.ctx, poster);
        }
        self.resume
            .rows()
            .iter()
            .find(|episode| episode.backdrop_url == url)
            .map_or_else(crate::Slide::default, |episode| {
                self.backdrop.episode_subject(&self.ctx, episode)
            })
    }

    fn update_paging_status(&self) {
        let collection = self.collection.borrow();
        let Some(collection) = collection.as_ref() else {
            return;
        };
        let status = collection
            .paging_status()
            .and_then(|status| status.snapshot().front().cloned());

        let message = match status {
            Some(CollectionStatus::Failed(_)) => Notice {
                title: "More titles couldn’t be loaded".into(),
                ..notice::failed("This library")
            },
            Some(CollectionStatus::Loading) => notice::loading(),
            _ if !collection.view().snapshot().is_empty() => Notice::default(),
            _ if ui_search(&self.ctx) => notice::note(
                NoticeKind::NoMatch,
                "No titles match your search",
                "Try another word.",
                "",
                NoticeAct::None,
            ),
            _ => notice::empty(
                "This library is empty",
                "Titles appear here after they are added to the library.",
                "Try again",
                NoticeAct::Retry,
            ),
        };

        self.notify(message);
        if let Some(ui) = self.ctx.ui.upgrade() {
            let count = collection
                .total_count()
                .map(|count| count.to_string())
                .unwrap_or_default();

            ui.global::<LibraryData>().set_count(count.into());
        }
    }

    fn claim_field(&self, key: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let mut focus = self.focus.borrow_mut();

        let content = focus.content();

        focus.focus_on(Target::item(
            content,
            self.sorts_row,
            ItemKey(u64::from(key.unsigned_abs())),
        ));
        focus.sync(&ui);
    }

    fn open_title(&self, id: i32) {
        match self.ctx.cards.key(id) {
            Some(key) => self.ctx.open(Page::title(key)),
            None => self.ctx.toast("Couldn’t find this title"),
        }
    }

    fn window_changed(&self, first: i32, last: i32) {
        let window = Window {
            first: usize::try_from(first).unwrap_or_default(),
            last: usize::try_from(last).unwrap_or_default(),
        };

        self.window.set(window);
        self.refresh_columns();

        if let Some(collection) = self.collection.borrow().as_ref() {
            collection.set_viewport(window.first, window.last);

            if window.needs_more(self.columns.get(), self.model.len()) {
                collection.load_more();
            }
        }

        self.picture();
        self.backdrop.refresh();
    }

    fn refresh_columns(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let columns = usize::try_from(ui.global::<LibraryData>().get_columns())
            .unwrap_or(1)
            .max(1);

        if self.columns.replace(columns) != columns {
            self.rebuild();
        }
    }

    fn covers_resized(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let cover = cover_kind(&ui);

        if self.cover.replace(cover) != cover {
            self.pictured.borrow_mut().clear();
            self.picture();
        }
    }

    fn picture(&self) {
        let columns = self.columns.get();
        let len = self.model.len();
        let window = self.window.get();

        let fetch = window.fetch(columns, len);
        let keep = window.keep(columns, len);
        let artwork = &self.ctx.cards.artwork;
        let cover = self.cover.get();
        let mut pictured = self.pictured.borrow_mut();

        let released: Vec<usize> = pictured
            .iter()
            .copied()
            .filter(|row| !keep.contains(row))
            .collect();

        for row in &released {
            pictured.remove(row);
        }

        self.model.patch_rows(released, |poster| {
            poster.cover = Image::default();
            true
        });

        let wanted: Vec<usize> = fetch.filter(|row| !pictured.contains(row)).collect();

        if !wanted.is_empty() {
            artwork.prefer_new_requests();
        }

        let mut ready = Vec::new();

        for row in wanted {
            let Some(url) = self
                .model
                .rows()
                .get(row)
                .map(|poster| poster.cover_url.clone())
            else {
                continue;
            };

            match artwork.picture(&url, cover) {
                Some(image) => ready.push((row, image)),
                None => artwork.request(&url, cover),
            }
        }

        for (row, _) in &ready {
            pictured.insert(*row);
        }

        drop(pictured);

        for (row, image) in ready {
            self.model.patch_rows([row], |poster| {
                poster.cover = image.clone();
                true
            });
        }
    }

    fn changed(&self, changes: &[RowChange]) {
        let structural = changes
            .iter()
            .any(|change| !matches!(change, RowChange::Changed { .. }));

        if !structural {
            return;
        }

        if changes
            .iter()
            .any(|change| matches!(change, RowChange::Reset))
        {
            self.pictured.borrow_mut().clear();
        }

        self.update_paging_status();
        self.rebuild();
        self.backdrop.refresh();

        if let Some(controller) = self.me.upgrade() {
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                controller.picture();
            });
        }
    }

    fn rebuild(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let columns = NonZeroUsize::new(self.columns.get()).unwrap_or(NonZeroUsize::MIN);
        let rows = [
            Row::new(
                self.sorts_row,
                Flow::Horizontal,
                focus::keyed(
                    (0..self.source.sorts() + usize::from(self.source.searchable()))
                        .map(|i| (i + usize::from(!self.source.searchable())) as i32),
                ),
            ),
            Row::new(
                self.continue_row,
                Flow::Horizontal,
                focus::indexed(self.resume.len()),
            ),
            Row::new(
                self.grid_row,
                Flow::Grid { columns },
                focus::indexed(self.model.len()),
            ),
        ];
        let mut focus = self.focus.borrow_mut();

        if focus.set_rows(rows) {
            focus.sync(&ui);
        }

        drop(focus);

        if !self.model.is_empty()
            && let Some(scroll) = self.pending_scroll.take()
        {
            ui.global::<LibraryData>().set_scroll(scroll);
        }
    }
}

impl Controller for LibraryController {
    fn retry(&self) -> bool {
        let repeats_the_query = self.query_failed.take();

        if repeats_the_query {
            self.requery();
        }

        repeats_the_query
    }

    fn concealed_changed(&self) {
        self.backdrop.reconsider();
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        let index = focus::item_index(focus);

        if focus.row == self.continue_row {
            let id = self.resume.rows().get(index).map(|episode| episode.id);

            return id.is_some_and(|id| self.ctx.resume(id, &self.resume));
        }

        if focus.row == self.sorts_row {
            if let Some(sort) = usize::try_from(focus::item_value(focus))
                .ok()
                .and_then(|key| key.checked_sub(1))
                .filter(|sort| *sort < self.source.sorts())
            {
                ui.global::<LibraryData>()
                    .set_sort(i32::try_from(sort).unwrap_or_default());
                self.requery();
            }
            return true;
        }

        let id = self.model.rows().get(index).map(|poster| poster.id);

        match id {
            Some(id) => {
                self.open_title(id);
                true
            }
            None => false,
        }
    }

    fn field(&self, focus: Focus) -> bool {
        self.source.searchable() && focus.row == self.sorts_row && focus.item == ItemKey(0)
    }

    fn artwork(&self, url: &str, image: &Image) {
        let keep = self.window.get().keep(self.columns.get(), self.model.len());
        let cover = self.cover.get();
        let mut pictured = self.pictured.borrow_mut();

        let matching: Vec<usize> = keep
            .filter(|row| {
                self.model.rows().get(*row).is_some_and(|poster| {
                    poster.cover_url == url || cover.key(&poster.cover_url) == url
                })
            })
            .collect();

        pictured.extend(matching.iter().copied());
        drop(pictured);

        self.model.patch_rows(matching, |poster| {
            poster.cover = image.clone();
            true
        });

        install_episode_art(&self.resume, url, image);
        self.backdrop.artwork(url, image);
    }

    fn leave(&self) {
        if let Some(task) = self.query_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.resume_task.borrow_mut().take() {
            task.abort();
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<LibraryData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        if let Some(focus) = saved.focus {
            self.focus
                .borrow_mut()
                .prefer(Target::item(focus.section, focus.row, focus.item));
        }

        self.pending_scroll.set(Some(saved.scroll));
        self.rebuild();
    }
}

pub(super) fn show_banner(data: &LibraryData<'_>, image: Image) {
    data.set_banner(image);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetching_runs_two_rows_past_the_window() {
        let window = Window {
            first: 10,
            last: 29,
        };

        assert_eq!(window.fetch(5, 1000), 10..40);
        assert_eq!(window.fetch(5, 32), 10..32);
    }

    #[test]
    fn keeping_spans_four_rows_each_side() {
        let window = Window {
            first: 10,
            last: 29,
        };

        assert_eq!(window.keep(5, 1000), 0..50);
        assert_eq!(window.keep(5, 8), 0..8);
    }

    #[test]
    fn more_rows_load_once_the_prefetch_reaches_the_end() {
        let window = Window {
            first: 10,
            last: 29,
        };

        assert!(!window.needs_more(5, 40));
        assert!(window.needs_more(5, 39));
    }
}
