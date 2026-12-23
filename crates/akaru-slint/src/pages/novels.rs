mod categories;
mod entry;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    future::Future,
    rc::{Rc, Weak},
};

use akaru_app::{
    AniListEntry, AniListId, AniListStatus, BookFormat, MangaTitle, NovelKind, NovelSearchResult,
    PresenceMedia, ReadingError, ReadingProfile, reading_status,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, Target};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use self::entry::{ChapterView, Entry};
use crate::{
    AppWindow, Ids, Notice, NoticeAct, NoticeKind, NovelsData, Poster,
    artwork::{self, Kind},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{
        Context, Controller, Saved, books::reading_page, downloads::live::LiveDownloads, notice,
        shelves,
    },
    presence::{ReadingContext, ReadingKind},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NovelRequest {
    #[default]
    Home,
    Browse {
        tab: i32,
        query: String,
    },
    Provider {
        provider: String,
        item: NovelSearchResult,
        view: ChapterView,
    },
    AniList {
        id: AniListId,
        title: String,
        cover: String,
        banner: String,
    },
}

impl NovelRequest {
    fn page(self) -> Page {
        Page::Novel(Box::new(self))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct ImageSource {
    provider: String,
    url: String,
}

impl ImageSource {
    fn new(provider: &str, url: &str) -> Self {
        if url.starts_with("asset:") && !provider.is_empty() {
            Self {
                provider: provider.to_owned(),
                url: url.to_owned(),
            }
        } else if url.starts_with("https://") || url.starts_with("http://") {
            Self {
                provider: String::new(),
                url: url.to_owned(),
            }
        } else {
            Self::default()
        }
    }
}

struct Card {
    title: String,
    detail: String,
    cover: ImageSource,
    banner: ImageSource,
    page: Page,
}

impl Card {
    fn anilist(
        id: AniListId,
        title: String,
        detail: String,
        cover: String,
        banner: String,
    ) -> Self {
        Self {
            title: title.clone(),
            detail,
            cover: ImageSource::new("", &cover),
            banner: ImageSource::new("", &banner),
            page: NovelRequest::AniList {
                id,
                title,
                cover,
                banner,
            }
            .page(),
        }
    }
}

struct Shelf {
    title: String,
    cards: Vec<Card>,
}

fn list_shelves(entries: Vec<AniListEntry>) -> Vec<Shelf> {
    let mut shelves = Vec::new();

    for status in [
        AniListStatus::Current,
        AniListStatus::Planning,
        AniListStatus::Paused,
        AniListStatus::Completed,
        AniListStatus::Dropped,
    ] {
        let reading = status == AniListStatus::Current;
        let mut cards = entries
            .iter()
            .filter(|item| {
                item.status == status || (reading && item.status == AniListStatus::Repeating)
            })
            .map(|item| {
                let media = item.media.as_ref();
                let title = media
                    .and_then(|m| m.title.clone())
                    .unwrap_or_else(|| format!("AniList #{}", item.key.id));
                let cover = media.and_then(|m| m.cover_url.clone()).unwrap_or_default();
                let detail = if item.progress_volumes > 0 {
                    format!("Volume {}", item.progress_volumes)
                } else {
                    format!("Chapter {}", item.progress)
                };

                Card::anilist(item.key.id, title, detail, cover, String::new())
            })
            .collect::<Vec<_>>();

        if !cards.is_empty() {
            cards.sort_by_cached_key(|card| card.title.to_lowercase());

            let title = if reading {
                "Continue reading"
            } else {
                reading_status(status)
            };

            shelves.push(Shelf {
                title: title.to_owned(),
                cards,
            });
        }
    }
    shelves
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

pub struct NovelsController {
    ctx: Rc<Context>,
    profile: ReadingProfile,
    downloads: Rc<LiveDownloads>,
    me: Weak<Self>,
    focus: RefCell<PageFocus>,
    request: RefCell<NovelRequest>,
    entry: RefCell<Option<Entry>>,
    requested: RefCell<BTreeSet<u32>>,
    metadata: RefCell<BTreeMap<u32, MangaTitle>>,
    shelves: RefCell<BTreeMap<usize, Vec<Shelf>>>,
    images: RefCell<BTreeMap<ImageSource, Image>>,
    header: RefCell<(ImageSource, ImageSource)>,
    pending: Cell<usize>,
    generation: Cell<u64>,
    restore: Cell<Option<Saved>>,
    failed: Cell<bool>,
}

impl NovelsController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        request: NovelRequest,
    ) -> Result<Rc<Self>, ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let data = ui.global::<NovelsData>();
        let entry = matches!(
            request,
            NovelRequest::Provider { .. } | NovelRequest::AniList { .. }
        );
        let editions = matches!(request, NovelRequest::AniList { .. });

        let controller = Rc::new_cyclic(|me: &Weak<Self>| Self {
            ctx: ctx.clone(),
            profile,
            downloads: {
                let weak = me.clone();

                LiveDownloads::watch(ctx, move |key, _, _| {
                    if let Some(this) = weak.upgrade()
                        && let Some(ui) = this.ctx.ui.upgrade()
                    {
                        this.downloads
                            .update_chapters(&ui.global::<NovelsData>().get_chapters(), key);
                    }
                })
            },
            me: me.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_novels()),
                if entry { Exit::ToHistory } else { Exit::ToRail },
            )),
            request: RefCell::new(request.clone()),
            entry: RefCell::default(),
            requested: RefCell::default(),
            metadata: RefCell::default(),
            shelves: RefCell::default(),
            images: RefCell::default(),
            header: RefCell::default(),
            pending: Cell::default(),
            generation: Cell::default(),
            restore: Cell::default(),
            failed: Cell::default(),
        });

        data.set_entry(entry);
        data.set_editions(editions);
        data.set_scroll(0.0);
        data.set_featured(-1);
        data.set_title("".into());
        data.set_byline("".into());
        data.set_genres("".into());
        data.set_description("".into());
        data.set_read_label("".into());
        data.set_available_count(0);
        data.set_read_count(0);
        data.set_category_labels(Default::default());
        data.set_shelves(Default::default());
        data.set_picker_open(false);
        data.set_groups(Default::default());
        data.set_group(0);
        data.set_parts(Default::default());
        data.set_part(0);
        data.set_categories(Default::default());
        data.set_chapters(Default::default());
        data.set_category(0);
        data.set_banner(Image::default());
        data.set_cover(Image::default());
        controller.connect(&data);

        match request {
            NovelRequest::Home => controller.browse(0, String::new()),
            NovelRequest::Browse { tab, query } => controller.browse(tab, query),
            NovelRequest::Provider {
                provider,
                item,
                view,
            } => controller.open_entry(provider, item, view),
            NovelRequest::AniList {
                id,
                title,
                cover,
                banner,
            } => {
                ctx.bind_privacy(ui, PresenceMedia::reading(id.get()));
                data.set_title(title.as_str().into());
                controller.set_images(ImageSource::new("", &cover), ImageSource::new("", &banner));
                controller.browse(0, title);
                if !ctx.offline.get() {
                    let profile = controller.profile.clone();
                    let weak = controller.me.clone();

                    ctx.spawn(
                        async move { profile.manga_title(id).await },
                        move |result| {
                            if let Some(this) = weak.upgrade()
                                && let Ok(title) = result
                            {
                                this.show_title(title);
                            }
                        },
                    );
                }
            }
        }
        Ok(controller)
    }

    fn connect(&self, data: &NovelsData<'_>) {
        macro_rules! callback {
            ($name:ident, |$this:ident $(, $arg:ident)*| $action:expr) => {{
                let weak = self.me.clone();
                data.$name(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $action;
                    }
                });
            }};
        }

        callback!(on_browse, |this, tab, query| this
            .browse(tab, query.to_string()));
        callback!(on_extensions, |this| this
            .ctx
            .open(Page::Extensions(Default::default())));
        callback!(on_select, |this, id| this.select(id));
        callback!(on_open_picker, |this| this.open_picker());
        callback!(on_dismiss_picker, |this| this.back());
        callback!(on_find_category, |this, query| this.find_category(&query));
        callback!(on_accept_picker, |this| this.accept_picker());
        callback!(on_choose, |this, index| {
            this.back();
            this.choose(index);
        });
        callback!(on_choose_group, |this, index| this.choose_group(index));
        callback!(on_choose_part, |this, index| this.choose_part(index));
        callback!(on_artwork, |this, id| this.request_cover(id));
        callback!(on_search, |this, query, unread| this
            .filter(query.to_string(), unread));
        callback!(on_paginate, |this, page| this.paginate(page));
        callback!(on_read, |this, id| this.read(id, false));
        callback!(on_download, |this, id| this.read(id, true));
    }

    fn open_picker(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        self.find_category("");
        data.set_highlight(data.get_category());
        data.set_picker_open(true);
        self.request_sections();
    }

    fn find_category(&self, query: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let needle = query.trim().to_lowercase();

        let indices = data
            .get_categories()
            .iter()
            .enumerate()
            .filter(|(_, section)| section.title.to_lowercase().contains(&needle))
            .map(|(index, _)| index as i32)
            .collect();

        data.set_matches(model(indices));
        data.set_highlight(0);
    }

    fn accept_picker(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        if let Some(index) = data.get_matches().row_data(data.get_highlight() as usize)
            && let Some(section) = data.get_categories().row_data(index as usize)
        {
            data.invoke_choose(section.index);
        }
    }

    fn browse(&self, tab: i32, query: String) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let query = query.trim().to_owned();
        let kind = if tab == 1 {
            NovelKind::WebNovel
        } else {
            NovelKind::LightNovel
        };
        let editions = data.get_editions();

        self.generation.set(self.generation.get().wrapping_add(1));
        self.pending.set(0);
        self.failed.set(false);
        self.shelves.borrow_mut().clear();
        data.set_scroll(0.0);
        data.set_tab(tab);
        data.set_query(query.as_str().into());
        data.set_shelves(Default::default());
        if !editions {
            data.set_featured(-1);
            self.request.replace(NovelRequest::Browse {
                tab,
                query: query.clone(),
            });
            self.set_images(Default::default(), Default::default());
        }

        if kind == NovelKind::LightNovel {
            let app = self.ctx.app.clone();
            let needle = query.to_lowercase();

            self.load(1, async move {
                let cards = app
                    .local_books()
                    .await?
                    .into_iter()
                    .filter(|book| {
                        book.format == BookFormat::Epub
                            && book.title.to_lowercase().contains(&needle)
                    })
                    .map(|book| Card {
                        title: book.title.clone(),
                        detail: "EPUB".to_owned(),
                        cover: Default::default(),
                        banner: Default::default(),
                        page: reading_page(
                            book,
                            ReadingContext {
                                kind: ReadingKind::LightNovel,
                                ..ReadingContext::default()
                            },
                        ),
                    })
                    .collect();

                Ok(vec![Shelf {
                    title: "On this device".into(),
                    cards,
                }])
            });

            if !self.ctx.offline.get() && !editions {
                if query.is_empty() {
                    let profile = self.profile.clone();

                    self.load(0, async move {
                        profile.light_novel_list().await.map(list_shelves)
                    });
                }

                let profile = self.profile.clone();
                let search = query.clone();

                self.load(2, async move {
                    let (title, titles) = if search.is_empty() {
                        (
                            "Trending light novels",
                            profile.trending_light_novels().await?,
                        )
                    } else {
                        ("AniList", profile.light_novel_matches(search).await?)
                    };
                    let cards = titles
                        .into_iter()
                        .filter(|title| title.novel)
                        .map(|item| {
                            Card::anilist(
                                item.id,
                                item.title,
                                "AniList".into(),
                                item.cover,
                                item.banner,
                            )
                        })
                        .collect();

                    Ok(vec![Shelf {
                        title: title.to_owned(),
                        cards,
                    }])
                });
            }
        }

        match self.ctx.app.novel_sources(kind) {
            Ok(providers) => {
                for (index, provider) in providers.into_iter().enumerate() {
                    let app = self.ctx.app.clone();
                    let search = query.clone();

                    self.load(index + 3, async move {
                        let results = if search.is_empty() {
                            app.list_novels(&provider.id).await?
                        } else {
                            app.search_novels(&provider.id, search).await?
                        };
                        let cards = results
                            .into_iter()
                            .map(|item| Card {
                                title: item.title.clone(),
                                detail: if tab == 1 { "Web novel" } else { "Light novel" }
                                    .to_owned(),
                                cover: ImageSource::new(&provider.id, &item.cover),
                                banner: ImageSource::new(&provider.id, &item.banner),
                                page: NovelRequest::Provider {
                                    provider: provider.id.clone(),
                                    item,
                                    view: Default::default(),
                                }
                                .page(),
                            })
                            .collect();

                        Ok(vec![Shelf {
                            title: provider.name,
                            cards,
                        }])
                    });
                }
            }
            Err(error) => {
                notice::report("Novels", &error);
                self.failed.set(true);
            }
        }
        self.render(&ui);
    }

    fn load(
        &self,
        slot: usize,
        work: impl Future<Output = Result<Vec<Shelf>, ReadingError>> + Send + 'static,
    ) {
        let generation = self.generation.get();
        let weak = self.me.clone();

        self.pending.set(self.pending.get() + 1);
        self.ctx.spawn(work, move |result| {
            let Some(this) = weak
                .upgrade()
                .filter(|this| generation == this.generation.get())
            else {
                return;
            };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };

            this.pending.set(this.pending.get() - 1);
            match result {
                Ok(mut shelves) => {
                    shelves.retain(|shelf| !shelf.cards.is_empty());
                    this.shelves.borrow_mut().insert(slot, shelves);
                }
                Err(error) => {
                    notice::report("Novels", &error);
                    this.failed.set(true);
                }
            }
            this.render(&ui);
        });
    }

    fn render(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();
        let sources = self.shelves.borrow();
        let mut id = 0;
        let mut featured = None;
        let mut rows = Vec::new();

        for shelf in sources.values().flatten() {
            let mut cards = Vec::new();

            for card in &shelf.cards {
                if featured.is_none() && !card.banner.url.is_empty() {
                    featured = Some((id, card));
                }
                cards.push(Poster {
                    id,
                    title: card.title.as_str().into(),
                    season: card.detail.as_str().into(),
                    format_line: card.detail.as_str().into(),
                    cover: self.cached(&card.cover),
                    action: "Read".into(),
                    ..Default::default()
                });
                id += 1;
            }
            rows.push(shelves::Shelf {
                title: shelf.title.as_str().into(),
                cards,
            });
        }

        let notice = if self.pending.get() > 0 && rows.is_empty() {
            notice::loading()
        } else if self.failed.get() && rows.is_empty() {
            notice::failed("Novels")
        } else if self.failed.get() {
            Notice {
                title: "Some novels couldn’t be loaded".into(),
                ..notice::failed("Novels")
            }
        } else if !rows.is_empty() {
            Notice::default()
        } else if self.ctx.offline.get() {
            notice::offline()
        } else if data.get_editions() {
            notice::empty(
                "No matching edition yet",
                "Add the book to your library or install a novel source.",
                "Open extensions",
                NoticeAct::Extensions,
            )
        } else if !data.get_query().is_empty() {
            notice::note(
                NoticeKind::NoMatch,
                "No novels match your search",
                "Try another title or fewer words.",
                "",
                NoticeAct::None,
            )
        } else {
            notice::empty(
                if data.get_tab() == 1 {
                    "No web novels here yet"
                } else {
                    "No light novels here yet"
                },
                "Install a novel source or add books to your library.",
                "Open extensions",
                NoticeAct::Extensions,
            )
        };

        shelves::refresh(data.get_shelves(), rows, |model| data.set_shelves(model));
        data.set_notice(notice);
        if !data.get_entry() {
            if let Some((id, card)) = featured.or_else(|| {
                sources
                    .values()
                    .flatten()
                    .flat_map(|shelf| &shelf.cards)
                    .next()
                    .map(|card| (0, card))
            }) {
                let description = match &card.page {
                    Page::Novel(request) => match request.as_ref() {
                        NovelRequest::Provider { item, .. } => {
                            crate::text::strip_markup(&item.synopsis)
                        }
                        _ => String::new(),
                    },
                    _ => String::new(),
                };

                data.set_featured(id);
                data.set_title(card.title.as_str().into());
                data.set_byline(card.detail.as_str().into());
                data.set_description(description.into());
                self.set_images(card.cover.clone(), card.banner.clone());
            } else {
                data.set_featured(-1);
                self.set_images(Default::default(), Default::default());
            }
        }
        self.sync_focus(ui);
        if self.pending.get() == 0 {
            self.restore_scroll();
        }
    }

    fn card<T>(&self, id: i32, value: impl FnOnce(&Card) -> T) -> Option<T> {
        self.shelves
            .borrow()
            .values()
            .flatten()
            .flat_map(|shelf| shelf.cards.iter())
            .nth(usize::try_from(id).ok()?)
            .map(value)
    }

    fn select(&self, id: i32) {
        let Some(page) = self.card(id, |card| card.page.clone()) else {
            return;
        };

        if let NovelRequest::AniList { id, .. } = &*self.request.borrow() {
            let result = match &page {
                Page::Novel(request) => match request.as_ref() {
                    NovelRequest::Provider { provider, item, .. } => {
                        self.profile.remember_novel_edition(provider, &item.id, *id)
                    }
                    _ => Ok(()),
                },
                Page::BookReader(request) => self
                    .profile
                    .remember_book_work(&request.item.key, &PresenceMedia::reading(id.get())),
                _ => Ok(()),
            };

            if let Err(error) = result {
                self.ctx.toast(&crate::text::explain(&error));
                return;
            }
        }
        self.ctx.open(page);
    }

    fn cached(&self, source: &ImageSource) -> Image {
        if source.provider.is_empty() {
            self.ctx.cards.artwork.cached(&source.url)
        } else {
            self.images
                .borrow()
                .get(source)
                .cloned()
                .unwrap_or_default()
        }
    }

    fn request_cover(&self, id: i32) {
        if let Some(cover) = self.card(id, |card| card.cover.clone()) {
            self.request_image(cover, Kind::Cover);
        }
    }

    fn set_images(&self, cover: ImageSource, banner: ImageSource) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        self.header.replace((cover.clone(), banner.clone()));
        data.set_cover(self.cached(&cover));
        data.set_banner(self.cached(&banner));
        self.request_image(cover, Kind::Cover);
        self.request_image(banner, Kind::Banner);
    }

    fn request_image(&self, source: ImageSource, kind: Kind) {
        if source.url.is_empty() {
            return;
        }
        if source.provider.is_empty() {
            if !self.ctx.offline.get() {
                self.ctx.cards.artwork.request(&source.url, kind);
            }
            return;
        }
        if self.images.borrow().contains_key(&source) {
            return;
        }

        let Ok(profile) = self.ctx.app.extensions() else {
            return;
        };
        let weak = self.me.clone();
        let asset = source.clone();
        let width = if kind == Kind::Banner { 1920 } else { 500 };

        self.images
            .borrow_mut()
            .insert(source.clone(), Image::default());
        self.ctx.spawn(
            self.ctx.runtime.spawn_blocking(move || {
                let bytes = profile.asset_image(&asset.provider, &asset.url).ok()?;

                artwork::decode(&bytes, width).ok()
            }),
            move |result| {
                if let Some(this) = weak.upgrade()
                    && let Ok(Some(pixels)) = result
                {
                    let image = Image::from_rgba8(pixels);

                    this.images
                        .borrow_mut()
                        .insert(source.clone(), image.clone());
                    this.paint(&source, &image);
                }
            },
        );
    }

    fn paint(&self, source: &ImageSource, image: &Image) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let header = self.header.borrow();

        if &header.0 == source {
            data.set_cover(image.clone());
        }
        if &header.1 == source {
            data.set_banner(image.clone());
        }

        self.paint_sections(&data, source, image);
        for (row, shelf) in data
            .get_shelves()
            .iter()
            .zip(self.shelves.borrow().values().flatten())
        {
            for (index, card) in shelf.cards.iter().enumerate() {
                if &card.cover == source
                    && let Some(mut poster) = row.entries.row_data(index)
                {
                    poster.cover = image.clone();
                    row.entries.set_row_data(index, poster);
                }
            }
        }
    }

    fn sync_focus(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();

        notice::offer(&self.focus, ui, &data.get_notice());

        let mut rows = Vec::new();

        if !data.get_entry() {
            rows.push(Row::new(focus::row(1), Flow::Horizontal, focus::indexed(2)));
            rows.push(Row::new(focus::row(2), Flow::Horizontal, focus::indexed(3)));
        } else {
            let actions = (!data.get_read_label().is_empty())
                .then_some(0)
                .into_iter()
                .chain(ui.global::<crate::DiscordData>().get_enabled().then_some(1))
                .chain((data.get_categories().row_count() > 1).then_some(2));

            rows.push(Row::new(
                focus::row(1),
                Flow::Horizontal,
                focus::keyed(actions),
            ));
        }
        if data.get_entry() && !data.get_editions() {
            if data.get_groups().row_count() > 1 {
                rows.push(Row::new(
                    focus::row(2),
                    Flow::Horizontal,
                    focus::indexed(data.get_groups().row_count()),
                ));
            }
            if data.get_categories().row_count() > 1 {
                rows.push(Row::new(
                    focus::row(5),
                    Flow::Horizontal,
                    focus::indexed(data.get_categories().row_count()),
                ));
            }
            if data.get_parts().row_count() > 1 {
                rows.push(Row::new(
                    focus::row(3),
                    Flow::Horizontal,
                    focus::indexed(data.get_parts().row_count()),
                ));
            }
            rows.push(Row::new(
                focus::row(4),
                Flow::Vertical,
                focus::indexed(data.get_chapters().row_count()),
            ));
        }

        for (index, shelf) in data.get_shelves().iter().enumerate() {
            rows.push(Row::new(
                focus::row(index as i32 + 3),
                Flow::Horizontal,
                focus::keyed(shelf.entries.iter().map(|card| card.id)),
            ));
        }
        self.focus.borrow_mut().set_rows(rows);
        self.focus.borrow().sync(ui);
    }

    fn restore_scroll(&self) {
        if let Some(saved) = self.restore.take()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            if let Some(focus) = saved.focus {
                self.focus
                    .borrow_mut()
                    .prefer(Target::item(focus.section, focus.row, focus.item));
                self.focus.borrow().sync(&ui);
            }
            ui.global::<NovelsData>().set_scroll(saved.scroll);
        }
    }
}

