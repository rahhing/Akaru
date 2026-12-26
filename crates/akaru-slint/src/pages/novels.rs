pub(crate) mod catalogue;
mod categories;
mod discovery;
mod entry;
mod grid;
mod providers;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    future::Future,
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListCardMedia, AniListEntry, AniListId, AniListStatus, BookFormat, MangaTitle, NOVEL_GENRES,
    NovelKind, NovelSearchResult, PresenceMedia, ReadingError, ReadingProfile,
};
use akaru_focus::{Direction, Flow, Focus, Intent, Row, Target};
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, VecModel};

use self::{
    catalogue::{names, normalized, series},
    discovery::Discovery,
    entry::{ChapterView, Entry},
};
use crate::{
    AppWindow, Feature, Feed, Ids, Notice, NoticeAct, NoticeKind, NovelsData, Poster, Slide,
    artwork::{self, Kind},
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::{ExtensionShelf, Page},
    pages::{
        Context, Controller, Saved, books::reading_page, downloads::live::LiveDownloads, home,
        notice, reading, shelves,
    },
    presence::{ReadingContext, ReadingKind},
    styles::ShelfState,
};

const NOVEL_CARDS: i32 = 6;
const READ_ITEM: i32 = 0;
const PRIVACY_ITEM: i32 = 1;
const PICKER_ITEM: i32 = 2;
const STORY_ITEM: i32 = 3;
const CREDIT_ITEM: i32 = 4;
const EDITIONS_ROW: i32 = 3;
const ENOUGH_WIDE_PICTURES: usize = 5;
pub(crate) const PATIENCE: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NovelRequest {
    #[default]
    Home,
    Browse {
        expanded: Option<(String, u32)>,
        genre: i32,
        tab: i32,
        query: String,
    },
    Provider {
        provider: String,
        item: NovelSearchResult,
        view: ChapterView,
    },
    Catalogue {
        id: u32,
        title: String,
        cover: String,
        banner: String,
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

pub(super) type Cache = reading::Recent<(String, String), Cached>;

#[derive(Clone)]
pub(super) struct Cached {
    chapters: Arc<[(String, String)]>,
    item: NovelSearchResult,
    anilist: Option<u32>,
}

#[derive(Clone, Default)]
struct Progress {
    action: String,
    fraction: f32,
    unread: usize,
    started: bool,
    completed: bool,
}

impl Cached {
    fn progress(&self, profile: &ReadingProfile) -> (Progress, String) {
        let positions = self
            .chapters
            .iter()
            .map(|(key, _)| {
                profile
                    .book_position(key)
                    .ok()
                    .flatten()
                    .map(|p| p.complete)
            })
            .collect::<Vec<_>>();
        self.describe(&positions)
    }

    fn describe(&self, positions: &[Option<bool>]) -> (Progress, String) {
        let count = self.chapters.len();
        let unread = positions.iter().filter(|p| p.is_none()).count();
        let read = positions.iter().filter(|p| **p == Some(true)).count();

        let started = unread != count;
        let resume = positions
            .iter()
            .rposition(|p| *p == Some(false))
            .or_else(|| positions.iter().position(Option::is_none))
            .unwrap_or_default();
        let number = self
            .chapters
            .get(resume)
            .map(|(_, n)| n.as_str())
            .unwrap_or_default();
        let detail = if read == count {
            "Completed".into()
        } else if number.is_empty() {
            format!("{read} of {count} chapters")
        } else {
            format!("Chapter {number} of {count}")
        };
        (
            Progress {
                action: reading::action(number, started && read < count),
                fraction: read as f32 / count.max(1) as f32,
                unread,
                started,
                completed: read == count,
            },
            detail,
        )
    }
}

#[derive(Clone)]
struct Card {
    progress: Progress,
    source: Option<NovelRequest>,
    description: String,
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
            progress: Default::default(),
            source: None,
            description: String::new(),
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

    fn fit(&self, names: &BTreeSet<String>, linked: &BTreeSet<(String, String)>) -> Option<u8> {
        if let Page::Novel(request) = &self.page
            && let NovelRequest::Provider { provider, item, .. } = request.as_ref()
            && linked.contains(&(provider.clone(), item.id.clone()))
        {
            return Some(0);
        }
        if !names.contains(&series(&self.title)) {
            return None;
        }

        Some(match (self.progress.started, self.progress.completed) {
            (true, false) => 1,
            (false, _) => 2,
            (true, true) => 3,
        })
    }
}

#[derive(Clone)]
struct Shelf {
    title: String,
    cards: Vec<Arc<Card>>,
    state: ShelfState,
}

const SIMILAR: &str = "Similar novels";
const CONTINUE: &str = "Continue reading";

impl Shelf {
    fn ready(title: impl Into<String>, cards: Vec<Arc<Card>>) -> Self {
        Self {
            title: title.into(),
            cards,
            state: ShelfState::Ready,
        }
    }

    fn waiting(title: impl Into<String>) -> Self {
        Self {
            state: ShelfState::Loading,
            ..Self::ready(title, Vec::new())
        }
    }

    fn holds_editions(&self) -> bool {
        self.title != SIMILAR
    }
}

fn arranged(sources: &BTreeMap<usize, Vec<Shelf>>, browsing: bool) -> Vec<Shelf> {
    let mut shelves = sources
        .iter()
        .filter(|(slot, _)| {
            **slot != providers::HISTORY && (!browsing || **slot < providers::FIRST_SOURCE)
        })
        .flat_map(|(_, rows)| rows)
        .cloned()
        .collect::<Vec<_>>();

    if !browsing {
        return shelves;
    }

    let mut continuing = Vec::new();
    let mut completed = Vec::new();
    let mut unread = Vec::new();
    let mut seen = BTreeSet::new();

    for (&slot, lists) in sources.range(..providers::FIRST_SOURCE) {
        for shelf in lists {
            for card in &shelf.cards {
                if !card.progress.started || !seen.insert(card.title.as_str()) {
                    continue;
                }
                if card.progress.unread > 0 {
                    unread.push(card.clone());
                }
                if slot != 0 {
                    if card.progress.completed {
                        completed.push(card.clone());
                    } else {
                        continuing.push(card.clone());
                    }
                }
            }
        }
    }

    for (title, cards) in [
        (CONTINUE, continuing),
        ("Completed", completed),
        ("New chapters", unread),
    ] {
        if cards.is_empty() {
            continue;
        }
        if let Some(shelf) = shelves.iter_mut().find(|shelf| shelf.title == title) {
            for card in cards {
                if !shelf.cards.iter().any(|other| other.title == card.title) {
                    shelf.cards.push(card);
                }
            }
        } else {
            let at = if title == CONTINUE { 0 } else { shelves.len() };

            shelves.insert(at, Shelf::ready(title, cards));
        }
    }

    shelves
}

fn features(shelves: &[Shelf], shown: i32, is_concealed: impl Fn(i32, &str) -> bool) -> Vec<i32> {
    let mut seen = BTreeSet::new();

    let mut choices = shelves
        .iter()
        .flat_map(|shelf| {
            shelf
                .cards
                .iter()
                .map(|card| (shelf.title == CONTINUE, card))
        })
        .zip(0..)
        .filter(|((_, card), id)| {
            !is_concealed(*id, &card.title) && seen.insert(card.title.as_str())
        })
        .map(|((is_being_read, card), id)| {
            let is_upright = card.banner.url.is_empty();

            (id != shown, !is_being_read && is_upright, id)
        })
        .collect::<Vec<_>>();

    let wide = choices
        .iter()
        .filter(|(_, is_upright, _)| !is_upright)
        .count();

    if wide >= ENOUGH_WIDE_PICTURES {
        choices.retain(|(is_other, is_upright, _)| !(*is_other && *is_upright));
    }
    choices.sort_by_key(|(is_other, is_upright, id)| (*is_other, *is_upright, *id));
    choices.truncate(reading::LIMIT);
    choices.sort_by_key(|(_, is_upright, id)| (*is_upright, *id));
    choices.into_iter().map(|(_, _, id)| id).collect()
}

fn list_shelves(
    entries: Vec<(AniListEntry, AniListCardMedia)>,
    cached: &BTreeMap<(String, String), Cached>,
    profile: &ReadingProfile,
) -> Vec<Shelf> {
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
            .filter(|(item, _)| {
                item.status == status || (reading && item.status == AniListStatus::Repeating)
            })
            .map(|(item, card_media)| {
                let media = item.media.as_ref();
                let title = media
                    .and_then(|m| m.title.clone())
                    .unwrap_or_else(|| format!("AniList #{}", item.key.id));
                let cover = media.and_then(|m| m.cover_url.clone()).unwrap_or_default();
                let (detail, progress) = reading::progress(item);

                let mut card = Card::anilist(
                    item.key.id,
                    title,
                    detail,
                    cover,
                    card_media.banner_image.clone().unwrap_or_default(),
                );

                card.progress.fraction = progress;
                if let Some(((provider, _), work)) = cached
                    .iter()
                    .find(|(_, c)| c.anilist == Some(item.key.id.get()))
                {
                    let (saved, detail) = work.progress(profile);

                    card.source = Some(NovelRequest::Provider {
                        provider: provider.clone(),
                        item: work.item.clone(),
                        view: Default::default(),
                    });
                    card.progress = saved;
                    card.detail = detail;
                    card.description = crate::text::strip_markup(&work.item.synopsis);
                    if card.banner.url.is_empty() {
                        card.banner = ImageSource::new(provider, &work.item.banner);
                    }
                }
                card
            })
            .map(Arc::new)
            .collect::<Vec<_>>();

        if !cards.is_empty() {
            cards.sort_by_cached_key(|card| card.title.to_lowercase());

            shelves.push(Shelf::ready(reading::heading(status), cards));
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
    sources: RefCell<BTreeMap<usize, Vec<Shelf>>>,
    shelves: RefCell<Vec<Shelf>>,
    genre: Cell<i32>,
    discovery: RefCell<Discovery>,
    grid: RefCell<Option<grid::Grid>>,
    images: RefCell<BTreeMap<ImageSource, Image>>,
    header: RefCell<(ImageSource, ImageSource)>,
    pending: Cell<usize>,
    preparing: Cell<usize>,
    patient: Cell<bool>,
    names: RefCell<BTreeSet<String>>,
    provider_slots: RefCell<BTreeMap<usize, (String, ShelfState)>>,
    generation: Cell<u64>,
    restore: Cell<Option<Saved>>,
    failed: Cell<bool>,
    choices: RefCell<Vec<i32>>,
    featured: Cell<i32>,
    turning: Cell<u64>,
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
            NovelRequest::Provider { .. }
                | NovelRequest::AniList { .. }
                | NovelRequest::Catalogue { .. }
        );
        let editions = matches!(
            request,
            NovelRequest::AniList { .. } | NovelRequest::Catalogue { .. }
        );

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
            sources: RefCell::default(),
            shelves: RefCell::default(),
            genre: Cell::default(),
            discovery: RefCell::default(),
            grid: RefCell::default(),
            images: RefCell::default(),
            header: RefCell::default(),
            pending: Cell::default(),
            preparing: Cell::default(),
            patient: Cell::default(),
            names: RefCell::default(),
            provider_slots: RefCell::default(),
            generation: Cell::default(),
            restore: Cell::default(),
            failed: Cell::default(),
            choices: RefCell::default(),
            featured: Cell::new(-1),
            turning: Cell::default(),
        });

        data.set_genres(model(
            NOVEL_GENRES.iter().map(|name| (*name).into()).collect(),
        ));
        data.set_genre(0);
        data.set_grid(false);
        data.set_grid_cards(Default::default());
        data.set_filter_before(0);
        data.set_entry(entry);
        data.set_editions(editions);
        data.set_scroll(0.0);
        data.set_feature(Feature::default());
        data.set_title("".into());
        data.set_other_names("".into());
        data.set_credit_url("".into());
        data.set_facts(Default::default());
        data.set_score_text("".into());
        data.set_description("".into());
        data.set_read_label("".into());
        data.set_available_count(0);
        data.set_read_count(0);
        data.set_category_labels(Default::default());
        data.set_shelves(Default::default());
        data.set_picker_open(false);
        ui.global::<crate::DiscordData>().set_bound(false);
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

        let feed = ui.global::<Feed>();

        feed.set_searching(
            matches!(&request, NovelRequest::Browse { query, .. } if !query.is_empty()),
        );
        feed.set_lead_first(0);

        let weak = controller.me.clone();

        reading::follow_story(ui, move || {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                this.sync_focus(&ui);
            }
        });

        let weak = controller.me.clone();

        feed.on_arranged_reading(move || {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                this.sync_focus(&ui);
            }
        });

        match request {
            NovelRequest::Home => controller.browse(0, String::new()),
            NovelRequest::Catalogue {
                id,
                title,
                cover,
                banner,
            } => controller.open_catalogue(id, &title, &cover, &banner),
            NovelRequest::Browse {
                tab,
                query,
                genre,
                expanded,
            } => {
                controller.genre.set(genre);
                controller.browse_titles(tab, query, Vec::new());
                if let NovelRequest::Browse {
                    expanded: restore, ..
                } = &mut *controller.request.borrow_mut()
                {
                    *restore = expanded;
                }
            }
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
                if !ctx.is_offline() {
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

        callback!(on_see_all, |this, row| this.open_list(row));
        callback!(on_close_grid, |this| this.close_grid());
        callback!(on_more, |this| this.more());
        callback!(on_grid_window, |this, first, last| this
            .grid_window(first, last));
        callback!(on_filter_genre, |this, index| this.filter_genre(index));
        callback!(on_browse, |this, tab, query| this
            .browse(tab, query.to_string()));
        callback!(on_extensions, |this| this
            .ctx
            .open(Page::Marketplace(ExtensionShelf::Novels)));
        callback!(on_credit, |this| this.credit());
        callback!(on_choose_feature, |this, index| {
            let id = this.choices.borrow().get(index as usize).copied();
            if let Some(id) = id {
                this.show_feature(id);
            }
        });
        callback!(on_act, |this| this.act());
        callback!(on_preview, |this, id| {
            if id >= 0
                && this
                    .ctx
                    .ui
                    .upgrade()
                    .is_some_and(|ui| crate::styles::shown(&ui).follows)
            {
                this.show_feature(id);
            }
        });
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
        callback!(on_read, |this, id| {
            if matches!(
                &*this.request.borrow(),
                NovelRequest::Catalogue { .. } | NovelRequest::AniList { .. }
            ) {
                this.read_edition();
            } else {
                this.read(id, false);
            }
        });
        callback!(on_download, |this, id| this.read(id, true));
    }

    fn edition(&self) -> Option<i32> {
        let work = match &*self.request.borrow() {
            NovelRequest::AniList { id, .. } => Some(id.get()),
            _ => None,
        };
        let linked = self
            .ctx
            .novel_cache
            .borrow()
            .entries(self.profile.profile_id())
            .filter(|(_, cached)| work.is_some() && cached.anilist == work)
            .map(|(key, _)| key.clone())
            .collect::<BTreeSet<_>>();
        let names = self.names.borrow();

        self.shelves
            .borrow()
            .iter()
            .take_while(|shelf| shelf.holds_editions())
            .flat_map(|shelf| &shelf.cards)
            .enumerate()
            .filter_map(|(id, card)| Some((card.fit(&names, &linked)?, id as i32)))
            .min()
            .map(|(_, id)| id)
    }

    fn read_edition(&self) {
        if let Some(id) = self.edition() {
            self.select(id);
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let found = self
            .shelves
            .borrow()
            .first()
            .is_some_and(Shelf::holds_editions);

        if found {
            self.focus
                .borrow_mut()
                .enter(&ui, focus::row(EDITIONS_ROW), 0);
        } else {
            self.ctx.open(Page::Marketplace(ExtensionShelf::Novels));
        }
    }

    fn offer_reading(&self, data: &NovelsData<'_>) {
        if !data.get_editions() {
            return;
        }

        let available = self.shelves.borrow().iter().any(Shelf::holds_editions);
        let label = if self.edition().is_some() {
            "Read"
        } else if available {
            "Choose an edition"
        } else if self.pending.get() == 0 {
            "Find a source"
        } else {
            ""
        };

        data.set_read_label(label.into());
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

    fn filter_genre(&self, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        if index == self.genre.get() || !(0..NOVEL_GENRES.len() as i32).contains(&index) {
            return;
        }

        let saved = self.save();

        self.genre.set(index);
        self.restore.set(Some(saved));
        self.browse_titles(data.get_tab(), String::new(), Vec::new());
    }

    fn browse(&self, tab: i32, query: String) {
        self.genre.set(0);
        self.restore.set(None);
        self.browse_titles(tab, query, Vec::new());
    }

    fn browse_titles(&self, tab: i32, query: String, aliases: Vec<String>) {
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
        let genre = Discovery::genre(self.genre.get());
        let cached = self
            .ctx
            .novel_cache
            .borrow()
            .entries(self.profile.profile_id())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<BTreeMap<_, _>>();

        let filtering = self.restore.get().is_some();

        if !filtering {
            self.choices.borrow_mut().clear();
            self.featured.set(-1);
        }
        ui.global::<Feed>().set_lead_first(0);

        self.generation.set(self.generation.get().wrapping_add(1));
        self.pending.set(0);
        self.preparing.set(0);
        self.names.replace(names(&query, &aliases));
        self.be_patient();
        self.provider_slots.borrow_mut().clear();
        self.failed.set(false);
        self.sources.borrow_mut().clear();
        if !filtering {
            self.shelves.borrow_mut().clear();
            data.set_scroll(0.0);
            data.set_shelves(Default::default());
            data.set_filter_before(0);
        }
        data.set_tab(tab);
        data.set_genre(self.genre.get());
        data.set_query(query.as_str().into());
        if !editions {
            if !filtering {
                data.set_feature(Feature::default());
                self.set_images(Default::default(), Default::default());
            }
            self.request.replace(NovelRequest::Browse {
                genre: self.genre.get(),
                expanded: None,
                tab,
                query: query.clone(),
            });
            self.discover(kind, &query);
        }

        if (kind == NovelKind::LightNovel || editions) && genre.is_none() {
            let app = self.ctx.app.clone();
            let needle = query.to_lowercase();
            let names = editions.then(|| self.names.borrow().clone());
            let profile = self.profile.clone();
            let presence = match kind {
                NovelKind::WebNovel => ReadingKind::WebNovel,
                NovelKind::LightNovel => ReadingKind::LightNovel,
            };

            self.load(1, async move {
                let cards = app
                    .local_books()
                    .await?
                    .into_iter()
                    .filter(|book| {
                        book.format == BookFormat::Epub
                            && match &names {
                                Some(names) => {
                                    let title = normalized(&book.title);

                                    names.iter().any(|name| title.contains(name.as_str()))
                                }
                                None => book.title.to_lowercase().contains(&needle),
                            }
                    })
                    .map(|book| {
                        let position = profile.book_position(&book.key).ok().flatten();
                        Card {
                            progress: Progress {
                                started: position.is_some(),
                                completed: position.is_some_and(|p| p.complete),
                                action: reading::action("", position.is_some_and(|p| !p.complete)),
                                ..Default::default()
                            },
                            description: String::new(),
                            source: None,
                            title: book.title.clone(),
                            detail: "EPUB".to_owned(),
                            cover: Default::default(),
                            banner: Default::default(),
                            page: reading_page(
                                book,
                                ReadingContext {
                                    kind: presence,
                                    ..ReadingContext::default()
                                },
                            ),
                        }
                    })
                    .map(Arc::new)
                    .collect();

                Ok(vec![Shelf::ready("On this device", cards)])
            });
        }

        if kind == NovelKind::LightNovel && !self.ctx.is_offline() && !editions && query.is_empty()
        {
            let profile = self.profile.clone();
            let history = cached.clone();

            self.load(0, async move {
                let mut entries = profile.light_novel_cards().await?;

                if let Some(genre) = genre {
                    entries.retain(|(_, media)| media.genres.iter().any(|g| g == genre));
                }
                Ok(list_shelves(entries, &history, &profile))
            });
        }

        self.load_sources(kind, query, aliases, editions, cached);
        self.render(&ui);
    }

    fn be_patient(&self) {
        let generation = self.generation.get();
        let weak = self.me.clone();

        self.patient.set(true);
        Timer::single_shot(PATIENCE, move || {
            let Some(this) = weak
                .upgrade()
                .filter(|this| generation == this.generation.get())
            else {
                return;
            };

            let was_unsettled = this.unsettled();

            this.patient.set(false);
            if was_unsettled && let Some(ui) = this.ctx.ui.upgrade() {
                this.render(&ui);
            }
        });
    }

    fn unsettled(&self) -> bool {
        let is_patient = self.patient.get();
        let waits_for_own_books = is_patient && self.preparing.get() > 0;
        let goes_without_catalogue =
            !is_patient && self.restore.get().is_none() && self.has_other_books();

        waits_for_own_books || !(goes_without_catalogue || self.discovery.borrow().started())
    }

    fn has_other_books(&self) -> bool {
        self.sources
            .borrow()
            .values()
            .flatten()
            .any(|shelf| !shelf.cards.is_empty())
    }

    fn load(
        &self,
        slot: usize,
        work: impl Future<Output = Result<Vec<Shelf>, ReadingError>> + Send + 'static,
    ) {
        let generation = self.generation.get();
        let weak = self.me.clone();

        if slot < providers::FIRST_SOURCE {
            self.preparing.set(self.preparing.get() + 1);
        }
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
            if slot < providers::FIRST_SOURCE {
                this.preparing.set(this.preparing.get() - 1);
            }

            let reserved = if let Some((_, state)) = this.provider_slots.borrow_mut().get_mut(&slot)
            {
                *state = if result.is_err() {
                    ShelfState::Retry
                } else {
                    ShelfState::Ready
                };
                true
            } else {
                false
            };

            match result {
                Ok(mut shelves) => {
                    shelves.retain(|shelf| !shelf.cards.is_empty());

                    this.sources.borrow_mut().insert(slot, shelves);
                }
                Err(error) => {
                    notice::report("Novels", &error);
                    if !reserved {
                        this.failed.set(true);
                    }
                }
            }
            this.render(&ui);
        });
    }

    fn poster(&self, card: &Card, id: i32) -> Poster {
        Poster {
            id,
            title: card.title.as_str().into(),
            season: card.detail.as_str().into(),
            format_line: card.detail.as_str().into(),
            cover: self.cached(&card.cover),
            cover_url: card.cover.url.as_str().into(),
            banner_url: card.banner.url.as_str().into(),
            has_banner: !card.banner.url.is_empty(),
            action: if card.progress.action.is_empty() {
                "Details".into()
            } else {
                card.progress.action.as_str().into()
            },
            progress: card.progress.fraction,
            progress_text: if card.progress.unread > 0
                && card.progress.fraction == 0.0
                && card.progress.started
            {
                format!("{} unread", card.progress.unread).into()
            } else {
                Default::default()
            },
            ..Default::default()
        }
    }

    fn render(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();
        let entry = data.get_entry();
        let discovery = self.discovery.borrow();

        if !entry && self.unsettled() {
            data.set_notice(notice::loading());
            self.sync_focus(ui);
            return;
        }

        let local = arranged(&self.sources.borrow(), !entry);
        let next = if entry {
            local
        } else {
            discovery.shelves(self, &data, local)
        };
        let prior = self.card(self.featured.get(), |card| card.page.clone());

        self.shelves.replace(next);

        let sources = self.shelves.borrow();
        let mut id = 0;
        let mut rows = Vec::new();

        for shelf in sources.iter() {
            let mut cards = Vec::new();

            for card in &shelf.cards {
                cards.push(self.poster(card, id));
                id += 1;
            }
            rows.push(shelves::Shelf {
                title: shelf.title.as_str().into(),
                cards,
                state: shelf.state,
            });
        }

        self.offer_reading(&data);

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
        } else if self.ctx.is_offline() {
            notice::offline()
        } else if data.get_editions() {
            notice::empty(
                "No matching edition yet",
                "Add the book to your library or install a novel source.",
                "",
                NoticeAct::None,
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

        let kept = prior.and_then(|page| {
            sources
                .iter()
                .flat_map(|s| &s.cards)
                .position(|card| card.page == page)
        });

        drop(sources);
        if !data.get_entry() {
            self.featured.set(kept.map_or(-1, |id| id as i32));
            self.choose_features();
        } else {
            self.sync_focus(ui);
        }
        if (self.pending.get() == 0 && !discovery.waiting())
            || self
                .restore
                .get()
                .and_then(|saved| saved.focus)
                .is_some_and(|focus| focus.row.0 == reading::GENRES)
        {
            drop(discovery);
            self.restore_grid();
        }
    }

    fn choose_features(&self) {
        let choices = features(&self.shelves.borrow(), self.featured.get(), |id, title| {
            self.ctx.cards.concealed.holds_card(NOVEL_CARDS, id, title)
        });
        let first = choices
            .iter()
            .copied()
            .find(|id| *id == self.featured.get())
            .or_else(|| choices.first().copied());

        self.choices.replace(choices);
        self.show_feature(first.unwrap_or(-1));
    }

    fn show_feature(&self, id: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        self.featured.set(id);
        if let Some((cover, banner)) =
            self.card(id, |card| (card.cover.clone(), card.banner.clone()))
        {
            self.set_images(cover, banner);
            self.paint_feature(&data);
        } else {
            data.set_feature(Feature::default());
        }
        self.sync_focus(&ui);
    }

    fn paint_feature(&self, data: &NovelsData<'_>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let id = self.featured.get();
        let choices = self.choices.borrow();
        let count = choices.len();

        let at = choices
            .iter()
            .position(|choice| *choice == id)
            .unwrap_or_default();
        let slide = |id: i32, card: &Card, cover: Image, banner: Image| Slide {
            id,
            title: card.title.as_str().into(),
            episodes: card.detail.as_str().into(),
            synopsis: card.description.as_str().into(),
            cover,
            banner: if banner.size().width > banner.size().height {
                banner
            } else {
                Image::default()
            },
            ..Default::default()
        };

        let neighbor = |step: usize| {
            if count < 2 {
                return Slide::default();
            }

            let id = choices[(at + step) % count];

            self.card(id, |card| {
                self.request_image(card.cover.clone(), Kind::Cover);
                self.request_image(card.banner.clone(), Kind::Banner);
                slide(
                    id,
                    card,
                    self.cached(&card.cover),
                    self.cached(&card.banner),
                )
            })
            .unwrap_or_default()
        };
        let before = neighbor(count.saturating_sub(1));
        let after = neighbor(1);
        let shown = self.card(id, |card| {
            (
                slide(id, card, data.get_cover(), data.get_banner()),
                card.progress.action.as_str().into(),
            )
        });

        if let Some((item, action)) = shown {
            data.set_feature(Feature {
                banner: item.banner.clone(),
                item,
                action,
                reading: true,
                section: ui.global::<Ids>().get_novels(),
                previous: reading::artwork(&before),
                next: reading::artwork(&after),
                before,
                after,
                count: count as i32,
                index: at as i32,
                ..Default::default()
            });
        }
    }

    fn act(&self) {
        let Some(page) = self.card(self.featured.get(), |card| {
            card.source
                .clone()
                .map(NovelRequest::page)
                .unwrap_or_else(|| card.page.clone())
        }) else {
            return;
        };
        if let Page::Novel(request) = &page
            && let NovelRequest::Provider {
                provider,
                item,
                view,
            } = request.as_ref()
        {
            self.resume_provider(provider.clone(), item.clone(), view.clone());
        } else {
            self.ctx.open(page);
        }
    }

    fn card<T>(&self, id: i32, value: impl FnOnce(&Card) -> T) -> Option<T> {
        if id >= grid::BASE {
            return self
                .grid
                .borrow()
                .as_ref()?
                .cards
                .get((id - grid::BASE) as usize)
                .map(|card| value(card));
        }

        self.shelves
            .borrow()
            .iter()
            .flat_map(|shelf| shelf.cards.iter().map(Arc::as_ref))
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

        let banner = if banner == cover {
            ImageSource::default()
        } else {
            banner
        };

        self.header.replace((cover.clone(), banner.clone()));
        data.set_cover(self.cached(&cover));
        data.set_banner(self.cached(&banner));
        data.set_bannerless(banner.url.is_empty());
        self.request_image(cover, Kind::Cover);
        self.request_image(banner, Kind::Banner);
    }

    fn request_image(&self, source: ImageSource, kind: Kind) {
        if source.url.is_empty() {
            return;
        }
        if source.provider.is_empty() {
            if !self.ctx.sample.get() {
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

        if !data.get_entry() {
            let choices = self.choices.borrow();
            let at = choices
                .iter()
                .position(|choice| *choice == self.featured.get())
                .unwrap_or_default();
            if &header.0 == source
                || &header.1 == source
                || (choices.len() > 1
                    && [
                        (at + 1) % choices.len(),
                        (at + choices.len() - 1) % choices.len(),
                    ]
                    .iter()
                    .any(|&i| {
                        self.card(choices[i], |card| {
                            &card.cover == source || &card.banner == source
                        })
                        .unwrap_or_default()
                    }))
            {
                self.paint_feature(&data);
            }
        }
        self.paint_sections(&data, source, image);
        self.paint_grid(&data, source, image);
        for (row, shelf) in data.get_shelves().iter().zip(self.shelves.borrow().iter()) {
            for (index, card) in shelf.cards.iter().enumerate() {
                if &card.cover == source
                    && let Some(mut poster) = row.posters.row_data(index)
                {
                    poster.cover = image.clone();
                    row.posters.set_row_data(index, poster);
                }
            }
        }
    }

    fn sync_focus(&self, ui: &AppWindow) {
        let data = ui.global::<NovelsData>();

        if data.get_grid() {
            self.grid_focus(ui);
            return;
        }
        notice::offer(&self.focus, ui, &data.get_notice());

        if !data.get_entry() {
            reading::sync(
                ui,
                &self.focus,
                data.get_shelves(),
                &data.get_feature(),
                true,
            );
            return;
        }

        let mut rows = Vec::new();

        {
            let actions = (!data.get_read_label().is_empty())
                .then_some(READ_ITEM)
                .into_iter()
                .chain(
                    {
                        let discord = ui.global::<crate::DiscordData>();

                        discord.get_enabled() && discord.get_bound()
                    }
                    .then_some(PRIVACY_ITEM),
                )
                .chain((data.get_categories().row_count() > 1).then_some(PICKER_ITEM))
                .chain((!data.get_credit_url().is_empty()).then_some(CREDIT_ITEM))
                .chain(reading::story_item(ui, STORY_ITEM));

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
                focus::keyed(shelf.posters.iter().map(|card| card.id)),
            ));
        }
        self.focus.borrow_mut().set_rows(rows);
        self.focus.borrow().sync(ui);
    }

    fn restore_scroll(&self) {
        if let Some(saved) = self.restore.take()
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            let data = ui.global::<NovelsData>();

            if let Some(focus) = saved.focus {
                let target = Target::item(focus.section, focus.row, focus.item);
                let mut page = self.focus.borrow_mut();

                if data.get_grid() && focus.row == focus::row(grid::GRID) {
                    page.focus_on(target);
                } else {
                    page.prefer(target);
                }
                page.sync(&ui);
            }

            if data.get_grid() {
                data.set_grid_scroll(saved.scroll);
            } else {
                data.set_scroll(saved.scroll);
            }
        }
    }
}

