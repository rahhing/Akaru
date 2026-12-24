use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
};

use akaru_app::{
    Book, BookBlock, BookBlockKind, BookFormat, BookItem, BookMode, BookPosition, BookSettings,
    BookTheme, ReadingError,
};
use akaru_focus::Focus;
use slint::{
    Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, StyledText,
    VecModel, platform::Key,
};
use tokio::sync::mpsc;

use crate::{
    AppWindow, BookParagraphData, BookReaderData, Ids,
    focus::{self, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller, read_aloud},
    presence::{NowReading, ReadingContext, unix_now},
};

const PRESENCE_REFRESH: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRequest {
    pub item: BookItem,
    pub reading: ReadingContext,
}

enum Write {
    Position(BookPosition, bool),
    Settings(BookSettings),
}

#[derive(Default)]
struct ProgressIndex {
    starts: Vec<usize>,
    toc: Vec<usize>,
    ordered: bool,
}

impl ProgressIndex {
    fn new(book: &Book) -> Self {
        let mut starts = Vec::with_capacity(book.spine.len() + 1);
        let mut total = 0;

        for section in &book.spine {
            starts.push(total);
            total += section.blocks.len();
        }
        starts.push(total);

        let mut index = Self {
            starts,
            ..Self::default()
        };

        index.toc = book
            .toc
            .iter()
            .map(|item| index.offset(item.position))
            .collect();
        index.ordered = index.toc.is_sorted();
        index
    }

    fn offset(&self, position: BookPosition) -> usize {
        if self.starts.len() < 2 {
            return 0;
        }

        let section = (position.spine as usize).min(self.starts.len() - 2);
        let start = self.starts[section];

        let count = self.starts[section + 1] - start;
        start + (position.block as usize).min(count.saturating_sub(1))
    }

    fn progress(&self, position: BookPosition) -> (i32, i32) {
        let offset = self.offset(position);
        let total = self.starts.last().copied().unwrap_or_default();
        let toc = if self.ordered {
            self.toc
                .partition_point(|entry| *entry <= offset)
                .saturating_sub(1)
        } else {
            self.toc
                .iter()
                .rposition(|entry| *entry <= offset)
                .unwrap_or_default()
        };
        ((offset * 100 / total.max(1)) as i32, toc as i32)
    }
}

pub struct BookReader {
    ctx: Rc<Context>,
    item: BookItem,
    focus: RefCell<PageFocus>,
    book: RefCell<Option<Arc<Book>>>,
    progress: RefCell<ProgressIndex>,
    images: RefCell<BTreeMap<String, Image>>,
    position: Cell<BookPosition>,
    settings: Cell<BookSettings>,
    load: RefCell<Option<tokio::task::AbortHandle>>,
    jump_timer: slint::Timer,
    writes: mpsc::UnboundedSender<Write>,
    reading: ReadingContext,
    started_at: i64,
    presence_timer: slint::Timer,
    me: std::rc::Weak<Self>,
}

