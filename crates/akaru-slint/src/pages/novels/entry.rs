use std::collections::BTreeMap;

use akaru_app::{
    App, BookItem, MangaTitle, NovelCategory, NovelDetails, NovelKind, NovelSearchResult,
    PresenceMedia, ReadingError, ReadingProfile, novel_chapter_item,
};
use slint::{ComponentHandle, ModelRc, SharedString};

use super::{ImageSource, NovelsController, model};
use crate::{
    MangaChapterRow, NovelsData,
    artwork::Kind,
    pages::books::reading_page,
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
            });
        }

        if !novel.categories.is_empty()
            && !novel
                .categories
                .iter()
                .any(|c| Some(&c.id) == view.category.as_ref())
        {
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

            view.category = resume
                .and_then(|chapter| chapter.category.clone())
                .or_else(|| novel.categories.first().map(|category| category.id.clone()));
        }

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
            chapters,
            view,
        })
    }

    fn reading(&self, chapter: &Chapter, art: &BTreeMap<u32, MangaTitle>) -> ReadingContext {
        let find =
            |id: Option<&str>| id.and_then(|id| self.novel.categories.iter().find(|c| c.id == id));
        let category = find(chapter.category.as_deref());
        let parent = category.and_then(|category| find(category.parent.as_deref()));

        let lineage = [category, parent];
        let groups = lineage.iter().rev().flatten();

        let part = groups
            .map(|category| category.title.trim())
            .filter(|title| !title.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let sources = lineage
            .iter()
            .flatten()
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
            .find(|cover| cover.starts_with("https://"));
        let anilist = lineage
            .iter()
            .flatten()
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

    fn category(&self) -> Option<(usize, &NovelCategory)> {
        self.novel
            .categories
            .iter()
            .enumerate()
            .find(|(_, category)| Some(&category.id) == self.view.category.as_ref())
    }

    fn group(&self) -> impl DoubleEndedIterator<Item = (usize, &Chapter)> {
        self.chapters.iter().enumerate().filter(|(_, chapter)| {
            self.novel.categories.is_empty() || chapter.category == self.view.category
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

    fn images(&self, controller: &NovelsController) -> (ImageSource, ImageSource) {
        let art = controller.metadata.borrow();
        let image = |source: &str, id: Option<u32>, kind| {
            if !source.is_empty() {
                return source.to_owned();
            }
            id.and_then(|id| art.get(&id))
                .map(|title| match kind {
                    Kind::Banner => title.banner.clone(),
                    _ => title.cover.clone(),
                })
                .unwrap_or_default()
        };
        let resolve = |kind| {
            let field = |cover: &str, banner: &str, id| {
                image(if kind == Kind::Banner { banner } else { cover }, id, kind)
            };
            let selected = self
                .category()
                .map(|(_, c)| field(&c.cover, &c.banner, c.anilist_id))
                .unwrap_or_default();

            let url = if selected.is_empty() {
                field(&self.novel.cover, &self.novel.banner, self.novel.anilist_id)
            } else {
                selected
            };

            ImageSource::new(&self.provider, &url)
        };

        (resolve(Kind::Cover), resolve(Kind::Banner))
    }

    pub(super) fn view(&self) -> ChapterView {
        self.view.clone()
    }
}

impl NovelsController {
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
                data.set_message(error.to_string().into());
                return;
            }
        }
        self.sync_focus(&ui);
        data.set_title(item.title.as_str().into());
        data.set_message("Loading chapters…".into());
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
                    Err(error) => data.set_message(error.to_string().into()),
                    Ok(entry) => {
                        let novel = &entry.novel;
                        let byline = [&novel.author, &novel.status]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .join("   ·   ");

                        data.set_message("".into());
                        data.set_title(novel.title.as_str().into());
                        data.set_byline(byline.into());
                        data.set_genres(novel.genres.join("   ·   ").into());
                        data.set_categories(model(
                            novel
                                .categories
                                .iter()
                                .map(|c| SharedString::from(c.title.as_str()))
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
            entry.view = ChapterView {
                category: Some(category.id.clone()),
                ..Default::default()
            };
        }
        self.show_category();
    }

    fn show_category(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        {
            let state = self.entry.borrow();
            let Some(entry) = state.as_ref() else { return };
            let novel = &entry.novel;
            let mut synopsis = novel.synopsis.as_str();

            if let Some((index, category)) = entry.category() {
                data.set_category(index as i32);
                synopsis = fallback(&category.description, synopsis);
                self.fetch_metadata(category.anilist_id, &category.cover, &category.banner);
            }

            self.fetch_metadata(novel.anilist_id, &novel.cover, &novel.banner);
            data.set_description(text::strip_markup(synopsis).into());
            data.set_read_label(
                if entry.resume().is_none() {
                    ""
                } else if entry.group().any(|(_, chapter)| chapter.complete.is_some()) {
                    "Continue reading"
                } else {
                    "Start reading"
                }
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
            let saved = self.ctx.app.saved_book(&chapter.book.key).is_some();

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
                saved,
                selectable: !saved,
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
                self.ctx.toast(&error.to_string());
                return;
            }
            super::super::books::download(&self.ctx, item);
        } else {
            let art = self.metadata.borrow();
            let order = entry
                .chapters
                .iter()
                .map(|chapter| (chapter.book.clone(), entry.reading(chapter, &art)))
                .collect();
            let reading = entry.reading(chapter, &art);

            drop(art);
            super::super::read_aloud::set_chapters(&self.ctx, order);
            self.ctx.open(reading_page(item, reading));
        }
    }

    pub(super) fn show_title(&self, title: MangaTitle) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();

        data.set_title(title.title.into());
        data.set_byline(title.details.release.unwrap_or_default().into());
        data.set_description(text::strip_markup(&title.description).into());
        data.set_genres(title.details.genres.join("   ·   ").into());
        self.set_images(
            ImageSource::new("", &title.cover),
            ImageSource::new("", &title.banner),
        );
    }
}
