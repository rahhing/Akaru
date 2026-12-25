#[path = "novels.rs"]
mod novels;

use std::time::Duration;

use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel,
    platform::{PointerEventButton, WindowEvent},
};

use super::{Pump, Shots, find::labelled, music_card, music_cards};
use crate::{
    AppWindow, BooksData, FocusState, Ids, MangaChapterRow, MangaData, MusicData, MusicMode,
    PageKind,
};

pub(super) fn take(shots: &Shots, name: &str) {
    if super::idle::records(shots, name) {
        return;
    }
    if shots.ui.global::<crate::Motion>().get_live() {
        shots.pump.step();
        shots.advance(Duration::from_millis(220));
        shots.advance(Duration::from_millis(900));
        shots.advance(Duration::from_millis(900));
        super::save(
            &shots.output.join(name),
            &shots.pump,
            shots.pump.window.size(),
        )
        .unwrap();
    } else {
        shots.take(name);
    }
}

pub(super) fn reading_art(tone: u8) -> Image {
    let (width, height) = (400, 600);

    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);

    for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = index as u32 % width;
        let y = index as u32 / width;

        let inset = (x > 14 && x < 385) && (y > 16 && y < 585);
        let panel = (y / 196) % 3;
        let line = (y % 196 < 7) || (panel == 1 && x.abs_diff(206) < 4);
        let sun = x.abs_diff(250).pow(2) + (y % 196).abs_diff(75).pow(2) < 1_700;
        let hills = y % 196 > 90 + (x.abs_diff(120) / 5 + panel * 20) % 65;

        *pixel = if !inset {
            Rgba8Pixel::new(239, 230, 211, 255)
        } else if line {
            Rgba8Pixel::new(25, 28, 35, 255)
        } else if hills {
            Rgba8Pixel::new(40 + tone / 3, 70, 105, 255)
        } else if sun {
            Rgba8Pixel::new(246, 191, 101, 255)
        } else {
            Rgba8Pixel::new(101 + tone / 2, 158, 177, 255)
        };
    }

    Image::from_rgba8(buffer)
}

pub(super) fn show_manga(shots: &Shots) -> Vec<(crate::MangaRow, String)> {
    use crate::MangaRow;

    let data = shots.ui.global::<MangaData>();
    let title = "The Star Cartographer";
    let section = |label: &str| MangaRow {
        label: label.into(),
        heading: true,
        ..Default::default()
    };
    let item = |label: &str, detail: &str, tone| MangaRow {
        label: label.into(),
        detail: detail.into(),
        cover: reading_art(tone),
        ..Default::default()
    };

    shots.ui.set_page(PageKind::Manga);
    shots.ui.set_rail_current(9);
    data.set_title("Manga".into());

    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 560);

    for (index, pixel) in banner.make_mut_slice().iter_mut().enumerate() {
        let x = index % 1200;

        *pixel = Rgba8Pixel::new((x / 8) as u8, 41, 100 + (x / 10) as u8, 255);
    }
    data.set_feature(crate::Feature {
        item: crate::Slide {
            title: title.into(),
            episodes: "Chapter 7 of 12 · 2024".into(),
            synopsis:
                "An apprentice mapmaker charts a route through islands that only appear after dark."
                    .into(),
            cover: reading_art(90),
            ..Default::default()
        },
        reading: true,
        section: shots.ui.global::<Ids>().get_manga(),
        action: "Continue · Chapter 7".into(),
        banner: Image::from_rgba8(banner),
        ..Default::default()
    });

    let rows = vec![
        section("Continue reading"),
        item(title, "Chapter 7 · Reading", 90),
        item("Letters from Meridian", "Chapter 14 · Reading", 170),
        section("On this device"),
        item("Cloudline Dispatch", "On this device", 50),
        section("Trending manga"),
        item("The Brass Observatory", "AniList", 120),
    ]
    .into_iter()
    .map(|row| (row, String::new()))
    .collect::<Vec<_>>();

    data.set_banner(reading_art(90));
    crate::pages::manga::publish_rows(&data, &rows);

    rows
}

pub(super) fn review_manga(shots: &Shots) {
    let data = shots.ui.global::<crate::MangaData>();
    let title = "The Star Cartographer";

    show_manga(shots);
    take(shots, "50-manga-home.png");

    manga_entry(shots, title, reading_art(90));
    take(shots, "51-manga-title.png");
    if shots.ui.global::<crate::Motion>().get_live() {
        data.set_source_menu(true);
        take(shots, "manga-sources.png");
        data.set_source_menu(false);
        data.set_scroll(-380.);
        take(shots, "manga-chapters.png");
    }

    manga_reader(shots, title);
}