impl BookReader {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        mut request: BookRequest,
    ) -> Result<Rc<Self>, ReadingError> {
        let profile = ctx.app.reading_profile()?;

        request
            .reading
            .media
            .include(profile.book_presence(&request.item)?);

        let settings = ctx.app.book_settings()?;
        let initial = profile.book_position(&request.item.key)?;
        let autoplay = read_aloud::autoplay(ctx, &request.item.key);

        let position = initial
            .filter(|saved| !autoplay && !saved.complete)
            .map_or(BookPosition::default(), |saved| saved.position);
        let (writes, mut events) = mpsc::unbounded_channel();
        let writer = profile.clone();
        let app = ctx.app.clone();
        let key = request.item.key.clone();
        let item_target = request.item.target;
        let weak_ui = ctx.ui.clone();

        ctx.track_reporter(ctx.runtime.spawn(async move {
            if let Some(target) = item_target {
                let _saved = writer.save_book_target(&key, target);
            }

            while let Some(event) = events.recv().await {
                let profile = writer.clone();
                let key = key.clone();

                let result = match event {
                    Write::Position(position, complete) => tokio::task::spawn_blocking(move || {
                        profile.save_book_position(&key, position, complete)
                    })
                    .await
                    .map_err(ReadingError::from)
                    .and_then(|result| result),
                    Write::Settings(settings) => {
                        app.set_book_settings(profile.profile_id().clone(), settings)
                            .await
                    }
                };

                if let Err(error) = result {
                    let text = crate::text::explain(&error);

                    let _notice = weak_ui.upgrade_in_event_loop(move |ui| {
                        if ui.get_page() == crate::PageKind::BookReader {
                            ui.global::<BookReaderData>().set_status(text.into());
                        }
                    });
                }
            }
        }));

        let reader = Rc::new_cyclic(|me| Self {
            ctx: ctx.clone(),
            item: request.item,
            focus: RefCell::new(PageFocus::bare(focus::section(
                ui.global::<Ids>().get_reader(),
            ))),
            book: RefCell::default(),
            progress: RefCell::default(),
            images: RefCell::default(),
            position: Cell::new(position),
            settings: Cell::new(settings),
            load: RefCell::default(),
            jump_timer: slint::Timer::default(),
            writes,
            reading: request.reading,
            started_at: unix_now(),
            presence_timer: slint::Timer::default(),
            me: me.clone(),
        });
        let data = ui.global::<BookReaderData>();

        data.set_can_narrate(false);
        data.set_title(reader.heading(&reader.item.title).into());
        data.set_place(reader.item.title.as_str().into());
        data.set_chrome(true);
        data.set_contents_open(false);
        data.set_preview(-1);
        data.set_author("".into());
        data.set_chapter("".into());
        data.set_contents(ModelRc::default());
        data.set_blocks(ModelRc::default());
        data.set_options(false);
        data.set_percent(0);
        data.set_status("Opening book…".into());
        set_book_appearance(&data, settings);
        reader.connect(&data);
        reader.load(autoplay);
        reader.watch_presence();

        Ok(reader)
    }

    fn connect(&self, data: &BookReaderData<'_>) {
        let weak = self.me.clone();

        data.on_action(move |action| {
            if let Some(reader) = weak.upgrade() {
                reader.action(action.as_str());
            }
        });

        let weak = self.me.clone();

        data.on_contents_selected(move |index| {
            let Some(reader) = weak.upgrade() else { return };
            let position = usize::try_from(index).ok().and_then(|index| {
                reader
                    .book
                    .borrow()
                    .as_ref()?
                    .toc
                    .get(index)
                    .map(|entry| entry.position)
            });

            if let Some(position) = position {
                reader.jump(position);
            }
        });

        let weak = self.me.clone();

        data.on_scrolled(move |section, block| {
            let Some(reader) = weak.upgrade() else { return };
            let position = BookPosition {
                spine: section.max(0) as u32,
                block: block.max(0) as u32,
            };

            if !reader.jump_timer.running()
                && reader.position.get().spine == position.spine
                && reader.position.replace(position) != position
            {
                reader.update_position(position, false);
            }
        });
    }

    fn load(&self, autoplay: bool) {
        let app = self.ctx.app.clone();
        let item = self.item.clone();
        let weak = self.me.clone();

        let task = self
            .ctx
            .spawn(async move { app.open_book(&item).await }, move |result| {
                let Some(reader) = weak.upgrade() else { return };
                let Some(ui) = reader.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<BookReaderData>();

                match result {
                    Ok(book) => {
                        let contents = book
                            .toc
                            .iter()
                            .map(|entry| entry.title.as_str().into())
                            .collect::<Vec<_>>();
                        let position = book.position(book.offset(reader.position.get()));

                        if !book.title.is_empty() {
                            data.set_title(reader.heading(&book.title).into());
                        }

                        data.set_can_narrate(
                            reader.item.format == BookFormat::Epub
                                && book.blocks().any(|block| {
                                    block.kind != BookBlockKind::Image
                                        && !block.text.trim().is_empty()
                                }),
                        );
                        data.set_author(book.author.as_str().into());
                        data.set_contents(ModelRc::new(VecModel::from(contents)));
                        data.set_status("".into());
                        *reader.progress.borrow_mut() = ProgressIndex::new(&book);

                        let book = Arc::new(book);

                        read_aloud::bind_book(&reader.ctx, &ui, &book);
                        if data.get_can_narrate() {
                            let novel = reader.reading.work.as_ref().unwrap_or(&reader.item.key);

                            read_aloud::open_novel(&reader.ctx, &ui, novel);
                        }
                        *reader.book.borrow_mut() = Some(book);
                        reader.jump(position);
                        reader.share_presence();
                        if autoplay && data.get_can_narrate() {
                            ui.global::<crate::TtsData>()
                                .invoke_command("continue".into(), 0);
                        }
                    }
                    Err(error) => data.set_status(crate::text::explain(&error).into()),
                }
            });

        *self.load.borrow_mut() = Some(task);
    }

    fn jump(&self, position: BookPosition) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BookReaderData>();

        let previous = self.position.replace(position);

        if previous.spine != position.spine || data.get_blocks().row_count() == 0 {
            self.render_section(&data);
            self.load_images(position.spine);
        }
        self.update_position(position, false);
        self.schedule_jump(&ui, position);
    }

    fn schedule_jump(&self, ui: &AppWindow, position: BookPosition) {
        let weak = ui.as_weak();

        self.jump_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::ZERO,
            move || {
                let Some(ui) = weak.upgrade() else { return };

                if ui.get_page() != crate::PageKind::BookReader {
                    return;
                }

                let data = ui.global::<BookReaderData>();

                if data.get_section() == position.spine as i32 {
                    data.set_block(position.block as i32);
                    data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
                }
            },
        );
    }

    fn render_section(&self, data: &BookReaderData<'_>) {
        let position = self.position.get();
        let book = self.book.borrow();
        let Some(section) = book
            .as_ref()
            .and_then(|book| book.spine.get(position.spine as usize))
        else {
            return;
        };
        let images = self.images.borrow();

        let blocks = section
            .blocks
            .iter()
            .map(|block| {
                let image = block
                    .image
                    .as_ref()
                    .and_then(|name| images.get(name))
                    .cloned();

                paragraph(block, image)
            })
            .collect::<Vec<_>>();

        data.set_block(position.block as i32);
        data.set_section(position.spine as i32);
        data.set_chapter(section.title.as_str().into());
        drop(book);
        self.show_navigation(data);
        data.set_blocks(ModelRc::new(VecModel::from(blocks)));
    }

    fn load_images(&self, section: u32) {
        let Some(book) = self.book.borrow().clone() else {
            return;
        };
        let mut rows = BTreeMap::<String, Vec<usize>>::new();

        for (index, block) in book.spine[section as usize].blocks.iter().enumerate() {
            if let Some(name) = &block.image
                && !self.images.borrow().contains_key(name)
            {
                rows.entry(name.clone()).or_default().push(index);
            }
        }

        for (name, indices) in rows {
            let app = self.ctx.app.clone();
            let key = self.item.key.clone();
            let book = book.clone();
            let weak = self.me.clone();

            self.ctx.spawn(
                async move {
                    let cached = app.book_image(&book, &name, &key).await?;
                    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                        cached.rgba(),
                        cached.width(),
                        cached.height(),
                    );

                    Ok::<_, ReadingError>((name, buffer))
                },
                move |result| {
                    let Some(reader) = weak.upgrade() else { return };
                    let Some(ui) = reader.ctx.ui.upgrade() else {
                        return;
                    };

                    if let Ok((name, buffer)) = result {
                        let image = Image::from_rgba8(buffer);

                        reader.images.borrow_mut().insert(name, image.clone());

                        let data = ui.global::<BookReaderData>();
                        let position = reader.position.get();
                        if position.spine == section
                            && install_illustration(
                                &data.get_blocks(),
                                &indices,
                                image,
                                position.block as usize,
                            )
                        {
                            data.set_block(position.block as i32);
                            data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
                        }
                    }
                },
            );
        }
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

    fn share_presence(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if self.book.borrow().is_none() {
            return;
        }

        let data = ui.global::<BookReaderData>();
        let narration = ui.global::<crate::TtsData>();
        let title = self
            .book
            .borrow()
            .as_ref()
            .map(|book| book.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.item.title.clone());
        let section = data.get_chapter();
        let voice = narration.get_voice_name();

        self.ctx.presence.show_reading(Some(NowReading {
            context: &self.reading,
            title: &title,
            section: Some(section.as_str()),
            percent: data.get_percent(),
            started_at: self.started_at,
            narrator: (narration.get_playing() && !voice.is_empty()).then_some(voice.as_str()),
        }));
    }

    fn update_position(&self, position: BookPosition, complete: bool) {
        let Some(book) = self.book.borrow().clone() else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BookReaderData>();
        let (percent, toc) = self.progress.borrow().progress(position);

        data.set_block(position.block as i32);
        data.set_percent(if complete { 100 } else { percent });
        data.set_toc_index(toc);
        data.set_at_start(position.spine == 0);
        data.set_at_end(position.spine as usize + 1 == book.spine.len());

        let _queued = self.writes.send(Write::Position(position, complete));
    }

    fn heading(&self, book: &str) -> String {
        self.reading.work.clone().unwrap_or_else(|| book.to_owned())
    }

    fn is_chapter(&self) -> bool {
        matches!(self.item.source, akaru_app::BookSource::Chapter { .. })
    }

    fn show_navigation(&self, data: &BookReaderData<'_>) {
        let spine = self.position.get().spine as usize;
        let sections = self
            .book
            .borrow()
            .as_ref()
            .map_or(0, |book| book.spine.len());
        let chapter = self.is_chapter();
        let previous = chapter && read_aloud::neighbour(&self.ctx, &self.item.key, -1).is_some();
        let next = chapter && read_aloud::neighbour(&self.ctx, &self.item.key, 1).is_some();
        let place = if chapter || data.get_chapter().is_empty() {
            self.item.title.as_str().into()
        } else {
            data.get_chapter()
        };

        data.set_next_chapter(chapter);
        data.set_has_previous(spine > 0 || previous);
        data.set_has_next(spine + 1 < sections || next);
        data.set_place(place);
    }

    fn open_neighbour(&self, step: isize) -> bool {
        let Some((item, reading)) = read_aloud::neighbour(&self.ctx, &self.item.key, step) else {
            return false;
        };

        self.ctx
            .replace(crate::pages::books::reading_page(item, reading));
        true
    }

    fn chapter(&self, direction: i32) {
        let spine = self.position.get().spine;
        let sections = self
            .book
            .borrow()
            .as_ref()
            .map_or(0, |book| book.spine.len() as u32);

        let inside = spine
            .checked_add_signed(direction)
            .is_some_and(|index| index < sections);

        if inside {
            self.section(direction);
        } else if direction > 0 {
            self.update_position(self.position.get(), true);
            self.open_neighbour(1);
        } else {
            self.open_neighbour(-1);
        }
    }

    fn section(&self, direction: i32) {
        let position = self.position.get();
        let next = {
            let book = self.book.borrow();
            let Some(book) = book.as_ref() else { return };

            position
                .spine
                .checked_add_signed(direction)
                .filter(|index| (*index as usize) < book.spine.len())
        };

        if let Some(spine) = next {
            self.jump(BookPosition { spine, block: 0 });
        } else if direction > 0 {
            self.update_position(position, true);

            if !self.open_neighbour(1) {
                self.ctx.back_or(Page::Books);
            }
        }
    }

    fn action(&self, action: &str) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let data = ui.global::<BookReaderData>();
        let mut settings = self.settings.get();

        match action {
            "close" => self.ctx.back_or(Page::Books),
            "narrate" | "advance-speech" | "rewind-speech" if data.get_can_narrate() => {
                let step = match action {
                    "advance-speech" => 1,
                    "rewind-speech" => -1,
                    _ => 0,
                };
                if let Some(book) = self.book.borrow().clone() {
                    read_aloud::start(&self.ctx, &ui, book, self.position.get(), step);
                }
            }
            "speech-complete" => {
                if matches!(self.item.source, akaru_app::BookSource::Chapter { .. }) {
                    self.update_position(self.position.get(), true);
                    read_aloud::continue_chapter(&self.ctx, &self.item.key);
                }
            }
            "follow-speech" => {
                let speech = ui.global::<crate::TtsData>();
                let position = BookPosition {
                    spine: speech.get_section() as u32,
                    block: speech.get_paragraph() as u32,
                };
                if self.position.get().spine != position.spine {
                    self.jump(position);
                } else if self.position.replace(position) != position {
                    self.update_position(position, false);
                }
            }
            "options" => data.set_options(!data.get_options()),
            "chrome" => {
                data.set_preview(-1);
                data.set_contents_open(false);
                data.set_chrome(!data.get_chrome());
            }
            "previous" | "next" => {
                data.set_direction(if action == "next" { 1 } else { -1 });
                data.set_turn_serial(data.get_turn_serial().wrapping_add(1));
            }
            "previous-section" => self.section(-1),
            "next-section" => self.section(1),
            "previous-chapter" => self.chapter(-1),
            "next-chapter" => self.chapter(1),
            "mode:paged" => settings.mode = BookMode::Paginated,
            "mode:scroll" => settings.mode = BookMode::Scroll,
            "theme:0" => settings.theme = BookTheme::Dark,
            "theme:1" => settings.theme = BookTheme::Sepia,
            "theme:2" => settings.theme = BookTheme::Light,
            "defaults" => settings = BookSettings::default(),
            "mode" => {
                settings.mode = if settings.mode == BookMode::Scroll {
                    BookMode::Paginated
                } else {
                    BookMode::Scroll
                }
            }
            "theme" => {
                settings.theme = match settings.theme {
                    BookTheme::Dark => BookTheme::Sepia,
                    BookTheme::Sepia => BookTheme::Light,
                    BookTheme::Light => BookTheme::Dark,
                }
            }
            "font-" => settings.font_size = settings.font_size.saturating_sub(2).max(12),
            "font+" => settings.font_size = (settings.font_size + 2).min(48),
            "line-" => settings.line_height = settings.line_height.saturating_sub(10).max(100),
            "line+" => settings.line_height = (settings.line_height + 10).min(220),
            "margin-" => settings.margins = settings.margins.saturating_sub(8).max(12),
            "margin+" => settings.margins = (settings.margins + 8).min(96),
            "width-" => settings.width = settings.width.saturating_sub(80).max(300),
            "width+" => settings.width = (settings.width + 80).min(1200),
            _ => return false,
        }

        if self.settings.replace(settings) != settings {
            set_book_appearance(&data, settings);
            self.schedule_jump(&ui, self.position.get());

            let _queued = self.writes.send(Write::Settings(settings));
        }

        true
    }
}

