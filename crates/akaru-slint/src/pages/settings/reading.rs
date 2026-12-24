use akaru_app::{
    BookMode, BookSettings, BookTheme, MangaDirection, MangaFit, MangaMode, MangaReaderSettings,
};
use slint::ComponentHandle;

use super::{
    SettingsHub, button,
    table::{Described, Setting, find, label, labels, named, rows},
};
use crate::{AppWindow, SettingRow, SettingsData};

const MANGA_MODES: [(&str, MangaMode); 4] = [
    ("Automatic", MangaMode::Auto),
    ("Long strip", MangaMode::Strip),
    ("Single page", MangaMode::Single),
    ("Double page", MangaMode::Double),
];

const DIRECTIONS: [(&str, MangaDirection); 3] = [
    ("Automatic", MangaDirection::Auto),
    ("Left to right", MangaDirection::LeftToRight),
    ("Right to left", MangaDirection::RightToLeft),
];

const FITS: [(&str, MangaFit); 4] = [
    ("Whole page", MangaFit::Contain),
    ("Full width", MangaFit::Larger),
    ("Fill screen", MangaFit::Cover),
    ("Actual size", MangaFit::TrueSize),
];

const BOOK_MODES: [(&str, BookMode); 2] =
    [("Pages", BookMode::Paginated), ("Scroll", BookMode::Scroll)];

const THEMES: [(&str, BookTheme); 3] = [
    ("Dark", BookTheme::Dark),
    ("Sepia", BookTheme::Sepia),
    ("Light", BookTheme::Light),
];

type Manga = Setting<MangaReaderSettings>;

const MANGA: &[Manga] = &[
    Manga::choice(
        "manga.mode",
        "Reading mode",
        |manga| label(&MANGA_MODES, &manga.mode),
        |_| labels(&MANGA_MODES),
        |manga, value| {
            manga.mode = named(&MANGA_MODES, value).unwrap_or_default();
            true
        },
    )
    .section("Manga")
    .detail("Automatic shows two pages when they fit. Webtoons stay one strip.")
    .width(464.0)
    .words("webtoon scroll paged single double automatic two pages spread"),
    Manga::choice(
        "manga.fit",
        "Page fit",
        |manga| label(&FITS, &manga.fit),
        |_| labels(&FITS),
        |manga, value| {
            manga.fit = named(&FITS, value).unwrap_or_default();
            true
        },
    )
    .width(424.0)
    .words("contain cover overflow larger edge width whole"),
    Manga::choice(
        "manga.direction",
        "Reading direction",
        |manga| label(&DIRECTIONS, &manga.direction),
        |_| labels(&DIRECTIONS),
        |manga, value| {
            manga.direction = named(&DIRECTIONS, value).unwrap_or_default();
            true
        },
    )
    .detail("Automatic reads Japanese titles from right to left.")
    .width(348.0)
    .words("rtl ltr direction japanese order"),
    Manga::switch(
        "manga.stretch",
        "Stretch pages",
        |manga| manga.stretch,
        |manga, on| manga.stretch = on,
    )
    .detail("For a long strip.")
    .belongs_to("more:manga"),
    Manga::switch(
        "manga.gap",
        "Show page gaps",
        |manga| manga.gap,
        |manga, on| manga.gap = on,
    ),
    Manga::switch(
        "manga.gap-shadow",
        "Shadow between pages",
        |manga| manga.gap_shadow,
        |manga, on| manga.gap_shadow = on,
    )
    .detail("Shown when page gaps are on."),
    Manga::switch(
        "manga.progress",
        "Show the page progress bar",
        |manga| manga.progress_bar,
        |manga, on| manga.progress_bar = on,
    ),
    Manga::switch(
        "manga.offset",
        "Show the cover on its own",
        |manga| manga.offset,
        |manga, on| manga.offset = on,
    )
    .detail("For double pages.")
    .words("cover double page offset"),
    Manga::amount(
        "manga.zoom",
        "Zoom",
        |manga| format!("{}%", manga.zoom),
        |_| {
            (50..=300)
                .step_by(10)
                .map(|zoom| format!("{zoom}%"))
                .collect()
        },
        |manga, value| {
            manga.zoom = amount(value).unwrap_or(100);
            true
        },
    ),
];

type Book = Setting<BookSettings>;

