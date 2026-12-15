use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use super::Shots;
use crate::PageKind;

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

pub(super) fn review_manga(shots: &Shots) {
    use crate::{MangaData, MangaImage, MangaReaderData, MangaRow};

    let data = shots.ui.global::<MangaData>();
    let title = "The Star Cartographer";
    let cover = reading_art(90);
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
    shots.ui.set_menu_current(5);
    data.set_title("Manga".into());
    let mut banner = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 560);
    for (index, pixel) in banner.make_mut_slice().iter_mut().enumerate() {
        let x = index % 1200;
        *pixel = Rgba8Pixel::new((x / 8) as u8, 41, 100 + (x / 10) as u8, 255);
    }
    data.set_spotlight(crate::MangaSpotlight {
        index: 0,
        name: title.into(),
        detail: "Chapter 7 · Reading · 2024 · 12 chapters".into(),
        description:
            "An apprentice mapmaker charts a route through islands that only appear after dark."
                .into(),
        cover: cover.clone(),
        banner: Image::from_rgba8(banner),
        from_list: true,
    });
    let rows = vec![
        section("Continue reading"),
        item(title, "Chapter 7 · Reading", 90),
        item("Letters from Meridian", "Chapter 14 · Reading", 170),
        section("Local manga"),
        item("Cloudline Dispatch", "Local library", 50),
        section("Trending manga"),
        item("The Brass Observatory", "AniList", 120),
    ];
    data.set_banner(reading_art(90));
    crate::pages::manga::publish_rows(
        &data,
        &rows
            .into_iter()
            .map(|row| (row, String::new()))
            .collect::<Vec<_>>(),
        false,
    );
    shots.take("50-manga-home.png");

    shots.ui.set_page(PageKind::MangaTitle);
    data.set_title_page(true);
    data.set_title(title.into());
    data.set_cover(cover);
    data.set_detail("2024 · 12 chapters · 2 volumes".into());
    data.set_description(
        "An apprentice mapmaker charts a route through islands that only appear after dark.".into(),
    );
    data.set_can_read(true);
    data.set_providers(ModelRc::new(VecModel::from(vec!["Example Manga".into()])));
    data.set_languages(ModelRc::new(VecModel::from(vec![
        "All languages".into(),
        "English".into(),
    ])));
    data.set_scanlators(ModelRc::new(VecModel::from(vec![
        "All scanlators".into(),
        "Harbor Press".into(),
    ])));
    data.set_rows(ModelRc::new(VecModel::from(
        (5..=9)
            .rev()
            .map(|number| MangaRow {
                label: format!("Chapter {number}").into(),
                detail: "English · Harbor Press".into(),
                downloadable: true,
                completed: number <= 7,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    shots.take("51-manga-title.png");

    shots.ui.set_page(PageKind::MangaReader);

    let data = shots.ui.global::<MangaReaderData>();
    let pages: Vec<_> = (0..5)
        .map(|page| MangaImage {
            artwork: reading_art(page * 40),
            loaded: true,
            width_ratio: 2.0 / 3.0,
            strip_offset: f32::from(page) * 1.5,
            strip_height: 1.5,
        })
        .collect();

    data.set_chrome(true);
    data.set_gap(true);
    data.set_zoom(1.0);
    data.set_title(title.into());
    data.set_chapter("Chapter 8 · Uncharted waters".into());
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
        shots.take(file);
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
        shots.take(name);
    }
}

#[test]
fn compact_reader_headers_keep_settings_reachable_with_long_metadata() {
    use crate::{BookReaderData, MangaReaderData};
    use slint::{
        LogicalPosition, PhysicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    use std::{cell::RefCell, rc::Rc};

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
    books.set_contents(ModelRc::new(VecModel::from(vec![
        slint::SharedString::from("Part I"),
    ])));
    for (page, x, expected) in [
        (PageKind::MangaReader, 812., "controls"),
        (PageKind::BookReader, 944., "options"),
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
        let position = LogicalPosition::new(x, 28.);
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
fn reader_scrubbers_only_commit_on_release_and_respect_cancellation() {
    use crate::{BookReaderData, MangaReaderData};
    use slint::{
        LogicalPosition,
        platform::{PointerEventButton, WindowEvent},
    };
    use std::{cell::RefCell, rc::Rc};

    let (pump, ui, _context) = super::review_window(1440, 900);
    let commits = Rc::new(RefCell::new(Vec::new()));
    let manga = ui.global::<MangaReaderData>();
    let books = ui.global::<BookReaderData>();
    manga.set_chrome(true);
    manga.set_mode(1);
    manga.set_zoom(1.0);
    manga.set_page_count(20);
    books.set_contents(ModelRc::new(VecModel::from(
        (0..20)
            .map(|i| format!("Section {i}").into())
            .collect::<Vec<slint::SharedString>>(),
    )));
    let seeks = commits.clone();
    manga.on_seek(move |page| seeks.borrow_mut().push(page));
    let jumps = commits.clone();
    books.on_contents_selected(move |index| jumps.borrow_mut().push(index));
    crate::pages::book_reader::set_book_appearance(&books, Default::default());
    for (page, y) in [
        (PageKind::MangaReader, 865.0),
        (PageKind::BookReader, 870.0),
    ] {
        ui.set_page(page);
        pump.step();
        pump.step();
        let preview = || {
            if page == PageKind::MangaReader {
                manga.get_preview()
            } else {
                books.get_preview()
            }
        };
        for cancel in [true, false] {
            commits.borrow_mut().clear();
            let start = LogicalPosition::new(520.0, y);
            let end = LogicalPosition::new(920.0, y);
            let button = PointerEventButton::Left;
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: start });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position: start,
                button,
            });
            pump.step();
            let first = preview();
            assert!(first >= 0, "scrubber should show a preview on {page:?}");
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position: end });
            pump.step();
            let target = preview();
            assert!(target > first, "preview follows drag on {page:?}");
            assert!(commits.borrow().is_empty());
            if cancel {
                // Escape cancels a preview first, then closes settings. Only
                // a subsequent Escape reaches the reader exit path.
                if page == PageKind::MangaReader {
                    use crate::pages::manga_reader::dismiss_overlay;
                    manga.set_controls(true);
                    assert!(dismiss_overlay(&manga));
                    assert!(manga.get_controls());
                    assert!(dismiss_overlay(&manga));
                    assert!(!manga.get_controls());
                    assert!(!dismiss_overlay(&manga));
                } else {
                    use crate::pages::book_reader::dismiss_overlay;
                    books.set_options(true);
                    assert!(dismiss_overlay(&books));
                    assert!(books.get_options());
                    assert!(dismiss_overlay(&books));
                    assert!(!books.get_options());
                    assert!(!dismiss_overlay(&books));
                }
            }
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position: end,
                button,
            });
            pump.step();
            assert_eq!(preview(), -1);
            if cancel {
                assert!(commits.borrow().is_empty());
            } else {
                assert_eq!(&*commits.borrow(), &[target]);
            }
        }
    }
}
