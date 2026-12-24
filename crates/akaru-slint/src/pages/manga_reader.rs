mod paging;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListId, Country, MangaChapter, MangaDirection, MangaFit, MangaMode, MangaPage,
    MangaReaderSettings, MangaSource, Preloading, PresenceMedia, ReadingError, ReadingProfile,
};
use akaru_focus::Focus;
use futures_util::{StreamExt, stream};
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel, platform::Key,
};
use tokio::sync::mpsc;

use self::paging::{Layout, Paging, StripView, Surroundings};
use crate::{
    AppWindow, Ids, MangaImage, MangaReaderData,
    focus::{self, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, manga::chapter_label},
    presence::{NowReading, ReadingContext, ReadingKind, unix_now},
    resting::when_memory_is_short,
};

const PAGE_RATIO: f32 = 0.69;
const ORIGIN_PATIENCE: Duration = Duration::from_secs(2);
const PAGES_KEPT: usize = 10;
const PAGES_KEPT_WHEN_SHORT: usize = 2;
const PRESENCE_REFRESH: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderRequest {
    pub title: String,
    pub cover: Option<String>,
    pub target: Option<(AniListId, Option<u32>)>,
    pub chapters: Arc<[MangaChapter]>,
    pub index: usize,
    pub resume: bool,
}

enum Write {
    Position {
        index: usize,
        page: u32,
        complete: bool,
    },
    Settings(MangaReaderSettings),
}

pub struct MangaReader {
    ctx: Rc<Context>,
    profile: ReadingProfile,
    request: ReaderRequest,
    reading: ReadingContext,
    started_at: i64,
    presence_timer: slint::Timer,
    short_of_memory: Cell<bool>,
    focus: RefCell<PageFocus>,
    load: RefCell<Option<tokio::task::AbortHandle>>,
    next: RefCell<Option<tokio::task::AbortHandle>>,
    index: Cell<usize>,
    page: Cell<usize>,
    start: Cell<usize>,
    layout: Cell<Layout>,
    surroundings: Cell<Surroundings>,
    chapter_pages: RefCell<Vec<MangaPage>>,
    page_images: RefCell<HashMap<usize, MangaImage>>,
    ratios: RefCell<HashMap<usize, f32>>,
    pending: RefCell<HashMap<usize, tokio::task::AbortHandle>>,
    complete: Cell<bool>,
    settings: Cell<MangaReaderSettings>,
    generation: Cell<u64>,
    writes: RefCell<Option<mpsc::UnboundedSender<Write>>>,
    me: std::rc::Weak<Self>,
}

