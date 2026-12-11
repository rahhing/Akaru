use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
};

use akaru_app::{
    Book, BookBlock, BookBlockKind, BookItem, BookMode, BookPosition, BookSettings, BookTheme,
    ReadingError,
};
use akaru_focus::Focus;
use slint::{
    Color, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, StyledText, VecModel,
    platform::Key,
};
use tokio::sync::mpsc;

use crate::{
    AppWindow, BookParagraphData, BookReaderData, Ids,
    focus::{self, PageFocus},
    keys::Pressed,
    navigation::Page,
    pages::{Context, Controller},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRequest {
    pub item: BookItem,
}

enum Write {
    Position(BookPosition, bool),
    Settings(BookSettings),
}

pub struct BookReader {
    ctx: Rc<Context>,
    item: BookItem,
    focus: RefCell<PageFocus>,
    book: RefCell<Option<Arc<Book>>>,
    images: RefCell<BTreeMap<String, Image>>,
    position: Cell<BookPosition>,
    settings: Cell<BookSettings>,
    load: RefCell<Option<tokio::task::AbortHandle>>,
    writes: mpsc::UnboundedSender<Write>,
    me: std::rc::Weak<Self>,
}

impl BookReader {
    pub fn open(
        ctx: &Rc<Context>,
        ui: &AppWindow,
        request: BookRequest,
    ) -> Result<Rc<Self>, ReadingError> {
        let profile = ctx.app.reading_profile()?;
        let settings = ctx.app.book_settings()?;
        let initial = profile.book_position(&request.item.key)?;
        let position = initial
            .filter(|saved| !saved.complete)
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
                    let text = error.to_string();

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
            images: RefCell::default(),
            position: Cell::new(position),
            settings: Cell::new(settings),
            load: RefCell::default(),
            writes,
            me: me.clone(),
        });
        let data = ui.global::<BookReaderData>();

        data.set_title(reader.item.title.as_str().into());
        data.set_author("".into());
        data.set_chapter("".into());
        data.set_contents(ModelRc::default());
        data.set_blocks(ModelRc::default());
        data.set_options(false);
        data.set_percent(0);
        data.set_status("Opening book…".into());
        set_book_appearance(&data, settings);
        reader.connect(&data);
        reader.load();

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

            if reader.position.get().spine == position.spine
                && reader.position.replace(position) != position
            {
                reader.update_position(position, false);
            }
        });
    }

    fn load(&self) {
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
                            data.set_title(book.title.as_str().into());
                        }

                        data.set_author(book.author.as_str().into());
                        data.set_contents(ModelRc::new(VecModel::from(contents)));
                        data.set_status("".into());
                        *reader.book.borrow_mut() = Some(Arc::new(book));
                        reader.jump(position);
                    }
                    Err(error) => data.set_status(error.to_string().into()),
                }
            });

        *self.load.borrow_mut() = Some(task);
    }

    fn jump(&self, position: BookPosition) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BookReaderData>();

        self.position.set(position);
        self.render_section(&data);
        self.update_position(position, false);
        self.load_images(position.spine);
        self.schedule_jump(&ui, position);
    }

    fn schedule_jump(&self, ui: &AppWindow, position: BookPosition) {
        let _scheduled = ui.as_weak().upgrade_in_event_loop(move |ui| {
            if ui.get_page() != crate::PageKind::BookReader {
                return;
            }

            let data = ui.global::<BookReaderData>();

            if data.get_section() == position.spine as i32 {
                data.set_block(position.block as i32);
                data.set_jump_serial(data.get_jump_serial().wrapping_add(1));
            }
        });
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

        data.set_section(position.spine as i32);
        data.set_chapter(section.title.as_str().into());
        data.set_blocks(ModelRc::new(VecModel::from(blocks)));
    }

    fn load_images(&self, section: u32) {
        let Some(book) = self.book.borrow().clone() else {
            return;
        };
        let names = book.spine[section as usize]
            .blocks
            .iter()
            .filter_map(|block| block.image.as_ref());
        let names: Vec<_> = names
            .filter(|name| !self.images.borrow().contains_key(*name))
            .cloned()
            .collect();

        for name in names {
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
                        reader
                            .images
                            .borrow_mut()
                            .insert(name, Image::from_rgba8(buffer));
                        reader.render_section(&ui.global::<BookReaderData>());
                    }
                },
            );
        }
    }

    fn update_position(&self, position: BookPosition, complete: bool) {
        let Some(book) = self.book.borrow().clone() else {
            return;
        };
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<BookReaderData>();
        let offset = book.offset(position);
        let total: usize = book.spine.iter().map(|item| item.blocks.len()).sum();

        let toc = book
            .toc
            .iter()
            .rposition(|entry| book.offset(entry.position) <= offset)
            .unwrap_or_default();

        data.set_percent(if complete {
            100
        } else {
            (offset * 100 / total.max(1)) as i32
        });
        data.set_toc_index(toc as i32);
        data.set_at_start(position.spine == 0);
        data.set_at_end(position.spine as usize + 1 == book.spine.len());

        let _queued = self.writes.send(Write::Position(position, complete));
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
            self.ctx.back_or(Page::Books);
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
            "options" => data.set_options(!data.get_options()),
            "previous" | "next" => {
                data.set_direction(if action == "next" { 1 } else { -1 });
                data.set_turn_serial(data.get_turn_serial().wrapping_add(1));
            }
            "previous-section" => self.section(-1),
            "next-section" => self.section(1),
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

    fn key(&self, _: &AppWindow, pressed: &Pressed) -> Option<bool> {
        let character = pressed.character()?;
        let key = |key| char::from(key) == character;

        let action = if key(Key::Escape) {
            "close"
        } else if key(Key::PageDown) || key(Key::RightArrow) || character == ' ' {
            "next"
        } else if key(Key::PageUp) || key(Key::LeftArrow) {
            "previous"
        } else if character == ']' {
            "next-section"
        } else if character == '[' {
            "previous-section"
        } else {
            return None;
        };

        Some(self.action(action))
    }

    fn leave(&self) {
        if let Some(task) = self.load.borrow_mut().take() {
            task.abort();
        }
    }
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