pub(super) fn manga_entry(shots: &Shots, title: &str, cover: Image) {
    use crate::TitlePersonRow;

    let data = shots.ui.global::<MangaData>();

    shots.ui.set_page(PageKind::MangaTitle);
    data.set_title_page(true);
    data.set_scroll(0.0);
    data.set_title(title.into());
    data.set_cover(cover);
    data.set_description(
        "An apprentice mapmaker charts a route through islands that only appear after dark.".into(),
    );
    data.set_can_read(true);
    data.set_banner(reading_art(150));
    data.set_note("Hoshi no Chizushi · #5 in 2024".into());
    data.set_facts(crate::text::facts([
        "Reading".into(),
        "Mar 2024".into(),
        "12 chapters".into(),
        "Adventure, Fantasy, Mystery".into(),
    ]));
    data.set_progress_text("7".into());
    data.set_total_text("12".into());
    data.set_score_text("8.4".into());
    data.set_characters(ModelRc::new(VecModel::from(
        ["Mara Vell", "Captain Ines", "The Lamplighter", "Oren"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| TitlePersonRow {
                name: name.into(),
                detail: if index < 2 { "Main" } else { "Supporting" }.into(),
                portrait: reading_art(index as u8 * 50),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    data.set_providers(ModelRc::new(VecModel::from(vec!["Example Manga".into()])));
    data.set_languages(ModelRc::new(VecModel::from(vec![
        "All languages".into(),
        "English".into(),
    ])));
    data.set_scanlators(ModelRc::new(VecModel::from(vec![
        "All groups".into(),
        "Harbor Press".into(),
    ])));
    data.set_has_source(true);
    data.set_read_label("Continue chapter 8".into());
    data.set_read_count(7);
    data.set_available_count(12);
    data.set_show_unread(true);
    data.set_descending(false);
    data.set_chapter_page(0);
    data.set_chapter_pages(2);
    data.set_chapter_total(12);
    data.set_selected_count(2);
    data.set_chapter_rows(ModelRc::new(VecModel::from(
        (8..=12)
            .map(|number| MangaChapterRow {
                index: number,
                name: format!("Chapter {number}").into(),
                number: number.to_string().into(),
                scanlator: "Harbor Press".into(),
                language: "English".into(),
                transfer: crate::DownloadStatus {
                    phase: match number {
                        8 => crate::DownloadPhase::Done,
                        9 => crate::DownloadPhase::Queued,
                        _ => crate::DownloadPhase::Idle,
                    },
                    ..Default::default()
                },
                selectable: number > 9,
                selected: number > 10,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
}

fn manga_reader(shots: &Shots, title: &str) {
    use crate::{MangaImage, MangaReaderData};

    shots.ui.set_page(PageKind::MangaReader);

    let data = shots.ui.global::<MangaReaderData>();
    let pages: Vec<_> = (0..5)
        .map(|page| MangaImage {
            artwork: reading_art(page * 40),
            loaded: true,
            width_ratio: 2.0 / 3.0,
            strip_offset: f32::from(page) * 1.5,
            strip_height: 1.5,
            ..Default::default()
        })
        .collect();

    data.set_chrome(true);
    data.set_gap(true);
    data.set_zoom(1.0);
    data.set_title(title.into());
    data.set_chapter("Chapter 8 · Uncharted waters".into());
    data.set_chapter_number("8".into());
    data.set_page_label("1".into());
    data.set_gap_shadow(true);
    data.set_page_count(pages.len() as i32);
    data.set_has_previous(true);
    data.set_has_next(true);
    data.set_pages(ModelRc::new(VecModel::from(pages.clone())));
    data.set_strip_length(pages.len() as f32 * 1.5);

    for (mode, file) in [
        (0, "52-manga-strip.png"),
        (1, "53-manga-single.png"),
        (2, "54-manga-double.png"),
    ] {
        data.set_mode(mode);
        data.set_spread(ModelRc::new(VecModel::from(
            pages
                .iter()
                .take(mode.max(1) as usize)
                .cloned()
                .collect::<Vec<_>>(),
        )));
        data.set_page_label(if mode == 2 { "1–2" } else { "1" }.into());
        take(shots, file);
    }

    data.set_mode(2);
    data.set_progress_bar(true);
    data.set_page(1);
    take(shots, "54b-manga-progress-bar.png");

    let motion = shots.ui.global::<crate::Motion>().get_live();
    let strip = motion && shots.size.width == 1024;

    if motion {
        data.set_menu(1);
        take(shots, "manga-picker.png");
        data.set_menu(0);
    }
    data.set_controls(true);
    if strip {
        shots.strip("sheet-open", 11);
    }
    take(shots, "54c-manga-reader-settings.png");
    data.set_controls(false);
    if strip {
        shots.strip("sheet-close", 5);
    }
    data.set_progress_bar(false);
    if strip {
        data.set_chrome(false);
        shots.strip("bar-hide", 5);
        take(shots, "manga-hidden.png");
        data.set_chrome(true);
        shots.strip("bar-show", 10);
        data.set_zoom(1.3);
        shots.strip("zoom", 10);
        data.set_zoom(1.0);
        take(shots, "manga-fit.png");
        data.set_page(2);
        data.set_page_label("3–4".into());
        data.set_spread(ModelRc::new(VecModel::from(pages[2..4].to_vec())));
        shots.strip("turn", 10);
        data.set_preview(3);
        take(shots, "manga-preview.png");
        data.set_preview(-1);
    }
}

pub(super) fn review_books(shots: &Shots) {
    use akaru_app::{BookSettings, BookTheme};

    use crate::{BookParagraphData, BookReaderData, pages::book_reader::set_book_appearance};

    let data = shots.ui.global::<BookReaderData>();
    let paragraph = |text: &str, kind| BookParagraphData {
        text: text.into(),
        kind,
        ..Default::default()
    };
    let contents: Vec<slint::SharedString> =
        ["The harbor at dusk", "In the wake", "The uncharted island"]
            .into_iter()
            .map(Into::into)
            .collect();
    let blocks = [
        paragraph("In the wake", 1),
        paragraph(
            "When the tide turned, Mara spread the chart across the deck. The paper had softened at its edges, and half the pencilled islands had dissolved into a gray sea.",
            0,
        ),
        paragraph(
            "A chart describes the water someone has already crossed.",
            2,
        ),
        BookParagraphData {
            text: "Beyond the headland, the lanterns burned yellow through the mist.".into(),
            styled: slint::StyledText::from_markdown(
                "Beyond the headland, the lanterns burned *yellow* through the mist.",
            )
            .unwrap(),
            emphasis: true,
            ..Default::default()
        },
        paragraph("A lead line marked in fathoms", 3),
        paragraph("A spare lantern and a bottle of oil", 3),
        BookParagraphData {
            text: "The islands at dusk".into(),
            kind: 4,
            picture: reading_art(90),
            has_picture: true,
            ..Default::default()
        },
    ];

    shots.ui.set_page(PageKind::BookReader);
    data.set_title("The Star Cartographer".into());
    data.set_author("A. Doe".into());
    data.set_chapter("In the wake".into());
    data.set_place("In the wake".into());
    data.set_has_previous(true);
    data.set_has_next(true);
    data.set_percent(34);
    data.set_contents(ModelRc::new(VecModel::from(contents)));
    data.set_toc_index(1);
    data.set_blocks(ModelRc::new(VecModel::from(blocks.to_vec())));

    for (theme, name) in [
        (BookTheme::Dark, "55-book-dark.png"),
        (BookTheme::Sepia, "56-book-sepia.png"),
        (BookTheme::Light, "57-book-light.png"),
    ] {
        set_book_appearance(
            &data,
            BookSettings {
                theme,
                ..BookSettings::default()
            },
        );
        take(shots, name);
    }

    set_book_appearance(&data, BookSettings::default());
    data.set_options(true);
    take(shots, "58-book-settings.png");
    data.set_options(false);
    if shots.ui.global::<crate::Motion>().get_live() {
        data.set_contents_open(true);
        take(shots, "book-contents.png");
        data.set_contents_open(false);
        if shots.size.width == 1024 {
            let chapter = blocks.iter().cycle().take(blocks.len() * 4);

            data.set_blocks(ModelRc::new(VecModel::from_iter(chapter.cloned())));
            data.set_scroll(false);
            take(shots, "book-start.png");
            data.set_direction(1);
            data.set_turn_serial(1);
            shots.strip("book-turn", 10);
            take(shots, "book-second.png");
            data.set_turn_serial(2);
            take(shots, "book-third.png");
            data.set_chrome(false);
            take(shots, "book-hidden.png");
            data.set_chrome(true);
        }
    }
}

#[test]
fn compact_reader_headers_keep_settings_reachable_with_long_metadata() {
    use std::{cell::RefCell, rc::Rc};

    use slint::{
        LogicalPosition, PhysicalSize,
        platform::{PointerEventButton, WindowEvent},
    };

    use crate::{BookReaderData, MangaReaderData};

    let (pump, ui, _context) = super::review_window(1024, 640);
    let long = "An unusually long chapter name with a subtitle and translation credits ".repeat(5);
    let actions = Rc::new(RefCell::new(Vec::new()));
    let manga = ui.global::<MangaReaderData>();
    let books = ui.global::<BookReaderData>();
    let log = actions.clone();

    manga.on_command(move |command| log.borrow_mut().push(command.to_string()));

    let log = actions.clone();

    books.on_action(move |command| log.borrow_mut().push(command.to_string()));
    manga.set_chrome(true);
    manga.set_mode(1);
    manga.set_zoom(1.0);
    manga.set_title(long.as_str().into());
    manga.set_chapter(long.as_str().into());
    crate::pages::book_reader::set_book_appearance(&books, Default::default());
    books.set_title(long.as_str().into());
    books.set_author(long.as_str().into());
    books.set_place(long.as_str().into());
    books.set_can_narrate(true);
    books.set_contents(ModelRc::new(VecModel::from(vec![
        slint::SharedString::from("Part I"),
    ])));
    for (page, x, y, expected) in [
        (
            PageKind::MangaReader,
            1024. - 16. - 18.,
            640. - 24.,
            "controls",
        ),
        (
            PageKind::BookReader,
            1024. - 16. - 18.,
            640. - 24.,
            "options",
        ),
    ] {
        ui.set_page(page);
        pump.step();
        pump.step();
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            super::save(
                &std::path::PathBuf::from(dir).join(format!("reader-compact-{expected}.png")),
                &pump,
                PhysicalSize::new(1024, 640),
            )
            .unwrap();
        }

        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();

        assert_eq!(actions.borrow_mut().pop().as_deref(), Some(expected));
    }
}

#[test]
fn book_scrubber_only_commits_on_release_and_respects_cancellation() {
    use std::{cell::RefCell, rc::Rc};

    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };

    use crate::BookReaderData;

    let (pump, ui, _context) = super::review_window(1440, 900);
    let commits = Rc::new(RefCell::new(Vec::new()));
    let books = ui.global::<BookReaderData>();
    let jumps = commits.clone();

    books.set_contents(ModelRc::new(VecModel::from(
        (0..20)
            .map(|i| format!("Section {i}").into())
            .collect::<Vec<slint::SharedString>>(),
    )));
    books.on_contents_selected(move |index| jumps.borrow_mut().push(index));
    crate::pages::book_reader::set_book_appearance(&books, Default::default());
    ui.set_page(PageKind::BookReader);
    pump.step();
    pump.step();

    for cancel in [true, false] {
        commits.borrow_mut().clear();

        let start = LogicalPosition::new(520.0, 870.0);
        let end = LogicalPosition::new(920.0, 870.0);
        let button = PointerEventButton::Left;

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: start });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button,
        });
        pump.step();

        let first = books.get_preview();

        assert!(first >= 0, "scrubber should show a preview");

        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        pump.step();

        let target = books.get_preview();

        assert!(target > first, "preview follows drag");
        assert!(commits.borrow().is_empty());

        if cancel {
            use crate::pages::book_reader::dismiss_overlay;

            books.set_options(true);

            assert!(dismiss_overlay(&books));
            assert!(books.get_options());
            assert!(dismiss_overlay(&books));
            assert!(!books.get_options());
            assert!(!dismiss_overlay(&books));
        }

        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button,
        });
        pump.step();

        assert_eq!(books.get_preview(), -1);
        if cancel {
            assert!(commits.borrow().is_empty());
        } else {
            assert_eq!(&*commits.borrow(), &[target]);
        }
    }
}

#[test]
fn manga_progress_bar_seeks_and_escape_closes_settings_first() {
    use std::{cell::RefCell, rc::Rc};

    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };

    use crate::{MangaReaderData, pages::manga_reader::dismiss_overlay};

    let (pump, ui, _context) = super::review_window(1440, 900);
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let manga = ui.global::<MangaReaderData>();
    let log = seeks.clone();

    manga.on_seek(move |page| log.borrow_mut().push(page));
    manga.set_chrome(true);
    manga.set_mode(1);
    manga.set_zoom(1.0);
    manga.set_page_count(20);
    manga.set_progress_bar(true);
    ui.set_page(PageKind::MangaReader);
    pump.step();
    pump.step();

    let pitch = 1440.0 / 20.0;
    let position = LogicalPosition::new(pitch * 12.5, 900.0 - 48.0 - 12.0);
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert_eq!(&*seeks.borrow(), &[12]);

    manga.set_controls(true);
    pump.step();

    assert!(dismiss_overlay(&manga));
    assert!(!manga.get_controls());
    assert!(!dismiss_overlay(&manga));
}

const BOOKS: [&str; 10] = [
    "The Midnight Atlas",
    "The Star Cartographer",
    "The Brass Observatory",
    "A Letter at Dawn",
    "The Crossing",
    "Windward",
    "Last Light",
    "Cloudline Dispatch",
    "Letters from Meridian",
    "The Harbor",
];

pub(super) fn show_books(ui: &crate::AppWindow) {
    use crate::{BookShelfRow, BooksData, navigation::Page};

    let books = ui.global::<BooksData>();

    ui.set_rail_current(Page::Manga.rail_key());
    ui.set_page(PageKind::Books);
    books.set_heading("Books".into());
    books.set_featured(1);
    books.set_rows(ModelRc::new(VecModel::from(
        std::iter::once(BookShelfRow {
            title: "On this device".into(),
            heading: true,
            ..Default::default()
        })
        .chain(BOOKS.iter().enumerate().map(|(index, title)| BookShelfRow {
            index: index as i32 + 1,
            title: (*title).into(),
            detail: "EPUB · Lighthouse Editions".into(),
            book: true,
            linkable: true,
            ..Default::default()
        }))
        .collect::<Vec<_>>(),
    )));
}

fn reading_gallery(width: u32, height: u32) {
    use slint::{Model, PhysicalSize};

    use crate::{BooksData, HomeRail, NovelSection, NovelsData, Poster, navigation::Page};

    let reduced = std::env::var_os("AKARU_REVIEW_REDUCED").is_some();
    let suffix = if reduced { "-reduced" } else { "" };
    let shots = super::motion::motion_shots(
        &format!("{width}x{height}{suffix}"),
        PhysicalSize::new(width, height),
    )
    .unwrap();
    let shots = &shots;
    let ui = &shots.ui;

    ui.global::<crate::ShellLayout>()
        .set_reduced_motion(reduced);

    let books = ui.global::<BooksData>();
    let novel = ui.global::<NovelsData>();
    let cards = BOOKS
        .iter()
        .enumerate()
        .map(|(index, title)| Poster {
            id: index as i32,
            title: (*title).into(),
            cover: super::music_art(index, false),
            format_line: "Lighthouse Editions".into(),
            season: "Lighthouse Editions".into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    show_books(ui);
    take(shots, "books.png");
    books.set_add_catalog(true);
    take(shots, "catalog.png");

    ui.set_page(PageKind::Novels);
    ui.set_rail_current(Page::Novels.rail_key());
    novel.set_title(BOOKS[0].into());
    novel.set_facts(crate::text::facts([
        "Lighthouse Editions".into(),
        "Adventure, Fantasy".into(),
    ]));
    novel.set_description(
        "A young cartographer follows an unfinished map to the edge of the sea.".into(),
    );
    novel.set_banner(super::still(126));
    novel.set_cover(cards[0].cover.clone());
    novel.set_feature(crate::Feature {
        item: crate::Slide {
            title: novel.get_title(),
            episodes: "Lighthouse Editions · Adventure · Fantasy".into(),
            synopsis: novel.get_description(),
            cover: novel.get_cover(),
            ..Default::default()
        },
        reading: true,
        section: shots.ui.global::<Ids>().get_novels(),
        action: "Continue · Chapter 8".into(),
        banner: novel.get_banner(),
        ..Default::default()
    });
    novel.set_shelves(ModelRc::new(VecModel::from(vec![HomeRail {
        row: 1,
        title: "Continue reading".into(),
        posters: ModelRc::new(VecModel::from(cards)),
        ..Default::default()
    }])));
    take(shots, "novels.png");

    novel.set_entry(true);
    novel.set_shelves(Default::default());
    novel.set_read_label("Continue chapter 8".into());
    novel.set_groups(ModelRc::new(VecModel::from(vec![
        "Main story".into(),
        "Side stories".into(),
        "What if".into(),
    ])));
    novel.set_parts(ModelRc::new(VecModel::from(vec![
        "All".into(),
        "Departure".into(),
        "The voyage".into(),
        "The return".into(),
    ])));
    novel.set_categories(ModelRc::new(VecModel::from(
        (0..4)
            .map(|index| NovelSection {
                index,
                title: format!("Volume {}", index + 1).into(),
                cover: super::music_art(index as usize, false),
                total: 10,
                read: if index == 0 { 7 } else { 0 },
                started: index == 0,
            })
            .collect::<Vec<_>>(),
    )));
    novel.set_matches(ModelRc::new(VecModel::from(vec![0, 1, 2, 3])));
    novel.set_total(10);
    novel.set_available_count(10);
    novel.set_read_count(7);
    novel.set_category_labels(ModelRc::new(VecModel::from(
        (1..=4)
            .map(|index| slint::SharedString::from(format!("Volume {index}")))
            .collect::<Vec<_>>(),
    )));
    novel.set_states(ModelRc::new(VecModel::from(
        (1..=10)
            .map(|index| {
                slint::SharedString::from(if index <= 7 {
                    "Read"
                } else if index == 8 {
                    "In progress"
                } else {
                    "Unread"
                })
            })
            .collect::<Vec<_>>(),
    )));
    novel.set_chapters(ModelRc::new(VecModel::from(
        BOOKS
            .iter()
            .enumerate()
            .map(|(index, title)| MangaChapterRow {
                index: index as i32,
                name: (*title).into(),
                number: (index + 1).to_string().into(),
                read: index < 7,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    take(shots, "novel-title.png");
    novel.set_part(2);
    if width == 1024 {
        shots.strip("parts", 15);
    }
    novel.set_picker_open(true);
    take(shots, "novel-picker.png");
    novel.set_picker_open(false);
    novel.set_scroll(-380.);
    take(shots, "novel-chapters.png");
    ui.set_rail_current(Page::Manga.rail_key());
    review_manga(shots);
    review_books(shots);

    let data = ui.global::<MangaData>();

    assert_eq!(data.get_chapter_rows().row_count(), 5);

    super::read_aloud_shots::reading_motion(shots);
    reading_edge_cases(shots);
}

fn reading_edge_cases(shots: &Shots) {
    use crate::{
        BookReaderData, BooksData, MangaImage, MangaReaderData, NavigationEdge, NovelsData,
        ShellLayout,
    };

    let ui = &shots.ui;
    let long = "The Unabridged Chronicle of the Lighthouse Keepers Who Charted Every Island Between \
                the Northern Reef and the Last Harbor Before the Sea Turned to Glass";
    let manga = ui.global::<MangaData>();
    let novels = ui.global::<NovelsData>();
    let reader = ui.global::<MangaReaderData>();

    manga.set_scroll(0.0);
    novels.set_scroll(0.0);
    manga.set_title(long.into());
    manga.set_facts(crate::text::facts([
        "Reading".into(),
        "Mar 2024".into(),
        "Adventure, Fantasy, Mystery, Drama, Slice of Life, Historical".into(),
    ]));
    novels.set_title(long.into());

    ui.set_page(PageKind::MangaTitle);
    take(shots, "long-manga-title.png");
    ui.set_page(PageKind::Novels);
    take(shots, "long-novel-title.png");
    ui.global::<BooksData>().set_add_catalog(false);

    let layout = ui.global::<ShellLayout>();

    for (edge, name) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);
        for (page, file) in [
            (PageKind::Manga, "manga"),
            (PageKind::MangaTitle, "manga-title"),
            (PageKind::Novels, "novel-title"),
            (PageKind::Books, "books"),
        ] {
            ui.set_page(page);
            take(shots, &format!("{name}-{file}.png"));
        }
        ui.set_page(PageKind::MangaTitle);
        shots.pump.step();
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(720.0, 400.0),
            delta_x: 0.0,
            delta_y: -10_000.0,
        });
        take(shots, &format!("{name}-manga-title-end.png"));
        manga.set_scroll(0.0);
    }
    layout.set_edge(NavigationEdge::Top);

    let failed = MangaImage {
        failed: true,
        width_ratio: 0.69,
        strip_height: 1.45,
        ..Default::default()
    };
    let good = MangaImage {
        artwork: reading_art(40),
        loaded: true,
        width_ratio: 2.0 / 3.0,
        ..Default::default()
    };

    ui.set_page(PageKind::MangaReader);
    reader.set_chrome(true);
    reader.set_menu(0);
    reader.set_controls(false);
    reader.set_title(long.into());
    reader.set_fit(0);
    reader.set_zoom(1.0);
    reader.set_mode(1);
    reader.set_spread(ModelRc::new(VecModel::from(vec![failed.clone()])));
    take(shots, "failed-page.png");
    reader.set_mode(2);
    reader.set_spread(ModelRc::new(VecModel::from(vec![good, failed.clone()])));
    take(shots, "failed-spread.png");
    reader.set_mode(0);
    reader.set_pages(ModelRc::new(VecModel::from(vec![failed])));
    reader.set_strip_length(1.45);
    take(shots, "failed-strip.png");
    reader.set_pages(ModelRc::default());
    reader.set_page_count(0);
    reader.set_problem("The chapter couldn’t be opened. Check your connection.".into());
    take(shots, "failed-chapter.png");
    reader.set_problem("".into());
    reader.set_page_count(5);
    reader.set_menu(2);
    take(shots, "layout-summary.png");
    reader.set_menu(0);

    let book = ui.global::<BookReaderData>();

    ui.set_page(PageKind::BookReader);
    ui.global::<crate::TtsData>().set_controls(false);
    book.set_title(long.into());
    book.set_place(long.into());
    take(shots, "long-book.png");
}

#[test]
#[ignore = "renders reading pages with synthetic artwork"]
fn review_reading_gallery() {
    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let (width, height) = dimensions.split_once('x').unwrap();

    reading_gallery(width.parse().unwrap(), height.parse().unwrap());
}

#[test]
fn manga_gestures_keep_swipes_wheel_seeking_and_previews_separate() {
    use std::{cell::RefCell, rc::Rc};

    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };

    use crate::{MangaReaderData, pages::manga_reader::dismiss_overlay};

    let (pump, ui, _context) = super::review_window(1440, 900);
    let data = ui.global::<MangaReaderData>();
    let turns = Rc::new(RefCell::new(Vec::new()));
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let log = turns.clone();

    data.on_turn(move |direction| log.borrow_mut().push(direction));

    let log = seeks.clone();

    data.on_seek(move |page| log.borrow_mut().push(page));
    data.set_chrome(true);
    data.set_mode(1);
    data.set_zoom(1.);
    data.set_page_count(28);
    ui.set_page(PageKind::MangaReader);
    pump.step();
    pump.step();

    let dispatch = |event| {
        ui.window().dispatch_event(event);
        pump.step();
    };
    let button = PointerEventButton::Left;

    let drag = |from, to| {
        dispatch(WindowEvent::PointerMoved { position: from });
        dispatch(WindowEvent::PointerPressed {
            position: from,
            button,
        });
        dispatch(WindowEvent::PointerMoved { position: to });
        dispatch(WindowEvent::PointerReleased {
            position: to,
            button,
        });
    };
    let left = LogicalPosition::new(300., 200.);
    let right = LogicalPosition::new(1000., 200.);

    drag(left, left);
    drag(right, left);
    drag(left, right);
    drag(left, LogicalPosition::new(305., 400.));
    data.set_rtl(true);
    dispatch(WindowEvent::PointerScrolled {
        position: left,
        delta_x: 0.,
        delta_y: -100.,
    });
    data.set_zoom(1.2);
    dispatch(WindowEvent::PointerScrolled {
        position: left,
        delta_x: 0.,
        delta_y: -100.,
    });

    assert_eq!(*turns.borrow(), [-1, 1, -1, -1]);

    let from = LogicalPosition::new(610., 876.);
    let to = LogicalPosition::new(860., 876.);

    dispatch(WindowEvent::PointerMoved { position: from });
    dispatch(WindowEvent::PointerPressed {
        position: from,
        button,
    });
    dispatch(WindowEvent::PointerMoved { position: to });

    assert!(data.get_preview() > 0);
    assert!(seeks.borrow().is_empty());
    assert!(dismiss_overlay(&data));

    dispatch(WindowEvent::PointerReleased {
        position: to,
        button,
    });

    assert!(seeks.borrow().is_empty());

    drag(from, to);

    assert_eq!(seeks.borrow().len(), 1);
    assert_eq!(data.get_preview(), -1);

    data.set_menu(1);

    assert!(dismiss_overlay(&data));
    assert_eq!(data.get_menu(), 0);
    assert!(!dismiss_overlay(&data));
}

#[test]
fn reader_animation_does_not_change_position_or_continue_at_rest() {
    use std::{cell::RefCell, rc::Rc};

    use crate::{BookParagraphData, BookReaderData, Motion, ShellLayout};

    let (pump, ui, _context) = super::review_window(1024, 640);
    let data = ui.global::<BookReaderData>();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = calls.clone();

    data.on_scrolled(move |_, block| recorded.borrow_mut().push(block));
    crate::pages::book_reader::set_book_appearance(&data, Default::default());
    data.set_scroll(false);
    data.set_blocks(ModelRc::new(VecModel::from(
        (0..50)
            .map(|index| BookParagraphData {
                text: format!(
                    "Paragraph {index}. The distant lights were just visible from the coast."
                )
                .into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_page(PageKind::BookReader);
    ui.global::<Motion>().set_live(true);

    let advance = |millis| {
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(millis));
        pump.step();
    };
    let turn = |serial| {
        data.set_direction(1);
        data.set_turn_serial(serial);
        pump.step();
        pump.step();
    };

    pump.step();
    advance(300);
    advance(1000);
    advance(1000);
    calls.borrow_mut().clear();
    turn(1);

    let moved = calls.borrow().clone();

    assert_eq!(moved.len(), 1);
    assert!(moved[0] > 0);
    assert!(ui.window().has_active_animations());

    advance(100);
    advance(650);
    data.set_chrome(false);
    advance(40);
    advance(650);

    assert_eq!(*calls.borrow(), moved);
    assert!(!ui.window().has_active_animations());

    ui.global::<ShellLayout>().set_reduced_motion(true);
    turn(2);

    assert_eq!(calls.borrow().len(), 2);
    assert!(!ui.window().has_active_animations());

    advance(1000);
    pump.clock.set(pump.clock.get() + Duration::from_secs(2));
    slint::platform::update_timers_and_animations();

    assert!(!pump.window.draw_if_needed(|_| {}));
}

#[test]
fn following_the_voice_and_scrolling_glide_without_moving_the_saved_position_twice() {
    use std::{cell::RefCell, rc::Rc};

    use crate::{BookParagraphData, BookReaderData, Motion, TtsData};

    let (pump, ui, _context) = super::review_window(1024, 640);
    let data = ui.global::<BookReaderData>();
    let speech = ui.global::<TtsData>();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = calls.clone();

    data.on_scrolled(move |_, block| recorded.borrow_mut().push(block));
    crate::pages::book_reader::set_book_appearance(&data, Default::default());
    data.set_scroll(true);
    data.set_section(0);
    data.set_blocks(ModelRc::new(VecModel::from(
        (0..50)
            .map(|index| BookParagraphData {
                text: format!("Paragraph {index}. The harbor lights went out one by one.").into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_page(PageKind::BookReader);
    ui.global::<Motion>().set_live(true);

    let advance = |millis| {
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(millis));
        pump.step();
    };
    let settle = || {
        for _ in 0..4 {
            advance(600);
        }
    };

    pump.step();
    settle();
    calls.borrow_mut().clear();
    data.set_direction(1);
    data.set_turn_serial(1);
    pump.step();
    pump.step();

    let turned = calls.borrow().clone();

    assert_eq!(turned.len(), 1);
    assert!(ui.window().has_active_animations());

    settle();

    assert_eq!(*calls.borrow(), turned);
    assert!(!ui.window().has_active_animations());

    speech.set_controls(true);
    speech.set_highlight(true);
    speech.set_follow(true);
    settle();
    calls.borrow_mut().clear();
    speech.set_section(0);
    speech.set_paragraph(40);
    speech.set_start(0);
    speech.set_end(9);
    pump.step();
    pump.step();

    let followed = calls.borrow().clone();

    assert_eq!(followed.len(), 1);
    assert!(followed[0] > turned[0]);
    assert!(ui.window().has_active_animations());

    settle();

    assert_eq!(*calls.borrow(), followed);
    assert!(!ui.window().has_active_animations());

    ui.global::<crate::ShellLayout>().set_reduced_motion(true);
    pump.step();
    speech.set_paragraph(10);
    pump.step();
    pump.step();

    assert_eq!(calls.borrow().len(), 2);
    assert!(!ui.window().has_active_animations());
}

#[test]
fn a_far_line_is_drawn_in_the_first_picture_after_a_jump() {
    use crate::{BookParagraphData, BookReaderData, TtsData};

    const LINES: i32 = 200;

    let (pump, ui, _context) = super::review_window(1024, 640);
    let data = ui.global::<BookReaderData>();
    let speech = ui.global::<TtsData>();

    crate::pages::book_reader::set_book_appearance(&data, Default::default());
    data.set_chrome(false);
    data.set_blocks(ModelRc::new(VecModel::from(
        (0..LINES)
            .map(|index| BookParagraphData {
                text: "H".repeat(1 + index as usize % 40).into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_page(PageKind::BookReader);
    ui.global::<crate::ShellLayout>().set_reduced_motion(true);

    let lines = || lines_of_ink(&pump.pixels.borrow(), pump.width, 0..640).len();
    let drawn_at_once = |what: &str| {
        pump.step();

        let first = lines();

        for _ in 0..4 {
            pump.step();
        }

        assert!(first > 5, "{first} lines after {what}");
        assert_eq!(first, lines(), "after {what}");
    };

    for scroll in [true, false] {
        data.set_scroll(scroll);
        for _ in 0..4 {
            pump.step();
        }

        for block in [LINES / 2, 0, LINES - 30, 3] {
            data.set_block(block);
            data.set_jump_serial(data.get_jump_serial() + 1);
            drawn_at_once(&format!("a jump to {block}"));
        }

        speech.set_follow(true);
        speech.set_section(data.get_section());
        for paragraph in [LINES / 2, 0, LINES - 30, 3] {
            speech.set_paragraph(paragraph);
            speech.set_start(0);
            speech.set_end(1);
            drawn_at_once(&format!("the voice went to {paragraph}"));
        }
        speech.set_paragraph(-1);
    }
}

struct Ink {
    height: usize,
    width: usize,
}

fn lines_of_ink(
    pixels: &[slint::Rgb8Pixel],
    width: usize,
    rows: std::ops::Range<usize>,
) -> Vec<Ink> {
    let mut lines: Vec<Ink> = Vec::new();
    let mut open = false;

    for row in rows {
        let pixels = &pixels[row * width..(row + 1) * width];
        let lit = |pixel: &slint::Rgb8Pixel| pixel.r > 120;

        let first = pixels.iter().position(lit);
        let last = pixels.iter().rposition(lit);

        let Some((first, last)) = first.zip(last) else {
            open = false;
            continue;
        };

        if !open {
            lines.push(Ink {
                height: 0,
                width: 0,
            });
        }

        let line = lines.last_mut().unwrap();

        line.height += 1;
        line.width = line.width.max(last + 1 - first);
        open = true;
    }

    lines
}

fn turn_pages(blocks: Vec<crate::BookParagraphData>) {
    use crate::BookReaderData;

    const HEIGHT: usize = 700;

    let (pump, ui, _context) = super::review_window(1440, HEIGHT as u32);
    let data = ui.global::<BookReaderData>();

    crate::pages::book_reader::set_book_appearance(&data, Default::default());
    data.set_scroll(false);
    data.set_chrome(false);
    data.set_measure(1200.0);
    data.set_blocks(ModelRc::new(VecModel::from(blocks)));
    ui.set_page(PageKind::BookReader);

    let mut serial = 0;

    for (size, spacing) in [(18.0, 1.6), (30.0, 1.4), (37.0, 1.8), (44.0, 2.0)] {
        data.set_font_size(size);
        data.set_line_height(spacing);
        data.set_block(0);
        data.set_jump_serial(data.get_jump_serial() + 1);
        for _ in 0..4 {
            pump.step();
        }

        let mut seen = lines_of_ink(&pump.pixels.borrow(), pump.width, 0..HEIGHT);

        let first_page = seen.len();
        let whole = seen[0].height;
        let letter = seen[0].width as f32;

        let advance = (seen[first_page - 1].width as f32 - letter) / (first_page - 1) as f32;

        serial += 1;
        data.set_direction(1);
        data.set_turn_serial(serial);
        for _ in 0..4 {
            pump.step();
        }

        seen.extend(lines_of_ink(&pump.pixels.borrow(), pump.width, 0..HEIGHT));

        let lengths: Vec<_> = seen
            .iter()
            .map(|line| ((line.width as f32 - letter) / advance).round() as usize)
            .collect();

        assert!(lengths.len() > 3, "{size} px shows {lengths:?}");

        let heights: Vec<_> = seen.iter().map(|line| line.height).collect();

        assert!(
            heights.iter().all(|height| height.abs_diff(whole) <= 1),
            "{size} px cuts a line in {heights:?}"
        );
        assert!(
            lengths.windows(2).all(|pair| pair[1] == pair[0] + 1),
            "{size} px loses or repeats a line in {lengths:?}"
        );

        serial += 1;
        data.set_direction(-1);
        data.set_turn_serial(serial);
        for _ in 0..4 {
            pump.step();
        }

        assert_eq!(
            lines_of_ink(&pump.pixels.borrow(), pump.width, 0..HEIGHT).len(),
            first_page
        );
    }
}

#[test]
fn a_page_turn_shows_every_line_whole_at_any_text_size() {
    turn_pages(
        (1..=24)
            .map(|length| crate::BookParagraphData {
                kind: 1,
                text: "H".repeat(length).into(),
                ..Default::default()
            })
            .collect(),
    );
}

#[test]
fn a_page_turn_inside_a_long_paragraph_neither_cuts_nor_repeats_a_line() {
    let lines: Vec<_> = (1..=60).map(|length| "H".repeat(length)).collect();

    turn_pages(vec![crate::BookParagraphData {
        text: lines.join("\n").into(),
        ..Default::default()
    }]);
}

#[test]
fn hiding_the_manga_bar_eases_the_page_to_its_new_size() {
    use crate::{MangaImage, MangaReaderData, Motion};

    const WIDTH: usize = 1440;
    const HEIGHT: usize = 900;

    let (pump, ui, _context) = super::review_window(WIDTH as u32, HEIGHT as u32);
    let data = ui.global::<MangaReaderData>();
    let white = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&[255; 40 * 60 * 4], 40, 60);

    data.set_chrome(true);
    data.set_mode(1);
    data.set_zoom(1.0);
    data.set_page_count(3);
    data.set_spread(ModelRc::new(VecModel::from(vec![MangaImage {
        artwork: Image::from_rgba8(white),
        loaded: true,
        width_ratio: 2.0 / 3.0,
        ..Default::default()
    }])));
    ui.set_page(PageKind::MangaReader);
    ui.global::<Motion>().set_live(true);

    let height = || {
        let pixels = pump.pixels.borrow();

        (0..HEIGHT)
            .filter(|row| pixels[row * WIDTH + WIDTH / 2].r > 200)
            .count()
    };
    let settle = || {
        for _ in 0..60 {
            pump.step();
        }
    };

    settle();

    let small = height();

    data.set_chrome(false);
    pump.step();

    let started = height();

    settle();

    let large = height();

    assert!(small.abs_diff(HEIGHT - 48) <= 1, "{small}");
    assert!(started < small + 16, "jumped from {small} to {started}");
    assert!(large.abs_diff(HEIGHT) <= 1, "{large}");
    assert!(!ui.window().has_active_animations());
}

#[test]
fn a_new_chapter_slides_forward_even_from_its_second_page() {
    use crate::{MangaImage, MangaReaderData, Motion};

    const WIDTH: usize = 1440;
    const ROW: usize = 400;

    let (pump, ui, _context) = super::review_window(WIDTH as u32, 900);
    let data = ui.global::<MangaReaderData>();
    let white = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&[255; 40 * 60 * 4], 40, 60);

    data.set_chrome(false);
    data.set_mode(1);
    data.set_zoom(1.0);
    data.set_chapter_index(4);
    data.set_page_count(9);
    data.set_page(1);
    data.set_spread(ModelRc::new(VecModel::from(vec![MangaImage {
        artwork: Image::from_rgba8(white),
        loaded: true,
        width_ratio: 2.0 / 3.0,
        ..Default::default()
    }])));
    ui.set_page(PageKind::MangaReader);
    ui.global::<Motion>().set_live(true);

    let left = || {
        let pixels = pump.pixels.borrow();

        (0..WIDTH)
            .position(|column| pixels[ROW * WIDTH + column].r > 200)
            .unwrap()
    };
    let settle = || {
        for _ in 0..60 {
            pump.step();
        }
    };

    settle();

    let rest = left();

    data.set_chapter_index(5);
    data.set_page(0);
    data.set_page_count(0);
    pump.step();
    data.set_page_count(7);
    pump.step();
    pump.step();

    assert!(left() > rest, "the next chapter comes in from the right");

    settle();

    assert_eq!(left(), rest);

    data.set_chapter_index(4);
    data.set_page_count(0);
    pump.step();
    data.set_page(8);
    data.set_page_count(9);
    pump.step();
    pump.step();

    assert!(left() < rest, "the previous chapter comes in from the left");
}

#[test]
fn a_page_that_fails_to_load_offers_to_try_again() {
    use std::{cell::RefCell, rc::Rc};

    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };

    use crate::{MangaImage, MangaReaderData};

    let (pump, ui, _context) = super::review_window(1440, 900);
    let data = ui.global::<MangaReaderData>();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let turns = Rc::new(RefCell::new(0));
    let log = commands.clone();
    let turned = turns.clone();

    data.on_command(move |command| log.borrow_mut().push(command));
    data.on_turn(move |_| *turned.borrow_mut() += 1);
    data.set_chrome(false);
    data.set_zoom(1.0);
    data.set_page_count(1);
    ui.set_page(PageKind::MangaReader);

    let press = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();
    };
    let failed = MangaImage {
        failed: true,
        width_ratio: 0.69,
        ..Default::default()
    };

    data.set_mode(1);
    data.set_spread(ModelRc::new(VecModel::from(vec![failed])));
    pump.step();
    pump.step();
    press(720.0, 465.0);

    assert_eq!(&*commands.borrow(), &["retry"]);

    data.set_page_count(0);
    data.set_spread(ModelRc::default());
    data.set_problem("The chapter couldn’t be opened.".into());
    pump.step();
    pump.step();
    press(720.0, 465.0);

    assert_eq!(&*commands.borrow(), &["retry", "retry"]);
    assert_eq!(*turns.borrow(), 0);
}

#[test]
fn a_reading_shelf_keeps_its_heading_clear_of_the_covers() {
    use crate::{HomeRail, NovelsData, Poster};

    const WIDTH: usize = 1440;

    let (pump, ui, _context) = super::review_window(WIDTH as u32, 900);
    let novels = ui.global::<NovelsData>();
    let white = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&[255; 40 * 60 * 4], 40, 60);

    novels.set_shelves(ModelRc::new(VecModel::from(vec![HomeRail {
        row: 1,
        title: "Continue reading".into(),
        posters: ModelRc::new(VecModel::from(vec![Poster {
            id: 1,
            title: "The Midnight Atlas".into(),
            cover: Image::from_rgba8(white),
            ..Default::default()
        }])),
        ..Default::default()
    }])));
    ui.set_page(PageKind::Novels);
    for _ in 0..8 {
        pump.step();
    }

    let pixels = pump.pixels.borrow();
    let column: Vec<_> = pixels
        .chunks(WIDTH)
        .flat_map(|row| row[..300].iter().copied())
        .collect();
    let lines = lines_of_ink(&column, 300, 100..900);
    let cover = lines.iter().position(|line| line.height > 150).unwrap();

    let heading = &lines[cover - 1];

    assert!(
        (12..30).contains(&heading.height),
        "the heading is {} px tall",
        heading.height
    );
}

fn show_chapters(pump: &Pump, ui: &AppWindow, count: i32) {
    let data = ui.global::<MangaData>();
    let rows = (0..count)
        .map(|index| MangaChapterRow {
            index,
            name: format!("Chapter {index}").into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    data.set_has_source(true);
    data.set_chapter_rows(ModelRc::new(VecModel::from(rows)));
    pump.pass(Duration::from_millis(900));
}

#[test]
fn a_shorter_chapter_list_brings_the_page_back_into_view() {
    let (pump, ui, _context) = super::review_window(1024, 640);
    let data = ui.global::<MangaData>();

    let scroll_to_the_end = || {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(500.0, 400.0),
            delta_x: 0.0,
            delta_y: -10_000.0,
        });
        pump.pass(Duration::from_millis(900));
    };

    ui.set_page(PageKind::MangaTitle);
    show_chapters(&pump, &ui, 40);
    scroll_to_the_end();

    let end_of_many = data.get_scroll();

    assert!(end_of_many < -640.0, "scrolled to {end_of_many}");

    show_chapters(&pump, &ui, 1);

    let end_of_one = data.get_scroll();

    assert!(
        end_of_one > end_of_many,
        "the page stayed at {end_of_one}, below its content"
    );

    scroll_to_the_end();

    assert_eq!(data.get_scroll(), end_of_one);
}

#[test]
fn a_restored_place_stays_while_the_page_is_still_filling() {
    const RESTORED: f32 = -900.0;

    let (pump, ui, _context) = super::review_window(1024, 640);
    let data = ui.global::<MangaData>();

    data.set_scroll(RESTORED);
    ui.set_page(PageKind::MangaTitle);

    for count in [6, 1, 40] {
        show_chapters(&pump, &ui, count);

        assert_eq!(data.get_scroll(), RESTORED, "with {count} chapters");
    }
}

#[test]
fn a_chosen_album_is_ringed_on_every_side() {
    const WIDTH: usize = 1440;
    const ADDED: i32 = 3;
    const AROUND: f32 = 20.0;

    let (pump, ui, _context) = super::review_window(WIDTH as u32, 900);
    let data = ui.global::<MusicData>();
    let focus = ui.global::<FocusState>();

    data.set_mode(MusicMode::Library);
    data.set_added(music_cards(&[music_card("Low Orbit", "Night Atlas", 0)]));
    ui.set_page(PageKind::Music);
    pump.pass(Duration::from_millis(900));

    let resting = pump.pixels.borrow().clone();
    let card = labelled(&ui, "Low Orbit Night Atlas");
    let half = card.width() / 2.0;

    let (middle, cover_middle) = (
        (card.min_x() + half) as usize,
        (card.min_y() + half) as usize,
    );
    let across = (card.min_x() - AROUND) as usize..(card.max_x() + AROUND) as usize;
    let down = (card.min_y() - AROUND) as usize..(card.max_y() + AROUND) as usize;

    focus.set_section(ui.global::<Ids>().get_music());
    focus.set_row(ADDED);
    focus.set_item(0);
    focus.set_index(0);
    focus.set_visible(true);
    pump.pass(Duration::from_millis(900));

    let ringed = pump.pixels.borrow();
    let changed = |x: usize, y: usize| resting[y * WIDTH + x] != ringed[y * WIDTH + x];
    let edges = |line: Vec<bool>| line.windows(2).filter(|pair| pair[1] && !pair[0]).count();

    assert_eq!(edges(down.map(|y| changed(middle, y)).collect()), 2);
    assert_eq!(edges(across.map(|x| changed(x, cover_middle)).collect()), 2);
}

#[test]
fn a_long_address_scrolls_inside_its_field() {
    const WIDTH: usize = 1440;

    let (pump, ui, _context) = super::review_window(WIDTH as u32, 900);
    let position = LogicalPosition::new(900.0, 210.0);
    let button = PointerEventButton::Left;
    let beside = || -> Vec<_> {
        let pixels = pump.pixels.borrow();

        (180..240)
            .flat_map(|y| (60..500).chain(1390..WIDTH).map(move |x| y * WIDTH + x))
            .map(|index| pixels[index])
            .collect()
    };

    ui.global::<BooksData>().set_add_catalog(true);
    ui.set_page(PageKind::Books);
    pump.pass(Duration::from_millis(900));
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.pass(Duration::from_millis(900));

    let resting = beside();

    for letter in "http://books.example/a/shelf/".repeat(8).chars() {
        let text = letter.to_string();

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    }
    pump.pass(Duration::from_millis(900));

    assert!(beside() == resting);
}
