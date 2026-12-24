use std::collections::BTreeMap;

use akaru_app::{
    App, BookItem, MangaTitle, NovelCategory, NovelDetails, NovelKind, NovelSearchResult,
    PresenceMedia, ReadingError, ReadingProfile, novel_chapter_item,
};
use akaru_discord::PublicImage;
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use super::{ImageSource, NovelsController, catalogue::names, categories::Categories, model};
use crate::{
    MangaChapterRow, NovelSection, NovelsData,
    artwork::Kind,
    pages::{books::reading_page, manga::chapter_action, notice, reading},
    presence::{ReadingContext, ReadingKind},
    text,
};

const PAGE_SIZE: usize = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChapterView {
    pub category: Option<String>,
    pub page: usize,
    pub unread: bool,
    pub query: String,
}

struct Chapter {
    book: BookItem,
    number: String,
    category: Option<String>,
    complete: Option<bool>,
}

pub(super) struct Entry {
    media: PresenceMedia,
    provider: String,
    kind: ReadingKind,
    novel: NovelDetails,
    categories: Categories,
    chapters: Vec<Chapter>,
    view: ChapterView,
}

fn fallback<'a>(value: &'a str, other: &'a str) -> &'a str {
    if value.is_empty() { other } else { value }
}

impl Entry {
    async fn load(
        app: &App,
        profile: &ReadingProfile,
        provider: String,
        item: NovelSearchResult,
        mut view: ChapterView,
    ) -> Result<Self, ReadingError> {
        let (mut novel, rows) = app.novel(&provider, &item.id).await?;
        let kind = if app
            .novel_sources(NovelKind::LightNovel)?
            .iter()
            .any(|source| source.id == provider)
        {
            ReadingKind::LightNovel
        } else {
            ReadingKind::WebNovel
        };
        let mut chapters = Vec::with_capacity(rows.len());

        novel.cover = fallback(&novel.cover, &item.cover).to_owned();
        novel.banner = fallback(&novel.banner, &item.banner).to_owned();
        novel.synopsis = fallback(&novel.synopsis, &item.synopsis).to_owned();

        for row in rows {
            let book = novel_chapter_item(&provider, &novel, &row);
            let complete = profile
                .book_position(&book.key)?
                .map(|position| position.complete);

            chapters.push(Chapter {
                book,
                number: row.number.map(|n| n.to_string()).unwrap_or_default(),
                category: row.category,
                complete,
            });
        }

        let known = |id: &str| novel.categories.iter().any(|category| category.id == id);
        let ungrouped = chapters
            .iter()
            .any(|chapter| !chapter.category.as_deref().is_some_and(known));

        if !novel.categories.is_empty() && ungrouped {
            let mut id = String::new();

            while known(&id) {
                id.push('_');
            }
            for chapter in &mut chapters {
                if !chapter.category.as_deref().is_some_and(known) {
                    chapter.category = Some(id.clone());
                }
            }
            novel.categories.push(NovelCategory {
                id,
                title: "Other chapters".into(),
                description: String::new(),
                cover: String::new(),
                banner: String::new(),
                anilist_id: None,
                order: None,
                parent: None,
                group: None,
            });
        }

        let categories = Categories::new(&novel.groups, &novel.categories);
        let saved = profile.novel_category(&provider, &novel.id)?;
        let resume = chapters
            .iter()
            .rfind(|chapter| chapter.complete == Some(false))
            .or_else(|| {
                chapters
                    .iter()
                    .any(|c| c.complete.is_some())
                    .then(|| chapters.iter().find(|c| c.complete.is_none()))
                    .flatten()
            });

        let initial = categories.initial(
            view.category.as_deref(),
            saved.as_deref(),
            resume.and_then(|chapter| chapter.category.as_deref()),
        );

        view.category = initial.map(|index| novel.categories[index].id.clone());

        let mut media = profile.novel_presence(&provider, &item.id)?;
        let ids = novel.anilist_id.into_iter().chain(
            novel
                .categories
                .iter()
                .filter_map(|category| category.anilist_id),
        );

        media.include(PresenceMedia::novel(&provider, &novel.id, ids));
        Ok(Self {
            media,
            provider,
            kind,
            novel,
            categories,
            chapters,
            view,
        })
    }