impl Controller for BookReader {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn key(&self, ui: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let character = pressed.character()?;
        let key = |key| char::from(key) == character;

        if key(Key::Escape) && dismiss_overlay(&ui.global::<BookReaderData>()) {
            return Some(true);
        }

        let action = if key(Key::Escape) {
            "close"
        } else if character.eq_ignore_ascii_case(&'b') {
            "chrome"
        } else if key(Key::PageDown) || key(Key::RightArrow) || character == ' ' {
            "next"
        } else if key(Key::PageUp) || key(Key::LeftArrow) {
            "previous"
        } else if character == ']' {
            "next-chapter"
        } else if character == '[' {
            "previous-chapter"
        } else {
            return None;
        };

        Some(self.action(action))
    }

    fn leave(&self) {
        read_aloud::leave(&self.ctx);
        self.jump_timer.stop();
        self.presence_timer.stop();
        self.ctx.presence.show_reading(None);
        if let Some(task) = self.load.borrow_mut().take() {
            task.abort();
        }
    }
}

pub(crate) fn dismiss_overlay(data: &BookReaderData<'_>) -> bool {
    if data.get_preview() >= 0 {
        data.set_preview(-1);
    } else if data.get_contents_open() {
        data.set_contents_open(false);
    } else if data.get_options() {
        data.set_options(false);
    } else {
        return false;
    }
    true
}