const BOOKS: &[Book] = &[
    Book::choice(
        "books.mode",
        "Reading mode",
        |book| label(&BOOK_MODES, &book.mode),
        |_| labels(&BOOK_MODES),
        |book, value| {
            book.mode = named(&BOOK_MODES, value).unwrap_or_default();
            true
        },
    )
    .section("Books")
    .words("scroll paged paginated pages"),
    Book::choice(
        "books.theme",
        "Page theme",
        |book| label(&THEMES, &book.theme),
        |_| labels(&THEMES),
        |book, value| {
            book.theme = named(&THEMES, value).unwrap_or_default();
            true
        },
    )
    .words("dark light sepia colour color night"),
    Book::amount(
        "books.size",
        "Font size",
        |book| format!("{}", book.font_size),
        |book| steps(book.font_size, (12..=48).step_by(2), ""),
        |book, value| {
            book.font_size = amount(value).unwrap_or(book.font_size);
            true
        },
    )
    .words("text size font bigger smaller larger"),
    Book::amount(
        "books.line",
        "Line height",
        |book| format!("{}%", book.line_height),
        |book| steps(book.line_height, (100..=220).step_by(10), "%"),
        |book, value| {
            book.line_height = amount(value).unwrap_or(book.line_height);
            true
        },
    )
    .belongs_to("more:books")
    .words("line spacing text"),
    Book::amount(
        "books.margins",
        "Margins",
        |book| format!("{}", book.margins),
        |book| steps(book.margins, [12, 24, 40, 56, 72, 96], ""),
        |book, value| {
            book.margins = amount(value).unwrap_or(book.margins);
            true
        },
    ),
    Book::amount(
        "books.width",
        "Text width",
        |book| format!("{}", book.width),
        |book| steps(book.width, [300, 480, 640, 720, 880, 1000, 1200], ""),
        |book, value| {
            book.width = amount(value).unwrap_or(book.width);
            true
        },
    ),
];

impl SettingsHub {
    pub(super) fn change_reading(&self, ui: &AppWindow, id: &str, value: &str) -> bool {
        if let Some(setting) = find(MANGA, id) {
            self.change_manga(ui, setting, value);
        } else if let Some(setting) = find(BOOKS, id) {
            self.change_books(ui, setting, value);
        } else {
            return false;
        }
        true
    }

    fn change_manga(&self, ui: &AppWindow, setting: &Setting<MangaReaderSettings>, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = self.state.borrow().manga;

        setting.write(&mut settings, value);
        self.state.borrow_mut().manga = settings;
        self.render(ui);

        let window = self.ctx.ui.clone();
        let previous = self.write.borrow_mut().take();
        let task = self.ctx.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Err(error) = app.set_manga_reader_settings(profile.id, settings).await {
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>()
                        .set_message(error.to_string().into());
                });
            }
        });

        *self.write.borrow_mut() = Some(task);
    }

    fn change_books(&self, ui: &AppWindow, setting: &Setting<BookSettings>, value: &str) {
        let app = self.ctx.app.clone();
        let Some(profile) = app.active_profile() else {
            return;
        };
        let mut settings = self.state.borrow().books;

        setting.write(&mut settings, value);
        self.state.borrow_mut().books = settings;
        self.render(ui);

        let window = self.ctx.ui.clone();
        let previous = self.write.borrow_mut().take();
        let task = self.ctx.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Err(error) = app.set_book_settings(profile.id, settings).await {
                let _ = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<SettingsData>()
                        .set_message(error.to_string().into());
                });
            }
        });

        *self.write.borrow_mut() = Some(task);
    }
}

pub(crate) fn reading_rows(manga: MangaReaderSettings, book: BookSettings) -> Vec<SettingRow> {
    let mut reading = vec![
        button(
            "read-aloud",
            "Read aloud",
            "Voices and highlighting",
            "Download voices and choose how words are highlighted.",
            "Manage",
        )
        .words("tts text to speech narration voices audiobook"),
    ];

    reading.extend(rows(MANGA, &manga));
    reading.extend(rows(BOOKS, &book));
    reading
}

fn amount(value: &str) -> Option<u16> {
    value.trim_end_matches('%').parse().ok()
}

fn steps(current: u16, usual: impl IntoIterator<Item = u16>, suffix: &str) -> Vec<String> {
    let mut choices: Vec<u16> = usual.into_iter().collect();

    if !choices.contains(&current) {
        choices.push(current);
        choices.sort_unstable();
    }

    choices
        .into_iter()
        .map(|value| format!("{value}{suffix}"))
        .collect()
}