impl MangaReader {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        request: ReaderRequest,
    ) -> Result<Rc<Self>, ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let settings = ctx.app.manga_reader_settings()?;
        let (writes, mut events) = mpsc::unbounded_channel();
        let writer = profile.clone();
        let app = ctx.app.clone();
        let chapter_list = request.chapters.clone();
        let target = request.target;

        let mut media = match target {
            Some((id, _)) => PresenceMedia::manga(id.get(), profile.manga_match(id)?.as_ref()),
            None => PresenceMedia::default(),
        };
        let mut anilist = target.map(|(id, _)| id.get());

        if let Some(MangaChapter {
            source: MangaSource::Book(book),
            ..
        }) = request.chapters.get(request.index)
        {
            media.include(profile.book_presence(book)?);
            anilist = book
                .target
                .or(profile.book_target(&book.key)?)
                .map(|target| target.id.get());
        }

        for chapter in request.chapters.iter() {
            if let MangaSource::Local(path) = &chapter.source {
                media.add_local_book(path);
            }
        }

        let reading = ReadingContext {
            media,
            kind: ReadingKind::Manga,
            work: Some(request.title.clone()),
            artwork: request.cover.clone(),
            anilist,
            part: None,
        };
        let size = ui.window().size();

        let surroundings = Surroundings {
            tracked: reading.anilist.is_some(),
            fits_two: paging::fits_two(size.width as f32, size.height as f32),
            ..Surroundings::default()
        };
        let weak_ui = ctx.ui.clone();

        ctx.track_reporter(ctx.runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                let profile = writer.clone();
                let chapters = chapter_list.clone();

                let result = match event {
                    Write::Position {
                        index,
                        page,
                        complete,
                    } => tokio::task::spawn_blocking(move || {
                        profile.save_manga_position(&chapters[index], page, complete, target)
                    })
                    .await
                    .map_err(ReadingError::from)
                    .and_then(|result| result),
                    Write::Settings(settings) => {
                        app.set_manga_reader_settings(profile.profile_id().clone(), settings)
                            .await
                    }
                };

                if let Err(error) = result {
                    let text = crate::text::explain(&error);

                    let _notice = weak_ui.upgrade_in_event_loop(move |ui| {
                        if ui.get_page() == crate::PageKind::MangaReader {
                            ui.global::<MangaReaderData>().set_status(text.into());
                        }
                    });
                }
            }
        }));

        let reader = Rc::new_cyclic(|me| Self {
            ctx: ctx.clone(),
            profile,
            focus: RefCell::new(PageFocus::bare(focus::section(
                ui.global::<Ids>().get_reader(),
            ))),
            index: Cell::new(request.index),
            request,
            reading,
            started_at: unix_now(),
            presence_timer: slint::Timer::default(),
            short_of_memory: Cell::default(),
            page: Cell::default(),
            start: Cell::default(),
            layout: Cell::new(surroundings.layout(settings.mode)),
            surroundings: Cell::new(surroundings),
            load: RefCell::default(),
            next: RefCell::default(),
            chapter_pages: RefCell::default(),
            page_images: RefCell::default(),
            ratios: RefCell::default(),
            pending: RefCell::default(),
            complete: Cell::default(),
            settings: Cell::new(settings),
            generation: Cell::default(),
            writes: RefCell::new(Some(writes)),
            me: me.clone(),
        });
        let data = ui.global::<MangaReaderData>();

        data.set_title(reader.request.title.as_str().into());
        data.set_chrome(true);
        data.set_menu(0);
        data.set_preview(-1);
        data.set_controls(false);
        reader.show_settings(&data);
        reader.connect(&data);
        reader.load_chapter(reader.request.index, reader.request.resume);

        reader.watch_presence();
        reader.watch_memory();

        Ok(reader)
    }

    fn watch_memory(&self) {
        when_memory_is_short(self.ctx.app.device(), self.me.clone(), |reader| {
            reader.short_of_memory.set(true);

            if let Some(ui) = reader.ctx.ui.upgrade() {
                reader.render(&ui.global::<MangaReaderData>());
            }
        });
    }

    fn watch_presence(&self) {
        if self.ctx.app.device().is_handheld() {
            return;
        }

        let weak = self.me.clone();

        self.presence_timer
            .start(slint::TimerMode::Repeated, PRESENCE_REFRESH, move || {
                if let Some(reader) = weak.upgrade() {
                    reader.share_presence();
                }
            });
    }

    fn connect(&self, data: &MangaReaderData<'_>) {
        let weak = self.me.clone();

        data.on_close(move || {
            if let Some(reader) = weak.upgrade() {
                reader.ctx.back_or(Page::Manga);
            }
        });

        let weak = self.me.clone();

        data.on_turn(move |delta| {
            if let Some(reader) = weak.upgrade() {
                reader.turn(delta);
            }
        });

        let weak = self.me.clone();

        data.on_change_chapter(move |delta| {
            if let Some(reader) = weak.upgrade() {
                reader.change_chapter(delta);
            }
        });

        let weak = self.me.clone();

        data.on_seek(move |page| {
            if let Some(reader) = weak.upgrade() {
                reader.seek(page.max(0) as usize, true);
            }
        });

        let weak = self.me.clone();

        data.on_scrolled(move |top, width, gap, height, at_end| {
            let Some(reader) = weak.upgrade() else { return };
            let Some(ui) = reader.ctx.ui.upgrade() else {
                return;
            };
            let pages = ui.global::<MangaReaderData>().get_pages();
            let view = StripView {
                top,
                width,
                gap,
                height,
                at_end,
            };

            if let Some(page) = paging::strip_page(&pages, view) {
                reader.seek(page, false);
            }
        });

        let weak = self.me.clone();

        data.on_step(move |direction, top, width, gap, height, at_end| {
            if let Some(reader) = weak.upgrade() {
                reader.step(
                    direction,
                    StripView {
                        top,
                        width,
                        gap,
                        height,
                        at_end,
                    },
                );
            }
        });

        let weak = self.me.clone();

        data.on_reshaped(move |width, height| {
            if let Some(reader) = weak.upgrade()
                && width > 0.0
                && height > 0.0
            {
                reader.notice(Surroundings {
                    fits_two: paging::fits_two(width, height),
                    ..reader.surroundings.get()
                });
            }
        });

        let weak = self.me.clone();

        data.on_command(move |command| {
            if let Some(reader) = weak.upgrade() {
                reader.command(command.as_str());
            }
        });
    }

    fn load_chapter(&self, index: usize, resume: bool) {
        let Some(chapter) = self.request.chapters.get(index).cloned() else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaReaderData>();
        let generation = self.generation.get().wrapping_add(1);

        if let Some(task) = self.load.borrow_mut().take() {
            task.abort();
        }

        if let Some(task) = self.next.borrow_mut().take() {
            task.abort();
        }

        self.ctx.presence.show_reading(None);
        self.generation.set(generation);
        self.index.set(index);
        self.page.set(0);
        self.start.set(0);
        self.complete.set(false);
        self.chapter_pages.borrow_mut().clear();
        self.page_images.borrow_mut().clear();
        self.ratios.borrow_mut().clear();
        self.cancel_pages();
        data.set_adjustment(0.0);
        data.set_chapter(chapter_label(&chapter).into());
        data.set_chapter_number(chapter_number(&chapter).into());
        data.set_provider(chapter_provider(&chapter).into());
        data.set_chapter_index(index as i32);
        data.set_problem("".into());
        data.set_status("Loading chapter…".into());
        data.set_has_previous(index > 0);
        data.set_has_next(index + 1 < self.request.chapters.len());
        self.render(&data);

        let app = self.ctx.app.clone();
        let profile = self.profile.clone();
        let weak = self.me.clone();
        let unplaced = self
            .reading
            .anilist
            .filter(|_| self.surroundings.get().origin.is_none())
            .map(AniListId::new);

        let task = self.ctx.spawn(
            async move {
                let (pages, origin) = tokio::join!(
                    app.manga_pages(chapter.source.clone()),
                    origin(&profile, unplaced)
                );
                let position = resume
                    .then(|| profile.manga_position(&chapter).ok().flatten())
                    .flatten();

                (pages, position, origin)
            },
            move |(pages, position, origin)| {
                let Some(reader) = weak
                    .upgrade()
                    .filter(|reader| reader.generation.get() == generation)
                else {
                    return;
                };
                let Some(ui) = reader.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<MangaReaderData>();

                match pages {
                    Ok(pages) => {
                        let last = pages.len().saturating_sub(1);
                        let page = position
                            .filter(|position| !position.complete)
                            .map_or(0, |position| (position.page as usize).min(last));

                        reader.page.set(page);
                        *reader.chapter_pages.borrow_mut() = pages;
                        reader.start.set(reader.paged(|paging| paging.start(page)));

                        if origin.is_some() {
                            reader.notice(Surroundings {
                                origin,
                                ..reader.surroundings.get()
                            });
                        }

                        data.set_status("".into());
                        reader.render(&data);
                        reader.share_presence();
                        jump(&data);
                        reader.prefetch();
                        reader.prefetch_next();
                    }
                    Err(error) => {
                        data.set_status("".into());
                        data.set_problem(crate::text::explain(&error).into());
                    }
                }
            },
        );

        *self.load.borrow_mut() = Some(task);
    }

    fn pages_ahead(&self) -> Range<usize> {
        if self.short_of_memory.get() {
            return 1..2;
        }

        match self.ctx.app.device().condition().preloading() {
            Preloading::Freely => 3..7,
            Preloading::Nothing | Preloading::NextOnly => 1..3,
        }
    }

    fn prefetch_next(&self) {
        if self.ctx.app.device().condition().preloading() == Preloading::Nothing {
            return;
        }

        let Some(next) = self.request.chapters.get(self.index.get() + 1) else {
            return;
        };
        let app = self.ctx.app.clone();
        let source = next.source.clone();

        let task = self.ctx.runtime.spawn(async move {
            if let Ok(pages) = app.manga_pages(source).await {
                stream::iter(pages.into_iter().take(2))
                    .for_each_concurrent(2, |page| async {
                        let _image = app.manga_image(page).await;
                    })
                    .await;
            }
        });

        *self.next.borrow_mut() = Some(task.abort_handle());
    }

    fn cancel_pages(&self) {
        for (_, task) in self.pending.borrow_mut().drain() {
            task.abort();
        }
    }

    fn prefetch(&self) {
        let page = self.page.get();
        let generation = self.generation.get();
        let total = self.chapter_pages.borrow().len();
        let ahead = self.pages_ahead();

        let first = page.saturating_sub(ahead.start);
        let last = total.min(page + ahead.end);

        self.pending.borrow_mut().retain(|index, task| {
            let keep = (first..last).contains(index);

            if !keep {
                task.abort();
            }
            keep
        });

        let mut order: Vec<_> = (first..last).collect();

        order.sort_by_key(|index| (index.abs_diff(page), *index));

        for index in order {
            if self
                .page_images
                .borrow()
                .get(&index)
                .is_some_and(|image| image.loaded)
                || self.pending.borrow().contains_key(&index)
            {
                continue;
            }

            let app = self.ctx.app.clone();
            let source = self.chapter_pages.borrow()[index].clone();
            let weak = self.me.clone();

            let task = self.ctx.spawn(
                async move {
                    let result = app.manga_image(source).await.map(|image| {
                        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                            image.rgba(),
                            image.width(),
                            image.height(),
                        );
                        let ratio = image.width() as f32 / image.height().max(1) as f32;

                        (buffer, ratio)
                    });
                    (tokio::task::id(), result)
                },
                move |(id, image)| {
                    let Some(reader) = weak
                        .upgrade()
                        .filter(|reader| reader.generation.get() == generation)
                    else {
                        return;
                    };
                    let Some(ui) = reader.ctx.ui.upgrade() else {
                        return;
                    };
                    let data = ui.global::<MangaReaderData>();

                    if reader
                        .pending
                        .borrow()
                        .get(&index)
                        .is_none_or(|task| task.id() != id)
                    {
                        return;
                    }
                    reader.pending.borrow_mut().remove(&index);

                    match image {
                        Ok((buffer, width_ratio)) => {
                            let previous = reader
                                .ratios
                                .borrow_mut()
                                .insert(index, width_ratio)
                                .unwrap_or(PAGE_RATIO);
                            let delta = paging::strip_adjustment(
                                index,
                                reader.page.get(),
                                previous,
                                width_ratio,
                            );

                            reader.page_images.borrow_mut().insert(
                                index,
                                MangaImage {
                                    artwork: Image::from_rgba8(buffer),
                                    width_ratio,
                                    loaded: true,
                                    ..MangaImage::default()
                                },
                            );
                            reader.learn_shape(index);

                            if reader.shows(index) {
                                reader.render(&data);

                                if delta != 0.0 && reader.layout.get() == Layout::Strip {
                                    data.set_adjustment(data.get_adjustment() + delta);
                                    data.set_adjustment_serial(
                                        data.get_adjustment_serial().wrapping_add(1),
                                    );
                                }
                            }
                        }
                        Err(_) => {
                            reader.page_images.borrow_mut().insert(
                                index,
                                MangaImage {
                                    failed: true,
                                    ..blank_page()
                                },
                            );
                            if reader.shows(index) {
                                reader.render(&data);
                            }
                        }
                    }
                },
            );

            self.pending.borrow_mut().insert(index, task);
        }
    }

    fn render(&self, data: &MangaReaderData<'_>) {
        let total = self.chapter_pages.borrow().len();
        let page = self.page.get();
        let start = self.start.get();
        let layout = self.layout.get();
        let (visible, label) =
            self.paged(|paging| (paging.visible(start), paging.label(self.shown_page())));

        let mut images = self.page_images.borrow_mut();

        let kept = if self.short_of_memory.get() {
            PAGES_KEPT_WHEN_SHORT
        } else {
            PAGES_KEPT
        };

        images.retain(|index, _| index.abs_diff(page) <= kept);

        let page_at = |index| images.get(&index).cloned().unwrap_or_else(blank_page);

        data.set_page(page as i32);
        data.set_page_count(total as i32);
        data.set_page_label(label.into());

        if layout != Layout::Strip {
            let mut spread: Vec<_> = visible.map(page_at).collect();

            if self.right_to_left() {
                spread.reverse();
            }

            let current = data.get_spread();

            if !update_pages(&current, &spread) {
                data.set_spread(ModelRc::new(VecModel::from(spread)));
            }
            data.set_strip_length(0.0);
            data.set_pages(ModelRc::default());
            return;
        }
        data.set_spread(ModelRc::default());

        let ratios = self.ratios.borrow();
        let mut offset = 0.0;

        let pages: Vec<_> = visible
            .map(|index| {
                let ratio = ratios.get(&index).copied().unwrap_or(PAGE_RATIO);
                let strip_height = ratio.clamp(0.05, 8.0).recip();
                let page = MangaImage {
                    strip_offset: offset,
                    strip_height,
                    ..page_at(index)
                };

                offset += strip_height;

                page
            })
            .collect();

        data.set_strip_length(offset);

        let current = data.get_pages();

        if !update_pages(&current, &pages) {
            data.set_pages(ModelRc::new(VecModel::from(pages)));
        }
    }

    fn seek(&self, page: usize, moves: bool) {
        let total = self.chapter_pages.borrow().len();

        if total == 0 {
            return;
        }

        let page = page.min(total - 1);

        if self.page.replace(page) == page {
            return;
        }

        self.start.set(self.paged(|paging| paging.start(page)));

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaReaderData>();

        data.set_status("".into());
        self.render(&data);
        self.share_presence();

        if moves {
            jump(&data);
        }

        self.prefetch();
        self.record(self.paged(|paging| paging.end(self.shown_page())) == total);
    }

    fn retry(&self, data: &MangaReaderData<'_>) {
        if self.chapter_pages.borrow().is_empty() {
            self.load_chapter(self.index.get(), true);
            return;
        }

        self.page_images
            .borrow_mut()
            .retain(|_, image| image.loaded);
        self.render(data);
        self.prefetch();
    }

    fn share_presence(&self) {
        let total = self.chapter_pages.borrow().len();

        if total == 0 {
            return;
        }

        let chapter = &self.request.chapters[self.index.get()];
        let name = if chapter.number.is_empty() {
            chapter_label(chapter)
        } else {
            format!("Chapter {}", chapter.number)
        };
        let page = self.paged(|paging| paging.label(self.shown_page()));

        self.ctx.presence.show_reading(Some(NowReading {
            context: &self.reading,
            title: &name,
            section: Some(&format!("Page {page} of {total}")),
            percent: 0,
            started_at: self.started_at,
            narrator: None,
        }));
    }

    fn record(&self, complete: bool) {
        if self.chapter_pages.borrow().is_empty() {
            return;
        }

        let advance = complete && !self.complete.replace(true);

        self.write(Write::Position {
            index: self.index.get(),
            page: self.page.get() as u32,
            complete: advance,
        });
    }

    fn write(&self, write: Write) {
        if let Some(writes) = self.writes.borrow().as_ref() {
            let _sent = writes.send(write);
        }
    }

    fn turn(&self, delta: i32) {
        let total = self.chapter_pages.borrow().len();
        let reversed = self.right_to_left();
        let forward = (delta > 0) != reversed;
        let start = self.shown_page();

        if total == 0 {
            return;
        }

        if forward {
            let following = self.paged(|paging| paging.end(start));

            if following < total {
                self.seek(following, true);
            } else {
                self.finish_chapter();
            }
        } else if start > 0 {
            self.seek(self.paged(|paging| paging.start(start - 1)), true);
        } else if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<MangaReaderData>().set_status(
                if reversed {
                    "This is the first page. The next one is on the left."
                } else {
                    "This is the first page."
                }
                .into(),
            );
        }
    }

    fn step(&self, direction: i32, view: StripView) {
        if self.chapter_pages.borrow().is_empty() {
            return;
        }

        if direction > 0 && view.at_end {
            self.finish_chapter();
        } else if let Some(ui) = self.ctx.ui.upgrade() {
            let pages = ui.global::<MangaReaderData>().get_pages();

            self.scroll(paging::strip_step(&pages, view, direction));
        }
    }

    fn finish_chapter(&self) {
        self.record(true);
        self.change_chapter(1);
    }

    fn paged<T>(&self, read: impl FnOnce(Paging<'_>) -> T) -> T {
        read(Paging {
            layout: self.layout.get(),
            first_alone: self.settings.get().offset,
            total: self.chapter_pages.borrow().len(),
            ratios: &self.ratios.borrow(),
        })
    }

    fn shown_page(&self) -> usize {
        if self.layout.get() == Layout::Strip {
            self.page.get()
        } else {
            self.start.get()
        }
    }

    fn shows(&self, index: usize) -> bool {
        self.layout.get() == Layout::Strip
            || (self.start.get()..self.start.get() + 2).contains(&index)
    }

    fn right_to_left(&self) -> bool {
        self.layout.get() != Layout::Strip
            && self
                .surroundings
                .get()
                .right_to_left(self.settings.get().direction)
    }

    fn learn_shape(&self, index: usize) {
        let total = self.chapter_pages.borrow().len();
        let page = self.page.get();
        let verdict = paging::tall_pages(&self.ratios.borrow(), total);

        if (self.start.get()..=page).contains(&index) {
            self.start.set(self.paged(|paging| paging.start(page)));
        }

        if let Some(tall_pages) = verdict {
            self.notice(Surroundings {
                tall_pages,
                ..self.surroundings.get()
            });
        }
    }

    fn notice(&self, surroundings: Surroundings) {
        if self.surroundings.replace(surroundings) != surroundings
            && let Some(ui) = self.ctx.ui.upgrade()
        {
            self.arrange(&ui.global::<MangaReaderData>());
        }
    }

    fn arrange(&self, data: &MangaReaderData<'_>) {
        let layout = self.surroundings.get().layout(self.settings.get().mode);
        let previous = self.layout.replace(layout);
        let page = self.page.get();

        self.start.set(self.paged(|paging| paging.start(page)));
        self.show_settings(data);
        self.render(data);

        if previous != layout {
            jump(data);
        }
    }

    fn change_chapter(&self, delta: i32) {
        if let Some(index) = self.index.get().checked_add_signed(delta as isize)
            && index < self.request.chapters.len()
        {
            self.load_chapter(index, true);
        }
    }

    fn scroll(&self, delta: f32) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<MangaReaderData>();

            data.set_scroll_delta(delta);
            data.set_scroll_serial(data.get_scroll_serial().wrapping_add(1));
        }
    }

    fn command(&self, command: &str) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<MangaReaderData>();
        let mut settings = self.settings.get();

        match command {
            "[" => self.change_chapter(-1),
            "]" => self.change_chapter(1),
            "u" => self.finish_chapter(),
            "retry" => self.retry(&data),
            "b" => {
                data.set_preview(-1);
                data.set_menu(0);
                data.set_chrome(!data.get_chrome());
            }
            "controls" => data.set_controls(!data.get_controls()),
            "m" => {
                settings.mode = match settings.mode {
                    MangaMode::Auto => MangaMode::Strip,
                    MangaMode::Strip => MangaMode::Single,
                    MangaMode::Single => MangaMode::Double,
                    MangaMode::Double => MangaMode::Auto,
                }
            }
            "d" => {
                settings.direction = if self.surroundings.get().right_to_left(settings.direction) {
                    MangaDirection::LeftToRight
                } else {
                    MangaDirection::RightToLeft
                }
            }
            "f" => {
                settings.fit = match settings.fit {
                    MangaFit::Contain => MangaFit::Larger,
                    MangaFit::Larger => MangaFit::Cover,
                    MangaFit::Cover => MangaFit::TrueSize,
                    MangaFit::TrueSize => MangaFit::Contain,
                }
            }
            "s" => settings.stretch = !settings.stretch,
            "gap" => settings.gap = !settings.gap,
            "gap-shadow" => settings.gap_shadow = !settings.gap_shadow,
            "progress" => settings.progress_bar = !settings.progress_bar,
            "offset" => settings.offset = !settings.offset,
            "defaults" => {
                settings.fit = MangaFit::Contain;
                settings.stretch = false;
            }
            "+" => settings.zoom = (settings.zoom + 10).min(300),
            "-" => settings.zoom = settings.zoom.saturating_sub(10).max(50),
            "0" => settings.zoom = 100,
            choice => match choice.split_once(':') {
                Some(("mode", value)) => {
                    settings.mode = match value {
                        "1" => MangaMode::Strip,
                        "2" => MangaMode::Single,
                        "3" => MangaMode::Double,
                        _ => MangaMode::Auto,
                    }
                }
                Some(("fit", value)) => {
                    settings.fit = match value {
                        "1" => MangaFit::Larger,
                        "2" => MangaFit::Cover,
                        "3" => MangaFit::TrueSize,
                        _ => MangaFit::Contain,
                    }
                }
                Some(("stretch", value)) => settings.stretch = value == "1",
                Some(("direction", value)) => {
                    settings.direction = match value {
                        "1" => MangaDirection::LeftToRight,
                        "2" => MangaDirection::RightToLeft,
                        _ => MangaDirection::Auto,
                    }
                }
                _ => return false,
            },
        }

        let previous = self.settings.replace(settings);

        if previous != settings {
            self.arrange(&data);

            if previous.gap != settings.gap || previous.fit != settings.fit {
                jump(&data);
            }
            self.write(Write::Settings(settings));
        }

        true
    }

    fn show_settings(&self, data: &MangaReaderData<'_>) {
        let settings = self.settings.get();

        data.set_mode(self.layout.get() as i32);
        data.set_chosen_mode(match settings.mode {
            MangaMode::Auto => 0,
            MangaMode::Strip => 1,
            MangaMode::Single => 2,
            MangaMode::Double => 3,
        });
        data.set_chosen_direction(match settings.direction {
            MangaDirection::Auto => 0,
            MangaDirection::LeftToRight => 1,
            MangaDirection::RightToLeft => 2,
        });
        data.set_fit(settings.fit as i32);
        data.set_stretch(settings.stretch);
        data.set_gap(settings.gap);
        data.set_gap_shadow(settings.gap_shadow);
        data.set_offset(settings.offset);
        data.set_progress_bar(settings.progress_bar);
        data.set_rtl(self.right_to_left());
        data.set_zoom(f32::from(settings.zoom) / 100.0);
    }
}

