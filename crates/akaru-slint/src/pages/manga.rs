use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListEntry, AniListId, AniListStatus, LocalReadingItem, MangaChapter, MangaMatch,
    MangaPosition, MangaSearchResult, MangaSource, MangaTitle, PresenceMedia, ReadingError,
    ReadingProfile, ReadingProvider, best_manga_match, reading_status, reading_title_key,
};
use akaru_focus::{Flow, Focus, Row};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use crate::{
    AppWindow, DownloadPhase, DownloadStatus, Feature, Feed, HoverCard, Ids, MangaChapterRow,
    MangaData, MangaRow, Notice, NoticeAct, NoticeKind, Poster, Slide, TitlePersonRow,
    artwork::Kind,
    browser,
    focus::{self, Exit, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{
        Context, Controller,
        downloads::live::{self, LiveDownloads},
        home,
        manga_reader::ReaderRequest,
        notice, reading,
        shelves::{Shelf, refresh},
    },
};

const STATUSES: [AniListStatus; 6] = [
    AniListStatus::Current,
    AniListStatus::Repeating,
    AniListStatus::Planning,
    AniListStatus::Paused,
    AniListStatus::Completed,
    AniListStatus::Dropped,
];

enum Item {
    Title(AniListId),
    Local(LocalReadingItem),
}

type VisibleRows = Vec<(MangaRow, String)>;

const CHAPTERS_PER_PAGE: usize = 10;
const READ_ITEM: i32 = 0;
const PRIVACY_ITEM: i32 = 1;
const ANILIST_ITEM: i32 = 2;
const BOOKS_ITEM: i32 = 3;
const SOURCES_ITEM: i32 = 4;
const STORY_ITEM: i32 = 5;

#[derive(Default)]
struct ChapterList {
    chapters: Arc<[MangaChapter]>,
    positions: Vec<Option<MangaPosition>>,
    tracked: u32,
}

impl ChapterList {
    fn sorted(profile: &ReadingProfile, mut chapters: Vec<MangaChapter>, tracked: u32) -> Self {
        chapters.sort_by(|left, right| {
            let lhs = left.number.parse::<f64>();
            let rhs = right.number.parse::<f64>();

            match (lhs, rhs) {
                (Ok(lhs), Ok(rhs)) => lhs.total_cmp(&rhs),
                _ => left.number.cmp(&right.number),
            }
            .then_with(|| left.title.cmp(&right.title))
        });

        Self::load(profile, chapters.into(), tracked)
    }

    fn load(profile: &ReadingProfile, chapters: Arc<[MangaChapter]>, tracked: u32) -> Self {
        let positions = chapters
            .iter()
            .map(|chapter| {
                if chapter
                    .tracking_number()
                    .is_some_and(|number| number <= tracked)
                {
                    None
                } else {
                    profile.manga_position(chapter).ok().flatten()
                }
            })
            .collect();

        Self {
            chapters,
            positions,
            tracked,
        }
    }

    fn read(&self, index: usize) -> bool {
        self.chapters[index]
            .tracking_number()
            .is_some_and(|number| number <= self.tracked)
            || self.positions[index]
                .as_ref()
                .is_some_and(|position| position.complete)
    }

    fn resume(&self) -> Option<usize> {
        self.positions
            .iter()
            .enumerate()
            .filter_map(|(index, position)| {
                let position = position.as_ref()?;

                (!self.read(index)).then_some((index, position.updated))
            })
            .max_by_key(|(_, updated)| *updated)
            .map(|(index, _)| index)
            .or_else(|| (0..self.chapters.len()).find(|&index| !self.read(index)))
    }
}

pub(super) fn chapter_action(number: &str, started: bool) -> String {
    if !started {
        "Start reading".into()
    } else if number.trim().is_empty() || number.chars().count() > 12 {
        "Continue reading".into()
    } else {
        format!("Continue chapter {number}")
    }
}

pub(super) type Cache = reading::Recent<AniListId, (Option<MangaMatch>, Arc<[MangaChapter]>)>;

struct Source {
    matched: Option<MangaMatch>,
    list: ChapterList,
}

impl Source {
    fn label(&self) -> String {
        let resume = self.list.resume();

        if resume.is_none() && !self.list.chapters.is_empty() {
            return "Read".into();
        }

        let number = resume
            .map(|i| self.list.chapters[i].number.clone())
            .unwrap_or_else(|| self.list.tracked.saturating_add(1).to_string());
        let started = self.list.tracked > 0 || self.list.positions.iter().any(Option::is_some);
        reading::action(&number, started)
    }

    fn unread(&self) -> usize {
        self.list
            .chapters
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.list.read(*index) && self.list.positions[*index].is_none())
            .map(|(_, chapter)| &chapter.number)
            .collect::<BTreeSet<_>>()
            .len()
    }
}

pub struct MangaController {
    ctx: Rc<Context>,
    profile: ReadingProfile,
    focus: RefCell<PageFocus>,
    id: Option<AniListId>,
    title: RefCell<Option<MangaTitle>>,
    entries: Vec<AniListEntry>,
    trending: RefCell<Vec<MangaTitle>>,
    trending_state: RefCell<Notice>,
    local: RefCell<Vec<LocalReadingItem>>,
    items: RefCell<Vec<Item>>,
    providers: RefCell<Vec<ReadingProvider>>,
    chapters: RefCell<Vec<MangaChapter>>,
    chapter_revision: Cell<u64>,
    list: RefCell<ChapterList>,
    matches: RefCell<Vec<MangaSearchResult>>,
    request: Cell<u64>,
    covers: RefCell<VisibleRows>,
    me: std::rc::Weak<Self>,
    choices: RefCell<Vec<(AniListId, i32)>>,
    rotating: Cell<usize>,
    hovered: Cell<Option<i32>>,
    featured: Cell<Option<i32>>,
    hero_metadata: RefCell<BTreeMap<AniListId, MangaTitle>>,
    requested: RefCell<BTreeSet<AniListId>>,
    sources: RefCell<BTreeMap<AniListId, Source>>,
    current_match: RefCell<Option<MangaMatch>>,
    show_unread: Cell<bool>,
    show_downloaded: Cell<bool>,
    unread_chosen: Cell<bool>,
    chapter_query: RefCell<String>,
    chapter_page: Cell<usize>,
    selected: RefCell<BTreeSet<usize>>,
    downloads: Rc<LiveDownloads>,
    visible: RefCell<Vec<usize>>,
    portraits: RefCell<Vec<String>>,
}

