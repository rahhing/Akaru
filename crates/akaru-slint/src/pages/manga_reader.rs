use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use akaru_app::{
    AniListId, MangaChapter, MangaFit, MangaMode, MangaPage, MangaReaderSettings, MangaSource,
    PresenceMedia, ReadingError, ReadingProfile,
};
use akaru_focus::Focus;
use futures_util::{StreamExt, stream};
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel, platform::Key,
};
use tokio::sync::mpsc;

use crate::{
    AppWindow, Ids, MangaImage, MangaReaderData,
    focus::{self, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, manga::chapter_label},
    presence::{NowReading, ReadingContext, ReadingKind, unix_now},
};

const PAGE_RATIO: f32 = 0.69;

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
    focus: RefCell<PageFocus>,
    load: RefCell<Option<tokio::task::AbortHandle>>,
    next: RefCell<Option<tokio::task::AbortHandle>>,
    index: Cell<usize>,
    page: Cell<usize>,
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
            page: Cell::default(),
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

        let weak = reader.me.clone();

        reader.presence_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(5),
            move || {
                if let Some(reader) = weak.upgrade() {
                    reader.share_presence();
                }
            },
        );
        Ok(reader)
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

        data.on_scrolled(move |top, width, gap, viewport, bottom| {
            let Some(reader) = weak.upgrade() else { return };
            let Some(ui) = reader.ctx.ui.upgrade() else {
                return;
            };
            let pages = ui.global::<MangaReaderData>().get_pages();
            if let Some(page) = strip_page(&pages, top, width, gap, viewport, bottom) {
                reader.seek(page, false);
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

        let task = self.ctx.spawn(
            async move {
                let pages = app.manga_pages(chapter.source.clone()).await;
                let position = resume
                    .then(|| profile.manga_position(&chapter).ok().flatten())
                    .flatten();

                (pages, position)
            },
            move |(pages, position)| {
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
                        data.set_status("".into());
                        reader.render(&data);
                        reader.share_presence();
                        data.set_adjustment(0.0);
                        data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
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

    fn prefetch_next(&self) {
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
        let first = page.saturating_sub(3);

        let last = total.min(page + 7);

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
                            let delta =
                                strip_adjustment(index, reader.page.get(), previous, width_ratio);

                            reader.page_images.borrow_mut().insert(
                                index,
                                MangaImage {
                                    artwork: Image::from_rgba8(buffer),
                                    width_ratio,
                                    loaded: true,
                                    ..MangaImage::default()
                                },
                            );
                            if image_affects_view(
                                index,
                                reader.page.get(),
                                reader.chapter_pages.borrow().len(),
                                reader.settings.get(),
                            ) {
                                reader.render(&data);
                                if delta != 0.0 && reader.settings.get().mode == MangaMode::Strip {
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
                            if image_affects_view(
                                index,
                                reader.page.get(),
                                reader.chapter_pages.borrow().len(),
                                reader.settings.get(),
                            ) {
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
        let settings = self.settings.get();

        let mut images = self.page_images.borrow_mut();

        images.retain(|index, _| index.abs_diff(page) <= 10);

        let page_at = |index| images.get(&index).cloned().unwrap_or_else(blank_page);

        data.set_page(page as i32);
        data.set_page_count(total as i32);
        data.set_page_label(page_label(page, total, settings).into());

        if settings.mode != MangaMode::Strip {
            let mut spread: Vec<_> = visible_pages(page, total, settings).map(page_at).collect();

            if settings.rtl {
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

        let pages: Vec<_> = visible_pages(page, total, settings)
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

    fn seek(&self, page: usize, jump: bool) {
        let total = self.chapter_pages.borrow().len();

        if total == 0 {
            return;
        }

        let page = page.min(total - 1);

        if self.page.replace(page) == page {
            return;
        }

        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<MangaReaderData>();

        data.set_status("".into());
        self.render(&data);
        self.share_presence();

        if jump {
            data.set_adjustment(0.0);
            data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
        }

        self.prefetch();
        self.record(spread_end(page, total, self.settings.get()) == total);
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
        let page = page_label(self.page.get(), total, self.settings.get());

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
        let settings = self.settings.get();
        let page = self.page.get();
        let total = self.chapter_pages.borrow().len();
        let delta = if settings.rtl { -delta } else { delta };

        if total == 0 {
            return;
        }

        if delta > 0 {
            let following = spread_end(page, total, settings);

            if following < total {
                self.seek(following, true);
            } else {
                self.record(true);
                self.change_chapter(1);
            }
        } else {
            self.seek(
                spread_start(spread_start(page, settings).saturating_sub(1), settings),
                true,
            );
        }
    }

    fn change_chapter(&self, delta: i32) {
        if let Some(index) = self.index.get().checked_add_signed(delta as isize)
            && index < self.request.chapters.len()
        {
            self.load_chapter(index, true);
        }
    }

    fn scroll(&self, delta: i32) {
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
            "u" => {
                self.record(true);
                self.change_chapter(1);
            }
            "retry" => self.retry(&data),
            "b" => {
                data.set_preview(-1);
                data.set_menu(0);
                data.set_chrome(!data.get_chrome());
            }
            "controls" => data.set_controls(!data.get_controls()),
            "m" => {
                settings.mode = match settings.mode {
                    MangaMode::Strip => MangaMode::Single,
                    MangaMode::Single => MangaMode::Double,
                    MangaMode::Double => MangaMode::Strip,
                }
            }
            "d" => settings.rtl = !settings.rtl,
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
                        "1" => MangaMode::Single,
                        "2" => MangaMode::Double,
                        _ => MangaMode::Strip,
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
                Some(("rtl", value)) => settings.rtl = value == "1",
                _ => return false,
            },
        }

        let previous = self.settings.replace(settings);

        if previous != settings {
            self.show_settings(&data);
            if previous.mode != settings.mode
                || previous.offset != settings.offset
                || previous.rtl != settings.rtl
            {
                self.render(&data);
            }
            if previous.mode != settings.mode
                || previous.gap != settings.gap
                || previous.fit != settings.fit
            {
                data.set_adjustment(0.0);
                data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
            }
            self.write(Write::Settings(settings));
        }

        true
    }

    fn show_settings(&self, data: &MangaReaderData<'_>) {
        let settings = self.settings.get();

        data.set_mode(settings.mode as i32);
        data.set_fit(settings.fit as i32);
        data.set_stretch(settings.stretch);
        data.set_gap(settings.gap);
        data.set_gap_shadow(settings.gap_shadow);
        data.set_offset(settings.offset);
        data.set_progress_bar(settings.progress_bar);
        data.set_rtl(settings.rtl);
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
            if modifiers.shift && self.settings.get().mode == MangaMode::Double {
                self.command("offset");
            } else {
                self.turn(if key(Key::LeftArrow) { -1 } else { 1 });
            }
        } else if key(Key::UpArrow) || key(Key::DownArrow) {
            self.scroll(if key(Key::UpArrow) { -100 } else { 100 });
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

fn page_label(page: usize, total: usize, settings: MangaReaderSettings) -> String {
    if total == 0 {
        return String::new();
    }

    let first = spread_start(page, settings);
    let last = spread_end(page, total, settings)
        .saturating_sub(1)
        .max(first);

    if last > first {
        format!("{}-{}", first + 1, last + 1)
    } else {
        (first + 1).to_string()
    }
}

fn strip_page(
    pages: &impl Model<Data = MangaImage>,
    top: f32,
    width: f32,
    gap: f32,
    viewport: f32,
    bottom: bool,
) -> Option<usize> {
    let mut high = pages.row_count().checked_sub(1)?;

    if bottom {
        return Some(high);
    }

    let mut low = 0;

    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let row = pages.row_data(mid)?;
        let previous = pages.row_data(mid - 1)?;

        let inset = (row.strip_height.min(previous.strip_height) * width * 0.5).min(viewport * 0.2);
        let boundary = row.strip_offset * width + mid as f32 * gap - inset;
        if top >= boundary {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Some(low)
}

fn strip_adjustment(index: usize, current: usize, old: f32, new: f32) -> f32 {
    if index < current {
        new.clamp(0.05, 8.0).recip() - old.clamp(0.05, 8.0).recip()
    } else {
        0.0
    }
}

fn visible_pages(
    page: usize,
    total: usize,
    settings: MangaReaderSettings,
) -> std::ops::Range<usize> {
    if settings.mode == MangaMode::Strip {
        0..total
    } else {
        spread_start(page, settings)..spread_end(page, total, settings)
    }
}

fn image_affects_view(
    index: usize,
    page: usize,
    total: usize,
    settings: MangaReaderSettings,
) -> bool {
    visible_pages(page, total, settings).contains(&index)
}

fn spread_start(page: usize, settings: MangaReaderSettings) -> usize {
    if settings.mode != MangaMode::Double {
        return page;
    }

    let offset = usize::from(settings.offset);

    page.checked_sub(offset)
        .map_or(0, |page| page / 2 * 2 + offset)
}

fn spread_end(page: usize, total: usize, settings: MangaReaderSettings) -> usize {
    let start = spread_start(page, settings);
    let count = if settings.mode == MangaMode::Double && !(settings.offset && start == 0) {
        2
    } else {
        1
    };

    total.min(start + count)
}

#[cfg(test)]
mod tests {
    use akaru_app::{MangaMode, MangaReaderSettings};

    use super::{image_affects_view, page_label, spread_end, spread_start, visible_pages};

    #[test]
    fn mixed_height_strip_has_one_reversible_boundary_per_page() {
        let pages = slint::VecModel::from(
            [(0., 7.), (7., 0.8), (7.8, 7.)]
                .map(|(strip_offset, strip_height)| crate::MangaImage {
                    strip_offset,
                    strip_height,
                    ..Default::default()
                })
                .to_vec(),
        );
        let at = |y| super::strip_page(&pages, y, 100., 0., 514., false).unwrap();

        assert_eq!(
            [659., 660., 700., 739., 740., 700., 659.].map(at),
            [0, 1, 1, 1, 2, 1, 0]
        );
        assert_eq!(
            super::strip_page(&pages, 750., 100., 10., 514., false),
            Some(1)
        );
        assert_eq!(
            super::strip_page(&pages, 1400., 200., 0., 514., false),
            Some(1)
        );
        assert_eq!(
            super::strip_page(&pages, 600., 100., 0., 514., true),
            Some(2)
        );
    }

    #[test]
    fn loaded_images_before_the_anchor_shift_it_by_their_height_difference() {
        assert_eq!(super::strip_adjustment(1, 2, 1.0, 0.5), 1.0);
        assert_eq!(super::strip_adjustment(1, 2, 0.5, 1.0), -1.0);
        assert_eq!(super::strip_adjustment(2, 2, 1.0, 0.5), 0.0);
        assert_eq!(super::strip_adjustment(3, 2, 1.0, 0.5), 0.0);
    }

    #[test]
    fn paged_reader_only_renders_the_visible_spread_even_in_long_chapters() {
        let mut settings = MangaReaderSettings::default();

        assert_eq!(visible_pages(50, 10_000, settings), 0..10_000);

        settings.mode = MangaMode::Single;

        assert_eq!(visible_pages(50, 10_000, settings), 50..51);
        assert!(!image_affects_view(51, 50, 10_000, settings));

        settings.mode = MangaMode::Double;
        settings.rtl = true;

        assert_eq!(visible_pages(51, 10_000, settings), 50..52);
        assert!(image_affects_view(50, 51, 10_000, settings));
        assert!(!image_affects_view(52, 51, 10_000, settings));

        settings.offset = true;

        assert_eq!(visible_pages(51, 10_000, settings), 51..53);
        assert_eq!(visible_pages(9999, 10_000, settings), 9999..10_000);
        assert_eq!(visible_pages(0, 0, settings), 0..0);
    }

    #[test]
    fn double_page_offset_keeps_the_first_page_and_last_partial_spread() {
        let settings = MangaReaderSettings {
            mode: MangaMode::Double,
            offset: true,
            ..MangaReaderSettings::default()
        };

        assert_eq!(spread_end(0, 6, settings), 1);
        assert_eq!(spread_start(2, settings), 1);
        assert_eq!(spread_end(2, 6, settings), 3);
        assert_eq!(spread_end(5, 6, settings), 6);
    }

    #[test]
    fn page_badges_name_both_pages_of_a_spread() {
        let double = MangaReaderSettings {
            mode: MangaMode::Double,
            ..MangaReaderSettings::default()
        };
        let strip = MangaReaderSettings::default();

        assert_eq!(page_label(2, 30, double), "3-4");
        assert_eq!(page_label(3, 30, double), "3-4");
        assert_eq!(page_label(29, 29, double), "29");
        assert_eq!(page_label(4, 30, strip), "5");
        assert_eq!(page_label(0, 0, strip), "");
    }
}