impl Controller for MangaReader {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let character = pressed.character()?;
        let modifiers = pressed.modifiers;

        if modifiers.control || modifiers.meta {
            return matches!(character, '+' | '=' | '-' | '0').then(|| {
                let command = if character == '=' { '+' } else { character };

                self.command(&command.to_string())
            });
        }

        let key = |key| char::from(key) == character;

        if key(Key::Escape) {
            if dismiss_overlay(&ui.global::<MangaReaderData>()) {
                return Some(true);
            }
            self.ctx.back_or(Page::Manga);
        } else if key(Key::LeftArrow) || key(Key::RightArrow) {
            if modifiers.shift && self.layout.get() == Layout::Double {
                self.command("offset");
            } else {
                self.turn(if key(Key::LeftArrow) { -1 } else { 1 });
            }
        } else if key(Key::UpArrow) || key(Key::DownArrow) {
            self.scroll(if key(Key::UpArrow) { -100.0 } else { 100.0 });
        } else {
            return self
                .command(&pressed.text.to_ascii_lowercase())
                .then_some(true);
        }

        Some(true)
    }

    fn leave(&self) {
        self.presence_timer.stop();
        self.ctx.presence.show_reading(None);
        self.cancel_pages();
        self.record(false);
        self.writes.borrow_mut().take();

        if let Some(task) = self.load.borrow_mut().take() {
            task.abort();
        }

        if let Some(task) = self.next.borrow_mut().take() {
            task.abort();
        }
    }
}