    fn reading(&self, chapter: &Chapter, art: &BTreeMap<u32, MangaTitle>) -> ReadingContext {
        let lineage = self
            .categories
            .index(chapter.category.as_deref())
            .into_iter()
            .flat_map(|index| self.categories.lineage(index))
            .map(|index| &self.novel.categories[index])
            .collect::<Vec<_>>();
        let groups = lineage.iter().rev();

        let part = groups
            .map(|category| category.title.trim())
            .filter(|title| !title.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let sources = lineage
            .iter()
            .map(|category| (category.cover.as_str(), category.anilist_id))
            .chain([(self.novel.cover.as_str(), self.novel.anilist_id)]);
        let artwork = sources
            .flat_map(|(cover, id)| {
                [
                    Some(cover.to_owned()),
                    id.and_then(|id| art.get(&id))
                        .map(|title| title.cover.clone()),
                ]
            })
            .flatten()
            .find(|cover| PublicImage::new(cover).is_some());
        let anilist = lineage
            .iter()
            .find_map(|category| category.anilist_id)
            .or(self.novel.anilist_id);

        ReadingContext {
            media: self.media.clone(),
            kind: self.kind,
            work: Some(self.novel.title.clone()).filter(|title| !title.is_empty()),
            part: Some(part).filter(|part| !part.is_empty()),
            artwork,
            anilist,
        }
    }

    fn category(&self) -> Option<usize> {
        self.categories.index(self.view.category.as_deref())
    }

    fn lineage(&self, selected: Option<usize>) -> impl Iterator<Item = &NovelCategory> {
        selected
            .into_iter()
            .flat_map(|index| self.categories.lineage(index))
            .map(|index| &self.novel.categories[index])
    }

    fn group(&self) -> impl DoubleEndedIterator<Item = (usize, &Chapter)> {
        let selected = self.category();

        self.chapters
            .iter()
            .enumerate()
            .filter(move |(_, chapter)| {
                selected.is_none_or(|index| {
                    self.categories.includes(index, chapter.category.as_deref())
                })
            })
    }

    fn resume(&self) -> Option<usize> {
        self.group()
            .rfind(|(_, chapter)| chapter.complete == Some(false))
            .or_else(|| self.group().find(|(_, chapter)| chapter.complete.is_none()))
            .or_else(|| self.group().next())
            .map(|(index, _)| index)
    }

    fn filtered(&self) -> Vec<usize> {
        let needle = self.view.query.trim().to_lowercase();

        self.group()
            .filter(|(_, chapter)| {
                (!self.view.unread || chapter.complete != Some(true))
                    && (needle.is_empty()
                        || chapter.book.title.to_lowercase().contains(&needle)
                        || chapter.number.contains(&needle))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn image(
        &self,
        art: &BTreeMap<u32, MangaTitle>,
        selected: Option<usize>,
        kind: Kind,
    ) -> ImageSource {
        let source = self
            .lineage(selected)
            .map(|c| (&c.cover, &c.banner, c.anilist_id))
            .chain([(&self.novel.cover, &self.novel.banner, self.novel.anilist_id)])
            .find_map(|(cover, banner, id)| {
                let url = if kind == Kind::Banner { banner } else { cover };

                if !url.is_empty() {
                    return Some(url);
                }

                id.and_then(|id| art.get(&id))
                    .map(|title| {
                        if kind == Kind::Banner {
                            &title.banner
                        } else {
                            &title.cover
                        }
                    })
                    .filter(|url| !url.is_empty())
            });

        source
            .map(|url| ImageSource::new(&self.provider, url))
            .unwrap_or_default()
    }

    fn images(&self, controller: &NovelsController) -> (ImageSource, ImageSource) {
        let art = controller.metadata.borrow();
        let image = |kind| self.image(&art, self.category(), kind);

        (image(Kind::Cover), image(Kind::Banner))
    }

    fn sections(&self, controller: &NovelsController, group: Option<usize>) -> Vec<NovelSection> {
        let art = controller.metadata.borrow();
        let roots = self.categories.visible_roots(group);
        let mut sections = Vec::with_capacity(roots.len());

        for &root in roots {
            let category = &self.novel.categories[root];
            let source = self.image(&art, Some(root), Kind::Cover);

            sections.push(NovelSection {
                index: root as i32,
                title: category.title.as_str().into(),
                cover: controller.cached(&source),
                ..Default::default()
            });
        }

        for chapter in &self.chapters {
            if let Some(index) = self.categories.index(chapter.category.as_deref()) {
                let root = self.categories.root(index);
                let Ok(position) = roots.binary_search(&root) else {
                    continue;
                };
                let section = &mut sections[position];

                section.total += 1;
                section.read += i32::from(chapter.complete == Some(true));
                section.started |= chapter.complete == Some(false);
            }
        }
        sections
    }

    fn resume_in_group(&self, group: usize) -> Option<usize> {
        if self
            .category()
            .and_then(|index| self.categories.group_of(index))
            == Some(group)
        {
            return self.category();
        }

        let in_group = |chapter: &&Chapter| {
            self.categories
                .index(chapter.category.as_deref())
                .filter(|&index| self.categories.group_of(index) == Some(group))
        };

        self.chapters
            .iter()
            .rfind(|chapter| chapter.complete == Some(false) && in_group(chapter).is_some())
            .and_then(|chapter| in_group(&chapter))
            .or_else(|| {
                self.chapters
                    .iter()
                    .any(|chapter| chapter.complete.is_some() && in_group(&chapter).is_some())
                    .then(|| {
                        self.chapters
                            .iter()
                            .find(|chapter| {
                                chapter.complete.is_none() && in_group(chapter).is_some()
                            })
                            .and_then(|chapter| in_group(&chapter))
                    })
                    .flatten()
            })
            .or_else(|| self.categories.visible_roots(Some(group)).first().copied())
    }

    pub(super) fn view(&self) -> ChapterView {
        self.view.clone()
    }
}

impl NovelsController {
    fn remember(&self, entry: &Entry) {
        let novel = &entry.novel;
        let chapters = entry
            .group()
            .map(|(_, ch)| (ch.book.key.clone(), ch.number.clone()))
            .collect::<Vec<_>>();

        if chapters.is_empty() {
            return;
        }
        self.ctx.novel_cache.borrow_mut().remember(
            self.profile.profile_id(),
            (entry.provider.clone(), novel.id.clone()),
            super::Cached {
                chapters: chapters.into(),
                item: NovelSearchResult {
                    id: novel.id.clone(),
                    title: novel.title.clone(),
                    cover: novel.cover.clone(),
                    banner: novel.banner.clone(),
                    synopsis: novel.synopsis.clone(),
                },
                anilist: novel.anilist_id.or_else(|| {
                    entry
                        .category()
                        .and_then(|index| novel.categories[index].anilist_id)
                }),
            },
        );
    }

    pub(super) fn resume_provider(
        &self,
        provider: String,
        item: NovelSearchResult,
        view: ChapterView,
    ) {
        let app = self.ctx.app.clone();
        let profile = self.profile.clone();
        let weak = self.me.clone();
        let generation = self.generation.get();
        let serial = self.turning.get().wrapping_add(1);

        self.turning.set(serial);
        self.ctx.spawn(
            async move { Entry::load(&app, &profile, provider, item, view).await },
            move |result| {
                let Some(this) = weak.upgrade().filter(|this| {
                    generation == this.generation.get() && serial == this.turning.get()
                }) else {
                    return;
                };
                match result {
                    Ok(entry) => {
                        this.remember(&entry);
                        if let Some(index) = entry.resume() {
                            this.open_chapter(&entry, index);
                        } else {
                            this.ctx.toast("No chapters found");
                        }
                    }
                    Err(error) => this.ctx.toast(&text::explain(&error)),
                }
            },
        );
    }

    fn open_chapter(&self, entry: &Entry, index: usize) {
        let chapter = &entry.chapters[index];
        let art = self.metadata.borrow();
        let order = entry
            .chapters
            .iter()
            .map(|chapter| (chapter.book.clone(), entry.reading(chapter, &art)))
            .collect();

        let reading = entry.reading(chapter, &art);

        super::super::read_aloud::set_chapters(&self.ctx, order);
        self.ctx.open(reading_page(chapter.book.clone(), reading));
    }

    pub(super) fn open_entry(&self, provider: String, item: NovelSearchResult, view: ChapterView) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let app = self.ctx.app.clone();
        let profile = self.profile.clone();
        let weak = self.me.clone();

        match profile.novel_presence(&provider, &item.id) {
            Ok(media) => self.ctx.bind_privacy(&ui, media),
            Err(error) => {
                data.set_notice(notice::failure("This novel", &error));
                self.sync_focus(&ui);
                return;
            }
        }
        self.sync_focus(&ui);
        data.set_title(item.title.as_str().into());
        data.set_notice(notice::loading());
        self.set_images(
            ImageSource::new(&provider, &item.cover),
            ImageSource::new(&provider, &item.banner),
        );

        self.ctx.spawn(
            async move { Entry::load(&app, &profile, provider, item, view).await },
            move |result| {
                let Some(this) = weak.upgrade() else { return };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<NovelsData>();

                match result {
                    Err(error) => {
                        data.set_notice(reading::failure("This novel", &error));
                        this.sync_focus(&ui);
                    }
                    Ok(entry) => {
                        let novel = &entry.novel;

                        data.set_notice(crate::Notice::default());
                        data.set_title(novel.title.as_str().into());
                        data.set_facts(text::facts([
                            novel.author.clone(),
                            novel.status.clone(),
                            novel.genres.join(", "),
                        ]));
                        data.set_groups(model(
                            entry
                                .categories
                                .groups
                                .iter()
                                .map(|group| SharedString::from(group.title.as_str()))
                                .collect(),
                        ));
                        this.ctx.bind_privacy(&ui, entry.media.clone());
                        this.entry.replace(Some(entry));
                        this.show_category();
                        this.restore_scroll();
                    }
                }
            },
        );
    }

    pub(super) fn choose(&self, index: i32) {
        if let Some(entry) = self.entry.borrow_mut().as_mut()
            && let Some(category) = entry.novel.categories.get(index as usize)
        {
            if let Err(error) =
                self.profile
                    .remember_novel_category(&entry.provider, &entry.novel.id, &category.id)
            {
                self.ctx.toast(&crate::text::explain(&error));
            }

            entry.view = ChapterView {
                category: Some(category.id.clone()),
                ..Default::default()
            };
        }
        self.show_category();
    }

    pub(super) fn choose_group(&self, group: i32) {
        let index = usize::try_from(group)
            .ok()
            .and_then(|group| self.entry.borrow().as_ref()?.resume_in_group(group));

        if let Some(index) = index {
            self.choose(index as i32);
        }
    }

    pub(super) fn choose_part(&self, part: i32) {
        let index = self.entry.borrow().as_ref().and_then(|entry| {
            let root = entry.categories.root(entry.category()?);

            entry.categories.parts(root).nth(part as usize)
        });

        if let Some(index) = index {
            self.choose(index as i32);
        }
    }

    pub(super) fn request_sections(&self) {
        let state = self.entry.borrow();
        let Some(entry) = state.as_ref() else { return };
        let group = entry.categories.active_group(entry.category());

        for &root in entry.categories.visible_roots(group) {
            let category = &entry.novel.categories[root];
            let source = entry.image(&self.metadata.borrow(), Some(root), Kind::Cover);

            if category.cover.is_empty() {
                self.fetch_metadata(category.anilist_id, &category.cover, &category.banner);
            }
            self.request_image(source, Kind::Cover);
        }
    }

    pub(super) fn paint_sections(
        &self,
        data: &NovelsData<'_>,
        source: &ImageSource,
        image: &slint::Image,
    ) {
        let state = self.entry.borrow();
        let Some(entry) = state.as_ref() else { return };
        let art = self.metadata.borrow();
        let sections = data.get_categories();

        for (index, mut section) in sections.iter().enumerate() {
            if &entry.image(&art, Some(section.index as usize), Kind::Cover) == source {
                section.cover = image.clone();
                sections.set_row_data(index, section);
            }
        }
    }

    fn show_category(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        {
            let state = self.entry.borrow();
            let Some(entry) = state.as_ref() else { return };

            self.remember(entry);

            let novel = &entry.novel;
            let selected = entry.category();

            let group = entry.categories.active_group(selected);
            let roots = entry.categories.visible_roots(group);

            let synopsis = entry
                .lineage(selected)
                .map(|category| category.description.as_str())
                .find(|description| !description.is_empty())
                .unwrap_or(&novel.synopsis);

            data.set_group(group.unwrap_or(0) as i32);
            data.set_category_labels(model(
                roots
                    .iter()
                    .map(|&index| SharedString::from(novel.categories[index].title.as_str()))
                    .collect(),
            ));
            data.set_categories(model(entry.sections(self, group)));
            if let Some(index) = selected {
                let root = entry.categories.root(index);
                let mut parts = Vec::new();

                for (i, section) in entry.categories.parts(root).enumerate() {
                    if section == index {
                        data.set_part(i as i32);
                    }
                    parts.push(SharedString::from(if i == 0 {
                        "All"
                    } else {
                        &novel.categories[section].title
                    }));
                }
                data.set_parts(model(parts));
                data.set_category(roots.binary_search(&root).unwrap_or_default() as i32);
            } else {
                data.set_parts(Default::default());
                data.set_part(0);
                data.set_category(0);
            }

            for category in entry.lineage(selected) {
                self.fetch_metadata(category.anilist_id, &category.cover, &category.banner);
            }
            self.fetch_metadata(novel.anilist_id, &novel.cover, &novel.banner);
            data.set_description(reading::story(synopsis));

            let mut read = 0;
            let mut total = 0;

            for (_, chapter) in entry.group() {
                total += 1;
                read += i32::from(chapter.complete == Some(true));
            }

            data.set_read_count(read);
            data.set_available_count(total);
            data.set_read_label(
                entry
                    .resume()
                    .map(|index| {
                        let chapter = &entry.chapters[index];

                        if read == total {
                            "Read again".to_owned()
                        } else {
                            chapter_action(&chapter.number, read > 0 || chapter.complete.is_some())
                        }
                    })
                    .unwrap_or_default()
                    .into(),
            );

            let (cover, banner) = entry.images(self);

            self.set_images(cover, banner);
        }

        self.render_table();
    }

    fn fetch_metadata(&self, id: Option<u32>, cover: &str, banner: &str) {
        let Some(id) = id else { return };

        if self.ctx.offline.get()
            || (!cover.is_empty() && !banner.is_empty())
            || !self.requested.borrow_mut().insert(id)
        {
            return;
        }

        let weak = self.me.clone();
        let profile = self.profile.clone();

        self.ctx.spawn(
            async move { profile.manga_title(akaru_app::AniListId::new(id)).await },
            move |result| {
                if let Some(this) = weak.upgrade()
                    && let Ok(title) = result
                {
                    this.metadata.borrow_mut().insert(id, title);
                    if let Some(entry) = this.entry.borrow().as_ref() {
                        let (cover, banner) = entry.images(&this);

                        this.set_images(cover, banner);
                        if let Some(ui) = this.ctx.ui.upgrade() {
                            let data = ui.global::<NovelsData>();
                            let group = entry.categories.active_group(entry.category());

                            data.set_categories(model(entry.sections(&this, group)));
                            if data.get_picker_open() {
                                this.request_sections();
                            }
                        }
                    }
                }
            },
        );
    }

    pub(super) fn filter(&self, query: String, unread: bool) {
        if let Some(entry) = self.entry.borrow_mut().as_mut() {
            entry.view.query = query;
            entry.view.unread = unread;
            entry.view.page = 0;
        }
        self.render_table();
    }

    pub(super) fn paginate(&self, page: i32) {
        if let Some(entry) = self.entry.borrow_mut().as_mut() {
            entry.view.page = page.max(0) as usize;
        }
        self.render_table();
    }

    fn render_table(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let mut state = self.entry.borrow_mut();

        let Some(entry) = state.as_mut() else { return };
        let indices = entry.filtered();
        let pages = indices.len().div_ceil(PAGE_SIZE);

        let page = entry.view.page.min(pages.saturating_sub(1));
        let mut rows = Vec::new();
        let mut states = Vec::new();

        entry.view.page = page;
        for &index in indices.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE) {
            let chapter = &entry.chapters[index];
            let transfer = self.downloads.reading(&chapter.book.key);

            states.push(SharedString::from(match chapter.complete {
                Some(true) => "Read",
                Some(false) => "In progress",
                None => "Unread",
            }));
            rows.push(MangaChapterRow {
                index: index as i32,
                name: chapter.book.title.as_str().into(),
                number: chapter.number.as_str().into(),
                read: chapter.complete == Some(true),
                transfer,
                ..Default::default()
            });
        }

        data.set_page(page as i32);
        data.set_pages(pages as i32);
        data.set_total(indices.len() as i32);
        data.set_filter(entry.view.query.as_str().into());
        data.set_unread(entry.view.unread);
        data.set_states(model(states));
        data.set_chapters(ModelRc::new(slint::VecModel::from(rows)));
        self.sync_focus(&ui);
    }

    pub(super) fn read(&self, index: i32, download: bool) {
        let continuing = index < 0;
        let state = self.entry.borrow();
        let Some(entry) = state.as_ref() else { return };
        let Some(index) = usize::try_from(index).ok().or_else(|| entry.resume()) else {
            return;
        };

        let Some(chapter) = entry.chapters.get(index) else {
            return;
        };
        let item = chapter.book.clone();

        if download {
            if let Err(error) = self.profile.remember_book_work(&item.key, &entry.media) {
                self.ctx.toast(&crate::text::explain(&error));
                return;
            }
            super::super::books::download(&self.ctx, &self.downloads, item);
        } else {
            let part = continuing
                .then(|| entry.categories.index(chapter.category.as_deref()))
                .flatten()
                .filter(|&part| Some(part) != entry.category());

            drop(state);
            if let Some(part) = part {
                self.choose(part as i32);
            }
            if let Some(entry) = self.entry.borrow().as_ref() {
                self.open_chapter(entry, index);
            }
        }
    }

    pub(super) fn show_title(&self, title: MangaTitle) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        self.names
            .borrow_mut()
            .extend(names(&title.title, &title.aliases));
        self.offer_reading(&data);
        data.set_title(title.title.into());
        data.set_score_text(
            title
                .details
                .score
                .map(text::score_text)
                .unwrap_or_default()
                .into(),
        );
        data.set_facts(text::facts([
            title.details.release.unwrap_or_default(),
            title.details.genres.join(", "),
        ]));
        data.set_description(reading::story(&title.description));
        self.set_images(
            ImageSource::new("", &title.cover),
            ImageSource::new("", &title.banner),
        );
    }
}