impl MangaController {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        id: Option<AniListId>,
    ) -> Result<Rc<Self>, ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let entries = profile.manga_list()?;

        let controller = Rc::new_cyclic(|weak: &std::rc::Weak<Self>| Self {
            profile,
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::with_chrome(
                ui,
                focus::section(ui.global::<Ids>().get_manga()),
                Exit::ToRail,
            )),
            id,
            entries,
            title: RefCell::default(),
            trending: RefCell::default(),
            trending_state: RefCell::default(),
            local: RefCell::default(),
            items: RefCell::default(),
            providers: RefCell::default(),
            chapters: RefCell::default(),
            chapter_revision: Cell::default(),
            list: RefCell::default(),
            matches: RefCell::default(),
            request: Cell::default(),
            covers: RefCell::default(),
            me: weak.clone(),
            choices: RefCell::default(),
            rotating: Cell::default(),
            hovered: Cell::default(),
            featured: Cell::default(),
            hero_metadata: RefCell::default(),
            requested: RefCell::default(),
            sources: RefCell::default(),
            current_match: RefCell::default(),
            show_unread: Cell::default(),
            show_downloaded: Cell::default(),
            unread_chosen: Cell::default(),
            chapter_query: RefCell::default(),
            chapter_page: Cell::default(),
            selected: RefCell::default(),
            downloads: {
                let weak = weak.clone();

                LiveDownloads::watch(ctx, move |key, before, after| {
                    if let Some(this) = weak.upgrade() {
                        this.download_changed(key, before.phase, after.phase);
                    }
                })
            },
            visible: RefCell::default(),
            portraits: RefCell::default(),
        });
        let data = ui.global::<MangaData>();

        data.set_title_page(id.is_some());
        data.set_title(if id.is_some() { "Manga title" } else { "Manga" }.into());
        data.set_description("".into());
        data.set_cover(Image::default());
        data.set_query("".into());
        data.set_status("".into());
        data.set_notice(Notice::default());
        data.set_rows(ModelRc::default());
        data.set_shelves(ModelRc::default());
        data.set_banner(Image::default());
        data.set_scroll(0.0);
        data.set_feature(Feature::default());
        ui.global::<Feed>().set_lead_first(0);
        data.set_matches(ModelRc::default());
        data.set_providers(ModelRc::default());
        data.set_languages(ModelRc::default());
        data.set_scanlators(ModelRc::default());
        data.set_can_read(false);
        data.set_descending(true);
        data.set_read_count(0);
        data.set_available_count(0);
        data.set_progress_text("".into());
        data.set_total_text("".into());
        data.set_facts(ModelRc::default());
        data.set_score_text("".into());
        data.set_note("".into());
        data.set_characters(ModelRc::default());
        data.set_chapter_rows(ModelRc::default());
        data.set_show_unread(false);
        data.set_show_downloaded(false);
        data.set_chapter_query("".into());
        data.set_chapter_page(0);
        data.set_chapter_pages(0);
        data.set_chapter_total(0);
        data.set_selected_count(0);
        data.set_page_selected(false);
        data.set_read_label("".into());
        data.set_refreshing(false);
        data.set_source_menu(false);
        data.set_match_open(false);
        data.set_match_query("".into());
        data.set_match_status("".into());
        data.set_has_source(false);
        data.set_language_index(0);
        data.set_scanlator_index(0);

        if let Some(id) = id
            && ui.global::<crate::DiscordData>().get_enabled()
        {
            let saved = controller.profile.manga_match(id)?;

            ctx.bind_privacy(ui, PresenceMedia::manga(id.get(), saved.as_ref()));

            let weak = Rc::downgrade(&controller);

            reading::follow_story(ui, move || {
                if let Some(this) = weak.upgrade()
                    && let Some(ui) = this.ctx.ui.upgrade()
                {
                    this.sync_chapter_focus(&ui, this.visible.borrow().len());
                }
            });
            controller.sync_chapter_focus(ui, 0);
        }
        controller.connect(ui);
        controller.load();

        Ok(controller)
    }

    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<MangaData>();
        let weak = Rc::downgrade(self);

        data.on_choose_feature(move |index| {
            if let Some(this) = weak.upgrade()
                && let Ok(index) = usize::try_from(index)
                && index < this.choices.borrow().len()
            {
                this.rotating.set(index);
                this.show_spotlight(this.rotation_choice());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_act(move || {
            if let Some(this) = weak.upgrade() {
                this.act();
            }
        });

        let weak = Rc::downgrade(self);

        ui.global::<Feed>().on_arranged_reading(move || {
            if let Some(this) = weak.upgrade()
                && this.id.is_none()
            {
                this.sync_home_focus();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_preview(move |index| {
            if let Some(this) = weak.upgrade() {
                this.preview(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_books(move || {
            if let Some(this) = weak.upgrade() {
                this.ctx.open(Page::Books);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_select(move |index| {
            if let Some(this) = weak.upgrade() {
                this.select(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_download(move |index| {
            if let Some(this) = weak.upgrade() {
                this.download(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_provider(move |index| {
            if let Some(this) = weak.upgrade() {
                this.choose_provider(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_match_selected(move |index| {
            if let Some(this) = weak.upgrade() {
                this.choose_match(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_search(move |query| {
            if let Some(this) = weak.upgrade() {
                this.search(query.to_string(), false);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_filter(move |language, scanlator| {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<MangaData>();

            data.set_language_index(language);
            data.set_scanlator_index(scanlator);
            this.chapter_page.set(0);
            this.render_chapters();
        });

        let weak = Rc::downgrade(self);

        data.on_sort(move || {
            let Some(this) = weak.upgrade() else { return };
            let Some(ui) = this.ctx.ui.upgrade() else {
                return;
            };
            let data = ui.global::<MangaData>();

            data.set_descending(!data.get_descending());
            this.render_chapters();
        });

        let weak = Rc::downgrade(self);

        data.on_start(move |resume| {
            if let Some(this) = weak.upgrade() {
                this.start(resume);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_read_chapter(move |index| {
            if let Some(this) = weak.upgrade() {
                this.select(index);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_toggle_chapter(move |index| {
            let Some(this) = weak.upgrade() else { return };
            let Ok(index) = usize::try_from(index) else {
                return;
            };

            {
                let mut selected = this.selected.borrow_mut();

                if !selected.remove(&index) {
                    selected.insert(index);
                }
            }
            this.render_chapters();
        });

        let weak = Rc::downgrade(self);

        data.on_select_page(move |checked| {
            let Some(this) = weak.upgrade() else { return };
            let chapters = this.chapters();
            let page = this.visible.borrow().clone();

            {
                let mut selected = this.selected.borrow_mut();

                for index in page
                    .into_iter()
                    .filter(|index| this.selectable(&chapters, *index))
                {
                    if checked {
                        selected.insert(index);
                    } else {
                        selected.remove(&index);
                    }
                }
            }
            this.render_chapters();
        });

        let weak = Rc::downgrade(self);

        data.on_download_selected(move || {
            if let Some(this) = weak.upgrade() {
                let chosen = std::mem::take(&mut *this.selected.borrow_mut());

                this.download_chapters(chosen.into_iter().collect());
            }
        });

        let weak = Rc::downgrade(self);

        data.on_unread(move |checked| {
            if let Some(this) = weak.upgrade() {
                this.unread_chosen.set(true);
                this.show_unread.set(checked);
                this.chapter_page.set(0);
                if let Some(ui) = this.ctx.ui.upgrade() {
                    ui.global::<MangaData>().set_descending(!checked);
                }
                this.render_chapters();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_downloaded(move |checked| {
            if let Some(this) = weak.upgrade() {
                this.show_downloaded.set(checked);
                this.chapter_page.set(0);
                this.render_chapters();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_chapter_search(move |query| {
            if let Some(this) = weak.upgrade() {
                *this.chapter_query.borrow_mut() = query.trim().to_lowercase();
                this.chapter_page.set(0);
                this.render_chapters();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_chapter_page_to(move |page| {
            if let Some(this) = weak.upgrade() {
                this.chapter_page
                    .set(usize::try_from(page).unwrap_or_default());
                this.render_chapters();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_refresh(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_manual_match(move || {
            if let Some(this) = weak.upgrade() {
                this.open_match();
            }
        });

        let weak = Rc::downgrade(self);

        data.on_close_match(move || {
            if let Some(this) = weak.upgrade()
                && let Some(ui) = this.ctx.ui.upgrade()
            {
                ui.global::<MangaData>().set_match_open(false);
            }
        });

        let weak = Rc::downgrade(self);

        data.on_open_anilist(move || {
            if let Some(this) = weak.upgrade() {
                this.open_anilist();
            }
        });
    }

    fn load(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx
            .spawn(async move { app.local_manga().await }, move |local| {
                let Some(this) = weak.upgrade() else { return };

                if let Ok(local) = local {
                    *this.local.borrow_mut() = local;

                    if this.id.is_some() {
                        this.rebuild_chapters();
                    } else {
                        this.render_home();
                    }
                }
            });

        if let Some(id) = self.id {
            if let Some(entry) = self.entries.iter().find(|entry| entry.key.id == id) {
                self.set_title(cached_title(entry));
            }

            let app = self.ctx.app.clone();
            let profile = self.profile.clone();
            let offline = self.ctx.offline.get();
            let weak = Rc::downgrade(self);

            self.ctx.spawn(
                async move {
                    let (title, providers) = tokio::join!(
                        async {
                            if offline {
                                None
                            } else {
                                Some(profile.manga_title(id).await)
                            }
                        },
                        async { app.manga_providers() },
                    );

                    (title, providers)
                },
                move |(title, providers)| {
                    let Some(this) = weak.upgrade() else { return };

                    if let Some(title) = title {
                        match title {
                            Ok(title) => this.set_title(title),
                            Err(error) if this.title.borrow().is_none() => {
                                this.notify(notice::failure("This manga", &error));
                            }
                            Err(_) => {}
                        }
                    }

                    this.set_providers(providers.unwrap_or_default());
                    this.rebuild_chapters();
                },
            );
        } else {
            let offline = self.ctx.offline.get();

            self.trending_is(if offline {
                notice::offline()
            } else {
                notice::loading()
            });

            self.load_sources();
            if !offline && self.entries.is_empty() {
                let profile = self.profile.clone();
                let weak = Rc::downgrade(self);

                self.ctx.spawn(
                    async move { profile.trending_manga().await },
                    move |trending| {
                        let Some(this) = weak.upgrade() else { return };

                        match trending {
                            Ok(trending) => {
                                *this.trending.borrow_mut() = trending;
                                this.trending_is(Notice::default());
                            }
                            Err(error) => {
                                this.trending_is(notice::failure("Manga", &error));
                            }
                        }
                    },
                );
            }
        }
    }

    fn load_sources(&self) {
        let profile = self.profile.clone();
        let entries = self
            .entries
            .iter()
            .map(|e| (e.key.id, e.progress))
            .collect::<Vec<_>>();
        let cache = self
            .ctx
            .manga_cache
            .borrow()
            .entries(profile.profile_id())
            .map(|(id, value)| (*id, value.clone()))
            .collect::<BTreeMap<_, _>>();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move {
                let mut sources = BTreeMap::new();

                for (id, tracked) in entries {
                    let matched = profile.manga_match(id).ok().flatten();
                    let chapters = cache
                        .get(&id)
                        .filter(|(saved, _)| *saved == matched)
                        .map(|(_, chapters)| chapters.clone())
                        .unwrap_or_default();
                    if matched.is_some() || !chapters.is_empty() {
                        let list = ChapterList::load(&profile, chapters, tracked);

                        sources.insert(id, Source { matched, list });
                    }
                }
                sources
            },
            move |sources| {
                if let Some(this) = weak.upgrade()
                    && !sources.is_empty()
                {
                    this.sources.replace(sources);
                    this.render_home();
                }
            },
        );
    }

    fn set_title(&self, title: MangaTitle) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();

        let entry = self.entries.iter().find(|entry| entry.key.id == title.id);
        let details = &title.details;
        let alternate = details
            .alternate_title
            .iter()
            .filter(|alternate| !alternate.eq_ignore_ascii_case(&title.title));
        let release = details
            .release
            .clone()
            .or_else(|| (title.year > 0).then(|| title.year.to_string()));
        let chapters = title
            .total
            .map(|total| crate::text::count(total as usize, "chapter", "chapters"));

        data.set_title(title.title.as_str().into());
        data.set_facts(crate::text::facts([
            entry
                .map(|entry| reading_status(entry.status).to_owned())
                .unwrap_or_default(),
            release.unwrap_or_default(),
            chapters.unwrap_or_default(),
            details.genres.join(", "),
        ]));
        data.set_note(
            alternate
                .chain(&details.rankings)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ")
                .into(),
        );
        data.set_description(reading::story(&title.description));
        data.set_query(title.title.as_str().into());
        data.set_cover(self.ctx.cards.artwork.image(&title.cover, Kind::Cover));
        data.set_banner(self.ctx.cards.artwork.image(&title.banner, Kind::Banner));
        data.set_bannerless(title.banner.is_empty() || title.banner == title.cover);
        data.set_progress_text(
            entry
                .map(|entry| entry.progress.to_string())
                .unwrap_or_default()
                .into(),
        );
        data.set_total_text(
            entry
                .map(|_| {
                    title
                        .total
                        .map_or_else(|| "?".to_owned(), |total| total.to_string())
                })
                .unwrap_or_default()
                .into(),
        );
        data.set_score_text(
            details
                .score
                .map(crate::text::score_text)
                .unwrap_or_default()
                .into(),
        );
        if !details.characters.is_empty() || self.portraits.borrow().is_empty() {
            let portraits: Vec<String> = details
                .characters
                .iter()
                .map(|member| {
                    member
                        .portrait
                        .clone()
                        .filter(|url| url.starts_with("https://"))
                        .unwrap_or_default()
                })
                .collect();

            data.set_characters(ModelRc::new(VecModel::from(
                details
                    .characters
                    .iter()
                    .zip(&portraits)
                    .map(|(member, url)| TitlePersonRow {
                        name: member.name.as_str().into(),
                        detail: member.detail.as_str().into(),
                        portrait: self.ctx.cards.artwork.image(url, Kind::Cover),
                        portrait_url: url.as_str().into(),
                    })
                    .collect::<Vec<_>>(),
            )));
            *self.portraits.borrow_mut() = portraits;
        }
        *self.title.borrow_mut() = Some(title);
    }

    fn set_providers(self: &Rc<Self>, providers: Vec<ReadingProvider>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let saved = self
            .id
            .and_then(|id| self.profile.manga_match(id).ok().flatten());
        let index = saved
            .as_ref()
            .and_then(|saved| {
                providers
                    .iter()
                    .position(|provider| provider.id == saved.provider)
            })
            .unwrap_or_default();

        data.set_providers(ModelRc::new(VecModel::from(
            providers
                .iter()
                .map(|provider| provider.name.as_str().into())
                .collect::<Vec<_>>(),
        )));
        data.set_provider_index(index as i32);
        *self.providers.borrow_mut() = providers;

        if let Some(saved) = saved.filter(|saved| {
            self.providers
                .borrow()
                .get(index)
                .is_some_and(|provider| provider.id == saved.provider)
        }) {
            self.load_chapters(saved);
        } else if self.providers.borrow().is_empty() {
            if self.title.borrow().is_some() {
                self.status("No manga source yet. Install one in Extensions to see chapters.");
            }
        } else {
            self.search(data.get_query().to_string(), true);
        }
    }

    fn choose_provider(self: &Rc<Self>, index: i32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();

        data.set_provider_index(index);
        self.chapters.borrow_mut().clear();
        self.current_match.borrow_mut().take();
        self.selected.borrow_mut().clear();
        self.rebuild_chapters();
        self.search(data.get_query().to_string(), true);
    }

    fn search(self: &Rc<Self>, query: String, automatic: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let Some(provider) = usize::try_from(data.get_provider_index())
            .ok()
            .and_then(|index| self.providers.borrow().get(index).cloned())
        else {
            return;
        };
        let query = query.trim().to_owned();

        if query.is_empty() {
            return;
        }

        let request = self.next_request();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        let title = self.title.borrow().clone();
        let year = title.as_ref().map_or(0, |title| title.year);

        if automatic {
            self.status("Searching the source…");
        } else {
            data.set_match_status("Searching…".into());
        }
        data.set_matches(ModelRc::default());
        self.ctx.spawn(
            async move { app.manga_provider_search(&provider.id, query, year).await },
            move |results| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MangaData>();

                match results {
                    Ok(results) => {
                        let best = title
                            .as_ref()
                            .and_then(|title| best_manga_match(title, &results));
                        let best = best.map(|result| MangaMatch {
                            provider: result.provider.clone(),
                            title: result.id.clone(),
                        });

                        if automatic && let Some(best) = best {
                            this.store_match(best);
                            return;
                        }

                        let notice = if results.is_empty() {
                            "No matches at this source."
                        } else {
                            "Choose the matching title."
                        };

                        if automatic {
                            this.status(&format!("{notice} Choose Fix match to pick one."));
                        } else {
                            data.set_match_status(notice.into());
                        }
                        data.set_matches(ModelRc::new(VecModel::from(
                            results
                                .iter()
                                .enumerate()
                                .map(|(index, result)| MangaRow {
                                    index: index as i32,
                                    label: result.title.as_str().into(),
                                    detail: if result.year > 0 {
                                        result.year.to_string().into()
                                    } else {
                                        "".into()
                                    },
                                    ..MangaRow::default()
                                })
                                .collect::<Vec<_>>(),
                        )));
                        *this.matches.borrow_mut() = results;
                    }
                    Err(error) if automatic => {
                        this.notify(notice::failure("The chapters", &error));
                    }
                    Err(error) => data.set_match_status(crate::text::explain(&error).into()),
                }
            },
        );
    }

    fn choose_match(self: &Rc<Self>, index: i32) {
        let matched = usize::try_from(index).ok().and_then(|index| {
            self.matches.borrow().get(index).map(|result| MangaMatch {
                provider: result.provider.clone(),
                title: result.id.clone(),
            })
        });

        if let Some(matched) = matched {
            if let Some(ui) = self.ctx.ui.upgrade() {
                ui.global::<MangaData>().set_match_open(false);
            }
            self.store_match(matched);
        }
    }

    fn store_match(self: &Rc<Self>, matched: MangaMatch) {
        if let Some(id) = self.id
            && let Err(error) = self.profile.save_manga_match(id, &matched)
        {
            self.ctx.toast(&crate::text::explain(&error));
        }

        self.load_chapters(matched);
    }

    fn load_chapters(self: &Rc<Self>, matched: MangaMatch) {
        let request = self.next_request();
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MangaData>().set_refreshing(true);
            if let Some(id) = self.id {
                self.ctx
                    .bind_privacy(&ui, PresenceMedia::manga(id.get(), Some(&matched)));
            }
        }

        *self.current_match.borrow_mut() = Some(matched.clone());
        self.status("Loading chapters…");
        self.ctx.spawn(
            async move { app.manga_chapters(&matched).await },
            move |chapters| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };

                if let Some(ui) = this.ctx.ui.upgrade() {
                    ui.global::<MangaData>().set_refreshing(false);
                }
                this.selected.borrow_mut().clear();
                this.chapter_page.set(0);

                match chapters {
                    Ok(chapters) => {
                        this.status(if chapters.is_empty() {
                            "No chapters found. Try another source or choose Fix match."
                        } else {
                            ""
                        });
                        *this.chapters.borrow_mut() = chapters;
                        this.rebuild_chapters();
                    }
                    Err(error) => this.notify(notice::failure("The chapters", &error)),
                }
            },
        );
    }

    pub(crate) fn trending_is(&self, state: Notice) {
        *self.trending_state.borrow_mut() = state;
        self.render_home();
    }

    fn render_home(&self) {
        let mut rows = Vec::new();
        let mut items = Vec::new();
        let reading: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.status,
                    AniListStatus::Current | AniListStatus::Repeating
                )
            })
            .collect();

        let local = self.local.borrow();
        let mut resumes: Vec<_> = local
            .iter()
            .filter_map(|item| {
                let position = self
                    .profile
                    .manga_position(&local_chapter(item))
                    .ok()
                    .flatten()?;

                (!position.complete).then_some((item, position))
            })
            .collect();

        resumes.sort_by_key(|(_, position)| std::cmp::Reverse(position.updated));

        let sources = self.sources.borrow();

        if !reading.is_empty() || !resumes.is_empty() {
            heading(&mut rows, "Continue reading");

            for (item, position) in resumes {
                local_row(
                    &mut rows,
                    &mut items,
                    item,
                    &format!("Page {} · On this device", position.page + 1),
                );
            }

            for entry in reading {
                list_row(&mut rows, &mut items, entry, sources.get(&entry.key.id));
            }
        }

        if !local.is_empty() {
            heading(&mut rows, "On this device");

            for item in local.iter() {
                local_row(&mut rows, &mut items, item, "On this device");
            }
        }

        for status in STATUSES {
            if matches!(status, AniListStatus::Current | AniListStatus::Repeating)
                && rows
                    .iter()
                    .any(|(row, _)| row.heading && row.label == "Continue reading")
            {
                continue;
            }

            let mut list: Vec<_> = self
                .entries
                .iter()
                .filter(|entry| entry.status == status)
                .collect();

            if !list.is_empty() {
                heading(&mut rows, reading::heading(status));
                list.sort_by_key(|entry| entry_name(entry).to_lowercase());

                for entry in list {
                    list_row(&mut rows, &mut items, entry, sources.get(&entry.key.id));
                }
            }
        }

        let mut unread = self
            .entries
            .iter()
            .filter_map(|entry| {
                let source = sources.get(&entry.key.id)?;
                let unread = source.unread();
                (unread > 0
                    && matches!(
                        entry.status,
                        AniListStatus::Current | AniListStatus::Repeating | AniListStatus::Paused
                    ))
                .then_some((entry, source))
            })
            .peekable();

        if unread.peek().is_some() {
            heading(&mut rows, "New chapters");
            for (entry, source) in unread {
                list_row(&mut rows, &mut items, entry, Some(source));
            }
        }
        drop(sources);

        if !self.trending.borrow().is_empty() {
            heading(&mut rows, "Trending manga");

            for title in self.trending.borrow().iter() {
                let row = MangaRow {
                    index: items.len() as i32,
                    label: title.title.as_str().into(),
                    detail: reading::cover_note(title).into(),
                    banner_url: title.banner.as_str().into(),
                    ..MangaRow::default()
                };

                rows.push((row, title.cover.clone()));
                items.push(Item::Title(title.id));
            }
        }

        let state = self.trending_state.borrow().clone();

        self.notify(match (rows.is_empty(), state.kind) {
            (true, NoticeKind::None) => notice::empty(
                "No manga here yet",
                "Add a library folder, or add manga to your AniList list.",
                "Open settings",
                NoticeAct::Settings,
            ),
            (true, _) => state,
            (false, NoticeKind::Failed) => Notice {
                title: "Trending manga couldn’t be loaded".into(),
                ..state
            },
            (false, _) => Notice::default(),
        });

        *self.items.borrow_mut() = items;
        self.set_rows(rows);
    }

    fn chapters(&self) -> Arc<[MangaChapter]> {
        self.list.borrow().chapters.clone()
    }

    fn rebuild_chapters(&self) {
        let mut chapters = self.chapters.borrow().clone();

        if let Some(title) = self.title.borrow().as_ref() {
            for item in self.local.borrow().iter() {
                if let Some(number) = local_match(title, item) {
                    let chapter = MangaChapter {
                        number,
                        ..local_chapter(item)
                    };

                    chapters.push(chapter);
                }
            }
        }

        let revision = self.chapter_revision.get().wrapping_add(1);
        let tracked = self
            .entries
            .iter()
            .find(|entry| Some(entry.key.id) == self.id)
            .map_or(0, |entry| entry.progress);
        let weak = self.me.clone();
        let profile = self.profile.clone();

        self.chapter_revision.set(revision);
        if chapters.is_empty() {
            self.list.replace(ChapterList::default());
            self.render_chapters();
            return;
        }

        self.ctx.spawn(
            async move { ChapterList::sorted(&profile, chapters, tracked) },
            move |list| {
                if let Some(this) = weak
                    .upgrade()
                    .filter(|this| this.chapter_revision.get() == revision)
                {
                    if let Some(id) = this.id {
                        this.ctx.manga_cache.borrow_mut().remember(
                            this.profile.profile_id(),
                            id,
                            (this.current_match.borrow().clone(), list.chapters.clone()),
                        );
                    }
                    this.list.replace(list);
                    this.selected.borrow_mut().clear();
                    this.render_chapters();
                }
            },
        );
    }

    fn render_chapters(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let chapters = self.chapters();

        if let Some(id) = self.id
            && ui.global::<crate::DiscordData>().get_enabled()
        {
            let mut media = PresenceMedia::manga(id.get(), self.current_match.borrow().as_ref());

            for chapter in chapters.iter() {
                if let MangaSource::Local(path) = &chapter.source {
                    media.add_local_book(path);
                }
            }
            self.ctx.bind_privacy(&ui, media);
        }

        let languages = choices(&chapters, |chapter| &chapter.language);
        let scanlators = choices(&chapters, |chapter| &chapter.scanlator);

        let language = index_choice(&languages, data.get_language_index());
        let scanlator = index_choice(&scanlators, data.get_scanlator_index());
        let list = self.list.borrow();
        let query = self.chapter_query.borrow().clone();

        let shown: Vec<_> = chapters
            .iter()
            .enumerate()
            .filter(|(_, chapter)| {
                language.is_none_or(|value| &chapter.language == value)
                    && scanlator.is_none_or(|value| &chapter.scanlator == value)
            })
            .collect();
        let unread_count = shown.iter().filter(|(index, _)| !list.read(*index)).count();

        if !self.unread_chosen.get() && !shown.is_empty() {
            self.show_unread.set(unread_count > 0);
            data.set_descending(unread_count == 0);
        }

        let mut rows: Vec<(usize, &MangaChapter)> = shown
            .into_iter()
            .filter(|(index, chapter)| {
                (!self.show_unread.get() || !list.read(*index))
                    && (!self.show_downloaded.get()
                        || !live::selectable(self.chapter_download(chapter).phase))
                    && (query.is_empty()
                        || chapter_name(chapter).to_lowercase().contains(&query)
                        || chapter.number.to_lowercase().contains(&query))
            })
            .collect();

        if data.get_descending() {
            rows.reverse();
        }

        let pages = rows.len().div_ceil(CHAPTERS_PER_PAGE);
        let page = self.chapter_page.get().min(pages.saturating_sub(1));
        let selected = self.selected.borrow();
        let visible: Vec<_> = rows
            .iter()
            .skip(page * CHAPTERS_PER_PAGE)
            .take(CHAPTERS_PER_PAGE)
            .copied()
            .collect();

        let models: Vec<_> = visible
            .iter()
            .map(|(index, chapter)| {
                let transfer = self.chapter_download(chapter);

                MangaChapterRow {
                    index: *index as i32,
                    name: chapter_name(chapter).into(),
                    number: chapter.number.as_str().into(),
                    scanlator: chapter.scanlator.as_str().into(),
                    language: language_name(&chapter.language).into(),
                    read: list.read(*index),
                    page: list.positions[*index]
                        .as_ref()
                        .map_or(0, |position| position.page.saturating_add(1) as i32),
                    selectable: live::selectable(transfer.phase),
                    transfer,
                    selected: selected.contains(index),
                }
            })
            .collect();
        let selectable_on_page: Vec<_> = models.iter().filter(|row| row.selectable).collect();
        let resume = list.resume();
        let read_count = (0..chapters.len())
            .filter(|&index| list.read(index))
            .count();

        self.chapter_page.set(page);
        data.set_page_selected(
            !selectable_on_page.is_empty() && selectable_on_page.iter().all(|row| row.selected),
        );
        data.set_selected_count(selected.len() as i32);
        data.set_chapter_page(page as i32);
        data.set_chapter_pages(pages as i32);
        data.set_chapter_total(rows.len() as i32);
        data.set_show_unread(self.show_unread.get());
        data.set_show_downloaded(self.show_downloaded.get());
        data.set_read_label(
            resume
                .map(|index| {
                    chapter_action(
                        &chapters[index].number,
                        read_count > 0 || list.tracked > 0 || list.positions[index].is_some(),
                    )
                })
                .unwrap_or_default()
                .into(),
        );
        data.set_read_count(read_count as i32);
        data.set_available_count(chapters.len() as i32);
        data.set_has_source(!chapters.is_empty() || self.current_match.borrow().is_some());
        data.set_languages(choice_model("All languages", &languages));
        data.set_scanlators(choice_model("All groups", &scanlators));
        data.set_can_read(!chapters.is_empty());
        data.set_chapter_rows(ModelRc::new(VecModel::from(models)));

        self.sync_chapter_focus(&ui, visible.len());
        *self.visible.borrow_mut() = visible.into_iter().map(|(index, _)| index).collect();
    }

    fn sync_chapter_focus(&self, ui: &AppWindow, count: usize) {
        let data = ui.global::<MangaData>();
        let actions = (!data.get_read_label().is_empty())
            .then_some(READ_ITEM)
            .into_iter()
            .chain(
                ui.global::<crate::DiscordData>()
                    .get_enabled()
                    .then_some(PRIVACY_ITEM),
            )
            .chain([ANILIST_ITEM, BOOKS_ITEM])
            .chain(reading::story_item(ui, STORY_ITEM))
            .chain([SOURCES_ITEM]);
        let header = Row::new(focus::row(0), Flow::Horizontal, focus::keyed(actions));
        let focus_rows = (0..count).map(|row| {
            Row::new(
                focus::row(row as i32 + 1),
                Flow::Vertical,
                focus::indexed(1),
            )
        });

        self.focus
            .borrow_mut()
            .set_rows([header].into_iter().chain(focus_rows));
        self.focus.borrow().sync(ui);
    }

    fn chapter_download(&self, chapter: &MangaChapter) -> DownloadStatus {
        if matches!(chapter.source, MangaSource::Provider { .. }) {
            self.downloads.reading(&chapter.key())
        } else {
            DownloadStatus {
                phase: DownloadPhase::Done,
                fraction: 1.0,
                ..Default::default()
            }
        }
    }

    fn selectable(&self, chapters: &[MangaChapter], index: usize) -> bool {
        chapters
            .get(index)
            .is_some_and(|chapter| live::selectable(self.chapter_download(chapter).phase))
    }

    fn download_changed(&self, key: &str, before: DownloadPhase, after: DownloadPhase) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let rows = data.get_chapter_rows();
        let membership_changed = live::selectable(before) != live::selectable(after);

        if membership_changed && !self.selected.borrow().is_empty() {
            let chapters = self.chapters();

            self.selected
                .borrow_mut()
                .retain(|index| self.selectable(&chapters, *index));
        }

        if membership_changed
            && self.show_downloaded.get()
            && self
                .chapters
                .borrow()
                .iter()
                .any(|chapter| chapter.key() == key)
        {
            self.render_chapters();
            return;
        }

        self.downloads.update_chapters(&rows, key);
        if membership_changed {
            let mut selectable = rows.iter().filter(|row| row.selectable).peekable();

            data.set_selected_count(self.selected.borrow().len() as i32);
            data.set_page_selected(
                selectable.peek().is_some() && selectable.all(|row| row.selected),
            );
        }
    }

    fn refresh(self: &Rc<Self>) {
        let matched = self.current_match.borrow().clone();

        if let Some(matched) = matched {
            self.load_chapters(matched);
        }
    }

    fn open_match(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let query = data.get_query();

        data.set_match_query(query.clone());
        data.set_match_status("".into());
        data.set_match_open(true);
        self.search(query.to_string(), false);
    }

    fn open_anilist(&self) {
        let Some(id) = self.id else {
            return;
        };
        let url = format!("https://anilist.co/manga/{id}");
        let ctx = self.ctx.clone();

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&url)).await },
            move |result| match result {
                Ok(Ok(opened)) => {
                    if let Some(notice) = opened.notice("AniList link") {
                        ctx.toast(&notice);
                    }
                }
                _ => ctx.toast("Couldn’t open AniList. Try again."),
            },
        );
    }

    fn set_rows(&self, mut rows: VisibleRows) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        for (row, cover) in &mut rows {
            row.cover = self.ctx.cards.artwork.image(cover, Kind::Cover);
        }

        let data = ui.global::<MangaData>();

        publish_rows(&data, &rows);

        *self.covers.borrow_mut() = rows;
        if self.id.is_none() {
            self.refresh_spotlight();
        }
    }

    fn sync_home_focus(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();

        reading::sync(
            &ui,
            &self.focus,
            data.get_shelves(),
            &data.get_feature(),
            false,
        );
    }

    fn refresh_spotlight(&self) {
        let current = self
            .choices
            .borrow()
            .get(self.rotating.get())
            .map(|choice| choice.0);
        let mut seen = BTreeSet::new();

        let choices = self
            .items
            .borrow()
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match item {
                Item::Title(id) if !self.conceals(*id) && seen.insert(*id) => {
                    Some((*id, index as i32))
                }
                _ => None,
            })
            .take(reading::LIMIT)
            .collect::<Vec<_>>();
        let position = current
            .and_then(|id| choices.iter().position(|choice| choice.0 == id))
            .unwrap_or_default();

        self.rotating.set(position);
        self.choices.replace(choices);
        self.show_spotlight(self.hovered.get().or_else(|| self.rotation_choice()));
    }

    fn rotation_choice(&self) -> Option<i32> {
        self.choices
            .borrow()
            .get(self.rotating.get())
            .map(|choice| choice.1)
            .or_else(|| match self.items.borrow().first()? {
                Item::Title(id) if self.conceals(*id) => None,
                _ => Some(0),
            })
    }

    fn conceals(&self, id: AniListId) -> bool {
        self.ctx
            .cards
            .concealed
            .holds(&akaru_app::SavedCardKey::Manga(id))
    }

    fn preview(&self, index: i32) {
        if self.id.is_some()
            || !self
                .ctx
                .ui
                .upgrade()
                .is_some_and(|ui| crate::styles::shown(&ui).follows)
        {
            return;
        }

        let target = (index >= 0).then_some(index);

        if self.hovered.replace(target) == target {
            return;
        }

        self.show_spotlight(target.or_else(|| self.rotation_choice()));
    }

    fn show_spotlight(&self, index: Option<i32>) {
        self.featured.set(index);
        self.paint_spotlight();
        self.sync_home_focus();

        let Some(index) = index.and_then(|index| usize::try_from(index).ok()) else {
            return;
        };
        let Some(id) = self.items.borrow().get(index).and_then(|item| match item {
            Item::Title(id) => Some(*id),
            _ => None,
        }) else {
            return;
        };

        if self.ctx.offline.get()
            || self.trending.borrow().iter().any(|entry| entry.id == id)
            || !self.requested.borrow_mut().insert(id)
        {
            return;
        }

        let profile = self.profile.clone();
        let weak = self.me.clone();

        self.ctx.spawn(
            async move { tokio::time::timeout(Duration::from_secs(12), profile.manga_title(id)).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                if let Ok(Ok(title)) = result {
                    this.hero_metadata.borrow_mut().insert(id, title);
                    this.paint_spotlight();
                }
            },
        );
    }

    fn paint_spotlight(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();
        let Some(index) = self.featured.get() else {
            data.set_feature(Feature::default());
            return;
        };
        let rows = self.covers.borrow();

        let Some((row, cover_url)) = rows
            .iter()
            .find(|(row, _)| !row.heading && row.index == index)
        else {
            return;
        };
        let items = self.items.borrow();
        let id = match items.get(index as usize) {
            Some(Item::Title(id)) => Some(*id),
            _ => None,
        };
        let cached = self.hero_metadata.borrow();
        let trending = self.trending.borrow();

        let title = id.and_then(|id| {
            cached
                .get(&id)
                .or_else(|| trending.iter().find(|entry| entry.id == id))
        });
        let name = title.map_or_else(|| row.label.to_string(), |title| title.title.clone());
        let mut detail = row.detail.to_string();
        let mut description = String::new();
        let mut banner = Image::default();
        let mut cover = self.ctx.cards.artwork.image(cover_url, Kind::Cover);

        if let Some(title) = title {
            let mut context = Vec::new();

            if detail == reading::cover_note(title) {
                detail.clear();
            }
            if title.year > 0 {
                context.push(title.year.to_string());
            }
            if let Some(chapters) = title.total
                && !detail.contains(" of ")
            {
                context.push(crate::text::count(chapters as usize, "chapter", "chapters"));
            }
            if let Some(volumes) = title.volumes {
                context.push(crate::text::count(volumes as usize, "volume", "volumes"));
            }
            if !context.is_empty() {
                if !detail.is_empty() {
                    context.insert(0, detail);
                }
                detail = context.join(" · ");
            }
            description = crate::text::strip_markup(&title.description);
            if !title.banner.is_empty() && title.banner != title.cover {
                banner = self.ctx.cards.artwork.image(&title.banner, Kind::Banner);
            }
            if !title.cover.is_empty() {
                let full = self.ctx.cards.artwork.image(&title.cover, Kind::Cover);
                if full.size().width > 0 {
                    cover = full;
                }
            }
        }

        let hover = ui.global::<HoverCard>();
        let mut poster = hover.get_poster();

        if hover.get_open()
            && hover.get_owner() == 2
            && poster.id == index
            && banner.size().width > banner.size().height
        {
            poster.banner = banner.clone();
            poster.has_banner = true;
            hover.set_poster(poster);
        }

        let choices = self.choices.borrow();
        let count = choices.len();
        let at = choices
            .iter()
            .position(|choice| choice.1 == index)
            .unwrap_or(self.rotating.get());

        let neighbor = |step: usize| {
            if count < 2 {
                return Image::default();
            }

            let (id, target) = choices[(at + step) % count];

            if let Some(title) = cached
                .get(&id)
                .or_else(|| trending.iter().find(|item| item.id == id))
            {
                let image = self.ctx.cards.artwork.cached(&title.banner);
                if image.size().width > image.size().height {
                    return image;
                }
            }
            rows.iter()
                .find(|(row, _)| !row.heading && row.index == target)
                .map(|(row, _)| row.cover.clone())
                .unwrap_or_default()
        };

        if banner.size().width <= banner.size().height {
            banner = Image::default();
        }
        data.set_feature(Feature {
            item: Slide {
                id: index,
                title: name.into(),
                episodes: detail.into(),
                synopsis: description.into(),
                cover,
                banner: banner.clone(),
                ..Default::default()
            },
            action: row.action.clone(),
            banner,
            previous: neighbor(count.saturating_sub(1)),
            next: neighbor(1),
            reading: true,
            section: ui.global::<Ids>().get_manga(),
            index: at as i32,
            count: count as i32,
            ..Default::default()
        });
    }

    fn act(&self) {
        let Some(index) = self.featured.get() else {
            return;
        };
        let items = self.items.borrow();

        let Some(Item::Title(id)) = items.get(index as usize) else {
            self.select(index);
            return;
        };
        let id = *id;
        let sources = self.sources.borrow();

        let Some(source) = sources.get(&id) else {
            self.select(index);
            return;
        };

        if !source.list.chapters.is_empty() {
            self.resume_title(id, &source.list);
            return;
        }

        let Some(matched) = source.matched.clone() else {
            return;
        };
        let tracked = source.list.tracked;
        let app = self.ctx.app.clone();
        let profile = self.profile.clone();
        let weak = self.me.clone();
        let request = self.next_request();

        self.ctx.spawn(
            async move {
                let chapters = app.manga_chapters(&matched).await?;
                Ok::<_, ReadingError>((matched, ChapterList::sorted(&profile, chapters, tracked)))
            },
            move |result| {
                let Some(this) = weak.upgrade().filter(|this| this.request.get() == request) else {
                    return;
                };
                match result {
                    Ok((matched, list)) if !list.chapters.is_empty() => {
                        this.ctx.manga_cache.borrow_mut().remember(
                            this.profile.profile_id(),
                            id,
                            (Some(matched), list.chapters.clone()),
                        );
                        this.resume_title(id, &list);
                    }
                    Ok(_) => this.ctx.open(Page::MangaTitle(id)),
                    Err(error) => this.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn resume_title(&self, id: AniListId, list: &ChapterList) {
        let Some(entry) = self.entries.iter().find(|e| e.key.id == id) else {
            return;
        };
        let title = cached_title(entry);

        self.ctx.open(Page::MangaReader(ReaderRequest {
            title: title.title,
            cover: Some(title.cover),
            target: Some((id, title.total)),
            chapters: list.chapters.clone(),
            index: list.resume().unwrap_or_default(),
            resume: true,
        }));
    }

    fn select(&self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };

        if self.id.is_some() {
            self.open_chapter(self.chapters(), index, true);
            return;
        }

        match self.items.borrow().get(index) {
            Some(Item::Title(id)) => self.ctx.open(Page::MangaTitle(*id)),
            Some(Item::Local(item)) => {
                let mut chapter = local_chapter(item);
                let mut name = item.title.clone();
                let matched = self.entries.iter().find_map(|entry| {
                    let title = cached_title(entry);
                    let number = local_match(&title, item)?;

                    Some((title, number))
                });

                let cover = matched.as_ref().map(|(title, _)| title.cover.clone());
                let target = matched.map(|(title, number)| {
                    name = title.title;
                    chapter.number = number;

                    (title.id, title.total)
                });

                self.ctx.open(Page::MangaReader(ReaderRequest {
                    title: name,
                    cover,
                    target,
                    chapters: vec![chapter].into(),
                    index: 0,
                    resume: true,
                }));
            }
            None => {}
        }
    }

    fn start(&self, resume: bool) {
        let chapters = self.chapters();
        let index = if resume {
            self.list.borrow().resume().unwrap_or_default()
        } else {
            0
        };

        self.open_chapter(chapters, index, resume);
    }

    fn open_chapter(&self, chapters: Arc<[MangaChapter]>, index: usize, resume: bool) {
        let Some(chapter) = chapters.get(index) else {
            return;
        };
        let title = self.title.borrow();
        let target = self
            .id
            .map(|id| (id, title.as_ref().and_then(|title| title.total)));
        let name = title
            .as_ref()
            .map_or_else(|| chapter_label(chapter), |title| title.title.clone());

        self.ctx.open(Page::MangaReader(ReaderRequest {
            title: name,
            cover: title.as_ref().map(|title| title.cover.clone()),
            target,
            chapters,
            index,
            resume,
        }));
    }

    fn download(&self, index: i32) {
        if let Ok(index) = usize::try_from(index) {
            self.download_chapters(vec![index]);
        }
    }

    fn download_chapters(&self, indexes: Vec<usize>) {
        let all = self.chapters();
        let wanted: Vec<_> = indexes
            .into_iter()
            .filter(|index| self.selectable(&all, *index))
            .filter_map(|index| all.get(index).cloned())
            .collect();

        if wanted.is_empty() {
            self.render_chapters();
            return;
        }

        for chapter in &wanted {
            self.downloads
                .pending(&chapter.key(), DownloadPhase::Queued);
        }

        let app = self.ctx.app.clone();
        let weak = self.me.clone();
        let count = wanted.len();
        let title = self
            .title
            .borrow()
            .as_ref()
            .map_or_else(|| "Manga".to_owned(), |title| title.title.clone());
        let media = self.id;

        self.ctx.spawn(
            async move {
                let mut failed = Vec::new();

                for chapter in wanted {
                    let key = chapter.key();
                    let result = async {
                        let request = app
                            .reading_download_request(chapter, title.clone(), media)
                            .await?;

                        app.request_reading_download(request).await
                    }
                    .await;

                    if let Err(error) = result {
                        failed.push((key, crate::text::explain(&error)));
                    }
                }

                failed
            },
            move |failed| {
                let Some(this) = weak.upgrade() else { return };

                for (key, _) in &failed {
                    this.downloads.pending(key, DownloadPhase::Rejected);
                }
                match failed.first() {
                    Some((_, error)) => this.ctx.toast(error),
                    None if count == 1 => this.ctx.toast("Chapter added to Downloads"),
                    None => this
                        .ctx
                        .toast(&format!("{count} chapters added to Downloads")),
                }
            },
        );
    }

    fn next_request(&self) -> u64 {
        let next = self.request.get().wrapping_add(1);

        self.request.set(next);
        next
    }

    fn status(&self, status: &str) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MangaData>().set_status(status.into());
        }
        self.notify(Notice::default());
    }

    fn notify(&self, notice: Notice) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MangaData>().set_notice(notice.clone());
            notice::offer(&self.focus, &ui, &notice);
        }
    }
}

impl Controller for MangaController {
    fn concealed_changed(&self) {
        if self.id.is_none() {
            self.refresh_spotlight();
        }
    }

    fn card_destination(&self, owner: i32, id: i32) -> Option<Page> {
        if owner != 2 || self.id.is_some() {
            return None;
        }
        match self.items.borrow().get(usize::try_from(id).ok()?)? {
            Item::Title(id) => Some(Page::MangaTitle(*id)),
            _ => None,
        }
    }

    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn back(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<MangaData>();

        if data.get_source_menu() {
            data.set_source_menu(false);
        } else if data.get_match_open() {
            data.invoke_close_match();
        } else {
            return false;
        }
        true
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        if self.id.is_some() {
            return None;
        }

        let data = ui.global::<MangaData>();

        if let Some(index) = reading::turn(ui, pressed, &data.get_feature()) {
            data.invoke_choose_feature(index);
            return Some(true);
        }
        if let Some(akaru_focus::Intent::Move(direction)) = pressed.routed().intent {
            return home::step(&self.focus, ui, direction);
        }
        None
    }

    fn activate(&self, ui: &AppWindow, focus: Focus) -> bool {
        if focus.section != self.focus.borrow().content() {
            return false;
        }

        let row = focus.row.0 as usize;

        if self.id.is_some() && row == 0 {
            match focus::item_value(focus) {
                READ_ITEM => self.start(true),
                PRIVACY_ITEM => ui.global::<crate::DiscordData>().invoke_toggle(),
                ANILIST_ITEM => self.open_anilist(),
                BOOKS_ITEM => self.ctx.open(Page::Books),
                STORY_ITEM => reading::toggle_story(ui),
                _ => ui.global::<MangaData>().set_source_menu(true),
            }
        } else if self.id.is_some() {
            let chapter = self.visible.borrow().get(row.wrapping_sub(1)).copied();

            if let Some(chapter) = chapter {
                self.select(chapter as i32);
            }
        } else if row == reading::TOOLS as usize {
            self.ctx.open(Page::Books);
        } else if row == 0 {
            let feature = ui.global::<MangaData>().get_feature();
            if focus::item_index(focus) == 0 && !feature.action.is_empty() {
                self.act();
            } else {
                self.select(feature.item.id);
            }
        } else if let Some(card) = reading::card(ui, ui.global::<MangaData>().get_shelves(), focus)
        {
            self.select(card);
        }
        true
    }

    fn artwork(&self, url: &str, image: &Image) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaData>();

        if self
            .title
            .borrow()
            .as_ref()
            .is_some_and(|title| title.cover == url)
        {
            data.set_cover(image.clone());
        }
        if self
            .title
            .borrow()
            .as_ref()
            .is_some_and(|title| !title.banner.is_empty() && title.banner == url)
        {
            data.set_banner(image.clone());
        }

        if self
            .portraits
            .borrow()
            .iter()
            .any(|portrait| portrait == url)
        {
            let characters = data.get_characters();

            for (index, portrait) in self.portraits.borrow().iter().enumerate() {
                if portrait == url
                    && let Some(mut member) = characters.row_data(index)
                {
                    member.portrait = image.clone();
                    characters.set_row_data(index, member);
                }
            }
        }

        let mut rows = self.covers.borrow_mut();

        if rows.iter().any(|(_, cover)| cover == url) {
            for (row, cover) in rows.iter_mut().filter(|(_, cover)| cover == url) {
                row.cover = image.clone();

                let _ = cover;
            }

            publish_rows(&data, &rows);
        }
        drop(rows);
        if self.id.is_none()
            && (self.covers.borrow().iter().any(|(_, cover)| cover == url)
                || self
                    .hero_metadata
                    .borrow()
                    .values()
                    .any(|title| title.cover == url || title.banner == url)
                || self
                    .trending
                    .borrow()
                    .iter()
                    .any(|title| title.cover == url || title.banner == url))
        {
            self.paint_spotlight();
        }
    }
}

pub(crate) fn publish_rows(data: &MangaData<'_>, rows: &VisibleRows) {
    let mut shelves = Vec::new();
    let mut entries = Vec::new();
    let mut name = slint::SharedString::new();

    for (row, url) in rows {
        if row.heading {
            if !entries.is_empty() {
                shelves.push(Shelf {
                    title: name,
                    cards: std::mem::take(&mut entries),
                });
            }
            name = row.label.clone();
        } else {
            entries.push(Poster {
                id: row.index,
                title: row.label.clone(),
                season: row.detail.clone(),
                format_line: row.detail.clone(),
                cover: row.cover.clone(),
                cover_url: url.as_str().into(),
                banner_url: row.banner_url.clone(),
                has_banner: !row.banner_url.is_empty(),
                progress: row.progress,
                progress_text: row.progress_text.clone(),
                action: if row.action.is_empty() {
                    "Details".into()
                } else {
                    row.action.clone()
                },
                ..Poster::default()
            });
        }
    }
    if !entries.is_empty() {
        shelves.push(Shelf {
            title: name,
            cards: entries,
        });
    }
    refresh(data.get_shelves(), shelves, |model| data.set_shelves(model));
}

pub(super) fn chapter_label(chapter: &MangaChapter) -> String {
    match (chapter.number.is_empty(), chapter.title.is_empty()) {
        (false, false) => format!("Chapter {} · {}", chapter.number, chapter.title),
        (false, true) => format!("Chapter {}", chapter.number),
        (true, false) => chapter.title.clone(),
        (true, true) => "Chapter".into(),
    }
}

fn cached_title(entry: &AniListEntry) -> MangaTitle {
    let media = entry.media.as_ref();

    MangaTitle {
        id: entry.key.id,
        title: entry_name(entry),
        aliases: media
            .and_then(|media| media.original_title.clone())
            .into_iter()
            .collect(),
        description: String::new(),
        cover: media
            .and_then(|media| media.cover_url.clone())
            .unwrap_or_default(),
        banner: String::new(),
        year: 0,
        total: media.and_then(|media| media.chapters),
        volumes: media.and_then(|media| media.volumes),
        novel: false,
        details: Default::default(),
    }
}

fn local_row(
    rows: &mut VisibleRows,
    items: &mut Vec<Item>,
    local: &LocalReadingItem,
    detail: &str,
) {
    let row = MangaRow {
        index: items.len() as i32,
        label: local.title.as_str().into(),
        action: reading::action(
            local_name(&local.title).1.unwrap_or_default(),
            detail.starts_with("Page "),
        )
        .into(),
        detail: detail.into(),
        ..MangaRow::default()
    };

    rows.push((row, String::new()));
    items.push(Item::Local(local.clone()));
}

fn local_chapter(item: &LocalReadingItem) -> MangaChapter {
    MangaChapter {
        number: String::new(),
        title: item.title.clone(),
        language: String::new(),
        scanlator: String::new(),
        source: MangaSource::Local(item.path.clone()),
    }
}

fn local_match(title: &MangaTitle, item: &LocalReadingItem) -> Option<String> {
    let (base, number) = local_name(&item.title);
    let parent = item
        .path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let base_key = reading_title_key(base);
    let parent_key = reading_title_key(parent);

    let matched = std::iter::once(&title.title)
        .chain(&title.aliases)
        .map(|name| reading_title_key(name))
        .any(|name| {
            !name.is_empty()
                && (name == base_key
                    || (number.is_some() && base_key.is_empty() && name == parent_key))
        });

    matched.then(|| number.unwrap_or("1").to_owned())
}

fn local_name(name: &str) -> (&str, Option<&str>) {
    let name = name.trim();
    let number_start = name
        .rfind(|character: char| !character.is_ascii_digit() && character != '.')
        .map_or(0, |index| {
            index + name[index..].chars().next().map_or(0, char::len_utf8)
        });

    let number = &name[number_start..];

    if number.is_empty() || number.parse::<f64>().is_err() {
        return (name, None);
    }

    let base = name[..number_start].trim_end_matches([' ', '-', '_']);
    let lower = base.to_ascii_lowercase();

    for marker in ["chapter", "ch", "c"] {
        if let Some(prefix) = lower.strip_suffix(marker)
            && prefix.ends_with([' ', '-', '_'])
        {
            return (
                base[..prefix.len()].trim_end_matches([' ', '-', '_']),
                Some(number),
            );
        }
        if lower == marker {
            return ("", Some(number));
        }
    }

    (base, Some(number))
}

fn chapter_name(chapter: &MangaChapter) -> String {
    if !chapter.title.trim().is_empty() {
        chapter.title.clone()
    } else if !chapter.number.is_empty() {
        format!("Chapter {}", chapter.number)
    } else {
        "Chapter".to_owned()
    }
}

fn language_name(code: &str) -> String {
    let name = match code.to_ascii_lowercase().as_str() {
        "en" => "English",
        "ja" | "jp" => "日本語",
        "es" => "Español",
        "es-la" => "Español (Latinoamérica)",
        "fr" => "Français",
        "de" => "Deutsch",
        "it" => "Italiano",
        "pt" => "Português",
        "pt-br" => "Português (Brasil)",
        "ru" => "Русский",
        "zh" => "中文",
        "zh-hk" => "中文 (香港)",
        "ko" => "한국어",
        "id" => "Bahasa Indonesia",
        "vi" => "Tiếng Việt",
        "tr" => "Türkçe",
        "pl" => "Polski",
        "ar" => "العربية",
        "th" => "ไทย",
        _ => return code.to_owned(),
    };

    name.to_owned()
}

fn choices(chapters: &[MangaChapter], value: impl Fn(&MangaChapter) -> &str) -> Vec<String> {
    chapters
        .iter()
        .map(value)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn choice_model(all: &str, choices: &[String]) -> ModelRc<slint::SharedString> {
    ModelRc::new(VecModel::from(
        std::iter::once(all)
            .chain(choices.iter().map(String::as_str))
            .map(Into::into)
            .collect::<Vec<_>>(),
    ))
}

fn index_choice(choices: &[String], index: i32) -> Option<&String> {
    usize::try_from(index.checked_sub(1)?)
        .ok()
        .and_then(|index| choices.get(index))
}

fn heading(rows: &mut VisibleRows, text: &str) {
    rows.push((
        MangaRow {
            label: text.into(),
            heading: true,
            ..MangaRow::default()
        },
        String::new(),
    ));
}

fn entry_name(entry: &AniListEntry) -> String {
    entry
        .media
        .as_ref()
        .and_then(|media| media.title.clone())
        .unwrap_or_else(|| format!("AniList #{}", entry.key.id))
}

fn list_row(
    rows: &mut VisibleRows,
    items: &mut Vec<Item>,
    entry: &AniListEntry,
    source: Option<&Source>,
) {
    let cover = entry
        .media
        .as_ref()
        .and_then(|media| media.cover_url.clone())
        .unwrap_or_default();
    let label = entry_name(entry);
    let (detail, progress) = reading::progress(entry);
    let unread = source.map_or(0, Source::unread);

    let progress_text = if unread > 0 && progress == 0.0 {
        format!("{unread} unread")
    } else {
        String::new()
    };

    rows.push((
        MangaRow {
            index: items.len() as i32,
            label: label.into(),
            progress,
            action: source.map(|s| s.label().into()).unwrap_or_default(),
            progress_text: progress_text.into(),
            detail: detail.into(),
            ..MangaRow::default()
        },
        cover,
    ));
    items.push(Item::Title(entry.key.id));
}

#[cfg(test)]
mod tests {
    use akaru_app::{MangaChapter, MangaPosition, MangaSource, Timestamp};

    use super::{ChapterList, Source, chapter_action};

    #[test]
    fn feature_names_the_saved_chapter_and_counts_only_unopened_chapters() {
        let chapters = ["1", "2", "3", "3"].map(|number| MangaChapter {
            number: number.into(),
            title: String::new(),
            scanlator: String::new(),
            language: String::new(),
            source: MangaSource::Saved(number.into()),
        });
        let mut source = Source {
            matched: None,
            list: ChapterList {
                chapters: chapters.into(),
                positions: vec![None; 4],
                tracked: 0,
            },
        };

        assert_eq!(source.label(), "Read");

        source.list.tracked = 1;
        source.list.positions[1] = Some(MangaPosition {
            updated: Timestamp::from_unix_millis(5),
            page: 8,
            complete: false,
        });

        assert_eq!(source.label(), "Continue · Chapter 2");
        assert_eq!(source.unread(), 1);

        source.list.tracked = 3;

        assert_eq!(source.unread(), 0);
        assert_eq!(source.label(), "Read");
    }

    #[test]
    fn continue_uses_the_most_recent_unfinished_chapter_then_the_first_unread() {
        let chapters = ["1", "2", "3", "4.5"].map(|number| MangaChapter {
            number: number.into(),
            title: String::new(),
            scanlator: String::new(),
            language: String::new(),
            source: MangaSource::Saved(number.into()),
        });
        let saved = |when, complete| {
            Some(MangaPosition {
                updated: Timestamp::from_unix_millis(when),
                page: 2,
                complete,
            })
        };

        let mut list = ChapterList {
            chapters: chapters.into(),
            positions: vec![None, None, saved(5, false), saved(20, false)],
            tracked: 1,
        };

        assert!(list.read(0));
        assert_eq!(list.resume(), Some(3));
        assert_eq!(
            chapter_action(&list.chapters[list.resume().unwrap()].number, true),
            "Continue chapter 4.5"
        );

        list.positions[3] = saved(30, true);

        assert!(list.read(3));
        assert_eq!(list.resume(), Some(2));

        list.positions[2] = saved(40, true);

        assert_eq!(list.resume(), Some(1));

        list.tracked = 2;

        assert_eq!(list.resume(), None);
        assert_eq!(chapter_action("", true), "Continue reading");
        assert_eq!(chapter_action("1", false), "Start reading");
    }
}