fn blank_page() -> MangaImage {
    MangaImage {
        width_ratio: PAGE_RATIO,
        ..MangaImage::default()
    }
}

fn update_pages(current: &ModelRc<MangaImage>, pages: &[MangaImage]) -> bool {
    if current.row_count() != pages.len() {
        return false;
    }

    for (index, page) in pages.iter().enumerate() {
        if current.row_data(index).as_ref() != Some(page) {
            current.set_row_data(index, page.clone());
        }
    }
    true
}

pub(crate) fn dismiss_overlay(data: &MangaReaderData<'_>) -> bool {
    if data.get_preview() >= 0 {
        data.set_preview(-1);
    } else if data.get_menu() != 0 {
        data.set_menu(0);
    } else if data.get_controls() {
        data.set_controls(false);
    } else {
        return false;
    }
    true
}

fn chapter_number(chapter: &MangaChapter) -> String {
    if chapter.number.is_empty() {
        chapter_label(chapter)
    } else {
        chapter.number.clone()
    }
}

fn chapter_provider(chapter: &MangaChapter) -> String {
    match &chapter.source {
        MangaSource::Provider { provider, .. } => provider.clone(),
        MangaSource::Saved(_) => "Downloaded".to_owned(),
        MangaSource::Local(_) | MangaSource::Book(_) => "On this device".to_owned(),
    }
}

fn jump(data: &MangaReaderData<'_>) {
    data.set_adjustment(0.0);
    data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
}

async fn origin(profile: &ReadingProfile, title: Option<AniListId>) -> Option<Country> {
    tokio::time::timeout(ORIGIN_PATIENCE, profile.manga_title(title?))
        .await
        .ok()?
        .ok()?
        .origin
}