fn install_illustration(
    model: &ModelRc<BookParagraphData>,
    indices: &[usize],
    image: Image,
    anchor: usize,
) -> bool {
    let mut displaced = false;

    for &index in indices {
        let Some(mut row) = model.row_data(index) else {
            continue;
        };

        if row.has_picture {
            continue;
        }
        row.picture = image.clone();
        row.has_picture = true;
        model.set_row_data(index, row);
        displaced |= index < anchor;
    }
    displaced
}

fn paragraph(block: &BookBlock, image: Option<Image>) -> BookParagraphData {
    let emphasis = block.markdown.contains('*');
    let styled = if emphasis {
        StyledText::from_markdown(&block.markdown).ok()
    } else {
        None
    };

    BookParagraphData {
        text: block.text.as_str().into(),
        emphasis: styled.is_some(),
        styled: styled.unwrap_or_default(),
        kind: match block.kind {
            BookBlockKind::Paragraph => 0,
            BookBlockKind::Heading => 1,
            BookBlockKind::Quote => 2,
            BookBlockKind::ListItem => 3,
            BookBlockKind::Image => 4,
        },
        has_picture: image.is_some(),
        picture: image.unwrap_or_default(),
    }
}

pub(crate) fn set_book_appearance(data: &BookReaderData<'_>, settings: BookSettings) {
    let rgb = |(red, green, blue)| Color::from_rgb_u8(red, green, blue);
    let palette = match settings.theme {
        BookTheme::Dark => [
            (21, 22, 26),
            (31, 33, 39),
            (238, 233, 223),
            (184, 181, 177),
            (88, 91, 103),
        ],
        BookTheme::Sepia => [
            (240, 225, 194),
            (227, 208, 170),
            (51, 35, 25),
            (97, 72, 49),
            (148, 112, 72),
        ],
        BookTheme::Light => [
            (250, 249, 246),
            (234, 232, 228),
            (34, 33, 32),
            (89, 85, 78),
            (159, 151, 139),
        ],
    };

    let [canvas, toolbar, ink, muted, rule] = palette.map(rgb);

    data.set_canvas(canvas);
    data.set_toolbar(toolbar);
    data.set_ink(ink);
    data.set_muted(muted);
    data.set_rule(rule);
    data.set_theme(settings.theme as i32);
    data.set_font_size(f32::from(settings.font_size));
    data.set_line_height(f32::from(settings.line_height) / 100.0);
    data.set_margin(f32::from(settings.margins));
    data.set_measure(f32::from(settings.width));
    data.set_scroll(settings.mode == BookMode::Scroll);
}