impl Controller for NovelsController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn concealed_changed(&self) {
        let entry = self
            .ctx
            .ui
            .upgrade()
            .is_none_or(|ui| ui.global::<NovelsData>().get_entry());
        let shown = self.featured.get();

        if entry {
            return;
        }

        self.choose_features();

        let kept = self.choices.borrow().contains(&shown);

        if kept {
            self.show_feature(shown);
        }
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<NovelsData>();

        if data.get_grid() {
            return self.close_grid();
        }
        if !data.get_picker_open() {
            return false;
        }
        data.set_picker_open(false);
        ui.invoke_reclaim_keys();
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let data = ui.global::<NovelsData>();

        if data.get_grid() {
            let leaves = matches!(
                pressed.routed().intent,
                Some(Intent::Back | Intent::Dismiss)
            );

            return leaves.then(|| self.close_grid());
        }
        if !data.get_entry() {
            if let Some(index) = reading::turn(ui, pressed, &data.get_feature()) {
                data.invoke_choose_feature(index);
                return Some(true);
            }
            if let Some(Intent::Move(direction)) = pressed.routed().intent {
                if matches!(direction, Direction::Up | Direction::Down)
                    || self.focus.borrow().focus().is_some_and(|focus| {
                        (reading::LISTS + 1..=reading::GENRES).contains(&focus.row.0)
                    })
                {
                    return None;
                }
                return home::step(&self.focus, ui, direction);
            }
        }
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