impl Controller for NovelsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<NovelsData>();

        if !data.get_picker_open() {
            return false;
        }
        data.set_picker_open(false);
        ui.invoke_reclaim_keys();
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<NovelsData>();

        if !data.get_picker_open() {
            return None;
        }

        match pressed.routed().intent {
            Some(Intent::Dismiss | Intent::Back) => return Some(self.back()),
            Some(Intent::Move(direction)) => {
                let step = if matches!(direction, Direction::Up | Direction::Left) {
                    -1
                } else {
                    1
                };
                let count = data.get_matches().row_count() as i32;

                if count > 0 {
                    data.set_highlight((data.get_highlight() + step).rem_euclid(count));
                }
            }
            Some(Intent::Activate) if !pressed.repeat => self.accept_picker(),
            _ => {}
        }
        Some(true)
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let data = ui.global::<NovelsData>();
        let item = focus::item_value(focus);

        match focus.row.0 {
            1 if data.get_entry() && item == 2 => self.open_picker(),
            1 if data.get_entry() && item == 1 => ui.global::<crate::DiscordData>().invoke_toggle(),
            1 if data.get_entry() => self.read(-1, false),
            1 => self.browse(item, String::new()),
            2 if data.get_entry() => self.choose_group(item),
            2 if item == 2 => data.invoke_extensions(),
            2 => self.browse(data.get_tab(), data.get_query().to_string()),
            5 if data.get_entry() && !data.get_editions() => {
                if let Some(category) = data.get_categories().row_data(item as usize) {
                    self.choose(category.index);
                }
            }
            3 if data.get_entry() && !data.get_editions() => self.choose_part(item),
            4 if data.get_entry() && !data.get_editions() => {
                if let Some(chapter) = data.get_chapters().row_data(item as usize) {
                    self.read(chapter.index, false);
                }
            }
            _ => self.select(item),
        }
        true
    }

    fn artwork(&self, url: &str, image: &Image) {
        if url.starts_with("https://") || url.starts_with("http://") {
            self.paint(&ImageSource::new("", url), image);
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx
            .ui
            .upgrade()
            .map_or(0.0, |ui| ui.global::<NovelsData>().get_scroll())
    }

    fn restore(&self, saved: Saved) {
        self.restore.set(Some(saved));
    }

    fn current_page(&self, _ui: &AppWindow) -> Option<Page> {
        let mut request = self.request.borrow().clone();

        if let NovelRequest::Provider { view, .. } = &mut request
            && let Some(entry) = self.entry.borrow().as_ref()
        {
            *view = entry.view();
        }
        Some(request.page())
    }
}