#[cfg(test)]
mod tests {
    use akaru_app::BookTocEntry;

    use super::*;

    #[test]
    fn only_a_new_illustration_above_the_anchor_requests_repositioning() {
        let model = ModelRc::new(VecModel::from(vec![BookParagraphData::default(); 5]));

        assert!(!install_illustration(&model, &[3, 4], Image::default(), 2));
        assert!(install_illustration(&model, &[0, 1], Image::default(), 2));
        assert!(!install_illustration(&model, &[0, 1], Image::default(), 2));
        assert!(!model.row_data(2).unwrap().has_picture);
        assert!(model.row_data(4).unwrap().has_picture);
    }

    #[test]
    fn indexed_progress_matches_original_order_duplicates_and_clamping() {
        let mut book = Book::from_html("Test".into(), "<p>A</p><p>B</p><p>C</p>").unwrap();

        book.spine.push(book.spine[0].clone());
        book.spine[1].blocks.pop();
        book.spine.push(book.spine[0].clone());
        for order in [vec![], vec![0, 0, 2, 3, 5, 6], vec![5, 0, 3, 2, 6]] {
            book.toc = order
                .into_iter()
                .map(|i| BookTocEntry {
                    position: book.position(i),
                    title: String::new(),
                })
                .collect();

            let index = ProgressIndex::new(&book);
            for spine in [0, 1, 2, u32::MAX] {
                for block in [0, 1, 2, u32::MAX] {
                    let position = BookPosition { spine, block };
                    let offset = book.offset(position);
                    let expected = book
                        .toc
                        .iter()
                        .rposition(|item| book.offset(item.position) <= offset)
                        .unwrap_or_default();

                    assert_eq!(
                        index.progress(position),
                        (
                            (offset * 100 / book.blocks().count()) as i32,
                            expected as i32
                        )
                    );
                }
            }
        }
    }
}