        if data.get_grid() {
            match focus.row.0 as i32 {
                grid::BACK => {
                    self.close_grid();
                }
                grid::GRID => self.select(grid::BASE + item),
                grid::RETRY => self.more(),
                _ => return false,
            }
            return true;
        }

        if !data.get_entry() {
            match focus.row.0 {
                reading::TOOLS => ui.global::<Feed>().invoke_tool(item),
                reading::GENRES => self.filter_genre(item),
                row if (reading::LISTS + 1..reading::GENRES).contains(&row) => {
                    self.open_list((row - reading::LISTS) as i32)
                }
                row if row > 0
                    && data
                        .get_shelves()
                        .row_data(row as usize - 1)
                        .is_some_and(|shelf| shelf.failed) =>
                {
                    self.ctx.reload()
                }
                0 if item == 0 && !data.get_feature().action.is_empty() => self.act(),
                0 => self.select(self.featured.get()),
                _ => {
                    if let Some(id) = reading::card(ui, data.get_shelves(), focus) {
                        self.select(id)
                    }
                }
            }
            return true;
        }

        match focus.row.0 {
            1 if data.get_entry() && item == CREDIT_ITEM => self.credit(),
            1 if data.get_entry() && item == STORY_ITEM => reading::toggle_story(ui),
            1 if data.get_entry() && item == PICKER_ITEM => self.open_picker(),
            1 if data.get_entry() && item == PRIVACY_ITEM => {
                ui.global::<crate::DiscordData>().invoke_toggle()
            }
            1 if data.get_entry() => data.invoke_read(-1),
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

    fn leave(&self) {
        self.discovery.take();
        self.grid.take();
    }

    fn artwork(&self, url: &str, image: &Image) {
        if url.starts_with("https://") || url.starts_with("http://") {
            self.paint(&ImageSource::new("", url), image);
        }
    }

    fn scroll(&self) -> f32 {
        self.ctx.ui.upgrade().map_or(0.0, |ui| {
            let data = ui.global::<NovelsData>();

            if data.get_grid() {
                data.get_grid_scroll()
            } else {
                data.get_scroll()
            }
        })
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

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    use akaru_app::{AniListId, NovelSearchResult};

    use super::{
        Cached, Card, ENOUGH_WIDE_PICTURES, NovelRequest, Shelf, arranged, features, names, reading,
    };

    #[test]
    fn a_cached_edition_uses_the_same_unfinished_chapter_as_the_reader() {
        let cached = Cached {
            chapters: ["1", "2", "3", "4"].map(|n| (n.into(), n.into())).into(),
            item: NovelSearchResult {
                id: "work".into(),
                title: "Work".into(),
                cover: String::new(),
                banner: String::new(),
                synopsis: String::new(),
            },
            anilist: None,
        };
        let (progress, detail) = cached.describe(&[Some(true), None, Some(false), None]);

        assert_eq!(detail, "Chapter 3 of 4");
        assert_eq!(progress.action, "Continue · Chapter 3");
        assert_eq!(progress.fraction, 0.25);
        assert_eq!(progress.unread, 2);

        let (progress, _) = cached.describe(&[Some(true); 4]);

        assert_eq!(progress.action, "Read");
        assert!(progress.completed);
    }

    #[test]
    fn only_an_edition_of_the_same_work_is_read_without_asking() {
        let edition = |id: &str, title: &str, started, completed| {
            let mut card = Card::anilist(
                AniListId::new(1),
                title.into(),
                String::new(),
                String::new(),
                String::new(),
            );

            card.progress.started = started;
            card.progress.completed = completed;
            card.page = NovelRequest::Provider {
                provider: "shelf".into(),
                item: NovelSearchResult {
                    id: id.into(),
                    title: title.into(),
                    cover: String::new(),
                    banner: String::new(),
                    synopsis: String::new(),
                },
                view: Default::default(),
            }
            .page();
            card
        };
        let known = names("Wolf", &["Lone Wolf".to_owned()]);
        let linked = BTreeSet::from([("shelf".to_owned(), "chosen".to_owned())]);

        let fit = |card: Card| card.fit(&known, &linked);

        assert_eq!(fit(edition("a", "Wolf Hunter", false, false)), None);
        assert_eq!(fit(edition("chosen", "Wolf Hunter", false, false)), Some(0));
        assert_eq!(fit(edition("b", "Lone wolf, Vol. 2", true, false)), Some(1));
        assert_eq!(fit(edition("c", "Wolf", false, false)), Some(2));
        assert_eq!(fit(edition("d", "Wolf Vol. 1", true, true)), Some(3));
    }

    #[test]
    fn the_opening_prefers_wide_pictures_and_keeps_the_book_on_show() {
        let shelf = |title: &str, cards: &[(&str, bool)]| {
            let cards = cards
                .iter()
                .map(|(name, wide)| {
                    let banner = if *wide {
                        "https://art.example.invalid/wide"
                    } else {
                        ""
                    };

                    Arc::new(Card::anilist(
                        AniListId::new(1),
                        (*name).into(),
                        String::new(),
                        String::new(),
                        banner.into(),
                    ))
                })
                .collect();

            Shelf::ready(title, cards)
        };
        let shelves = [
            shelf("Continue reading", &[("Atlas", false)]),
            shelf("Trending", &[("Birch", false), ("Cedar", true)]),
            shelf(
                "Popular",
                &[("Cedar", true), ("Dune", true), ("Elm", false)],
            ),
        ];

        assert_eq!(features(&shelves, -1, |_, _| false), [0, 2, 4, 1, 5]);
        assert_eq!(features(&shelves, -1, |id, _| id == 2), [0, 3, 4, 1, 5]);

        let names = (0..reading::LIMIT + 4)
            .map(|index| format!("Book {index}"))
            .collect::<Vec<_>>();
        let many = names
            .iter()
            .map(|name| (name.as_str(), name != "Book 1"))
            .collect::<Vec<_>>();
        let long = [shelf("Trending", &many)];

        assert!(!features(&long, -1, |_, _| false).contains(&1));

        let kept = features(&long, 1, |_, _| false);

        assert_eq!(kept.len(), reading::LIMIT);
        assert_eq!(kept.last(), Some(&1));

        let few = [shelf("Trending", &many[..ENOUGH_WIDE_PICTURES])];
        let enough = [shelf("Trending", &many[..=ENOUGH_WIDE_PICTURES])];

        assert!(features(&few, -1, |_, _| false).contains(&1));
        assert_eq!(features(&enough, -1, |_, _| false), [0, 2, 3, 4, 5]);
    }

    #[test]
    fn a_provider_and_the_list_share_one_continue_shelf_only_while_browsing() {
        let card = |id, title: &str| {
            let mut card = Card::anilist(
                AniListId::new(id),
                title.into(),
                String::new(),
                String::new(),
                String::new(),
            );

            card.progress.started = true;
            card.progress.unread = 1;
            Arc::new(card)
        };
        let sources = BTreeMap::from([
            (
                0,
                vec![Shelf::ready("Continue reading", vec![card(1, "First")])],
            ),
            (
                2,
                vec![Shelf::ready(
                    "Provider",
                    vec![card(1, "First"), card(2, "Second")],
                )],
            ),
        ]);
        let list = arranged(&sources, true);

        assert_eq!(list.len(), 2);
        assert_eq!(list[0].cards.len(), 2);
        assert_eq!(list[1].title, "New chapters");
        assert_eq!(list[1].cards.len(), 2);
        assert_eq!(arranged(&sources, false).len(), 1);
    }
}
