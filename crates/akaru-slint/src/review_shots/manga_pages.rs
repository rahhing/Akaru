use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_app::{MangaChapter, MangaDirection, MangaMode, MangaReaderSettings, MangaSource};
use slint::{
    ComponentHandle, LogicalPosition, Model, PhysicalSize,
    platform::{PointerEventButton, WindowEvent},
};

use super::{Pump, review_window};
use crate::{
    AppWindow, MangaReaderData, Options, Session, navigation::Page,
    pages::manga_reader::ReaderRequest,
};

const PAGE: (u32, u32) = (70, 100);
const WIDE: (u32, u32) = (140, 100);
const TALL: (u32, u32) = (40, 240);

fn chapter(directory: &Path, name: &str, pages: &[(u32, u32)]) -> MangaChapter {
    let folder = directory.join(name);

    std::fs::create_dir(&folder).unwrap();

    for (index, (width, height)) in pages.iter().enumerate() {
        image::RgbaImage::from_pixel(*width, *height, image::Rgba([200, 200, 200, 255]))
            .save(folder.join(format!("{index:03}.png")))
            .unwrap();
    }

    MangaChapter {
        number: String::new(),
        title: name.to_owned(),
        language: String::new(),
        scanlator: String::new(),
        source: MangaSource::Local(folder),
    }
}

struct Reading {
    pump: Pump,
    ui: AppWindow,
    _session: Session,
    _context: slint::private_unstable_api::re_exports::SlintContext,
    _files: tempfile::TempDir,
}

impl Reading {
    fn start(settings: MangaReaderSettings, chapters: &[&[(u32, u32)]]) -> Self {
        let files = tempfile::tempdir().unwrap();
        let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
        let (pump, ui, context) = review_window(1440, 900);

        let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();
        let profile = session.app.active_profile().unwrap().id;
        let chapters: Arc<[_]> = chapters
            .iter()
            .enumerate()
            .map(|(index, pages)| chapter(files.path(), &format!("Part {}", index + 1), pages))
            .collect();

        session
            .runtime
            .block_on(session.app.set_manga_reader_settings(profile, settings))
            .unwrap();
        session.router.open(Page::MangaReader(ReaderRequest {
            title: "The Star Cartographer".into(),
            cover: None,
            target: None,
            chapters,
            index: 0,
            resume: true,
        }));

        let reading = Self {
            pump,
            ui,
            _session: session,
            _context: context,
            _files: files,
        };

        reading.wait("the first pages", |data| {
            data.get_page_count() > 0 && reading.loaded()
        });
        reading
    }

    fn data(&self) -> MangaReaderData<'_> {
        self.ui.global::<MangaReaderData>()
    }

    fn loaded(&self) -> bool {
        let data = self.data();

        data.get_spread().iter().all(|page| page.loaded)
            && data.get_pages().iter().take(3).all(|page| page.loaded)
    }

    fn wait(&self, what: &str, ready: impl Fn(&MangaReaderData<'_>) -> bool) {
        let started = Instant::now();

        while !ready(&self.data()) {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "Timed out waiting for {what}"
            );

            self.pump.step();
            std::thread::sleep(Duration::from_millis(5));
        }

        for _ in 0..4 {
            self.pump.step();
        }
    }

    fn click(&self, x: f32) {
        let position = LogicalPosition::new(x, 400.0);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.ui.window().dispatch_event(event);
        }

        for _ in 0..4 {
            self.pump.step();
        }
    }

    fn after(&self, x: f32) -> String {
        self.click(x);
        self.data().get_page_label().to_string()
    }
}

const LEFT: f32 = 200.0;
const RIGHT: f32 = 1240.0;

#[test]
fn a_new_reader_shows_two_pages_and_a_click_on_either_side_turns_them() {
    let reading = Reading::start(
        MangaReaderSettings::default(),
        &[&[PAGE, PAGE, PAGE, PAGE, WIDE, PAGE, PAGE], &[PAGE, PAGE]],
    );
    let data = reading.data();

    assert_eq!(data.get_mode(), 2);
    assert_eq!(data.get_chosen_mode(), 0);
    assert_eq!(data.get_page_label(), "1–2");
    assert_eq!(data.get_spread().row_count(), 2);

    assert_eq!(reading.after(LEFT), "1–2");
    assert_eq!(data.get_status(), "This is the first page.");
    assert_eq!(reading.after(RIGHT), "3–4");
    assert_eq!(data.get_status(), "");

    reading.wait("the wide page", |_| {
        reading.loaded() && data.get_spread().row_count() == 2
    });

    assert_eq!(reading.after(RIGHT), "5");
    assert_eq!(reading.after(RIGHT), "6–7");
    assert_eq!(reading.after(LEFT), "5");
    assert_eq!(reading.after(LEFT), "3–4");

    for _ in 0..3 {
        reading.click(RIGHT);
    }
    reading.wait("the next chapter", |data| {
        data.get_chapter_index() == 1 && data.get_page_count() == 2
    });

    assert_eq!(data.get_page_label(), "1–2");
}

#[test]
fn the_left_side_goes_on_when_a_title_reads_from_right_to_left() {
    let reading = Reading::start(
        MangaReaderSettings {
            direction: MangaDirection::RightToLeft,
            ..Default::default()
        },
        &[&[PAGE; 6]],
    );
    let data = reading.data();

    assert!(data.get_rtl());
    assert_eq!(reading.after(RIGHT), "1–2");
    assert_eq!(
        data.get_status(),
        "This is the first page. The next one is on the left."
    );
    assert_eq!(reading.after(LEFT), "3–4");
    assert_eq!(reading.after(LEFT), "5–6");
    assert_eq!(reading.after(RIGHT), "3–4");
}

#[test]
fn a_narrow_window_shows_one_page_and_widening_it_brings_the_second_back() {
    let reading = Reading::start(MangaReaderSettings::default(), &[&[PAGE; 6]]);
    let data = reading.data();

    reading.click(RIGHT);

    assert_eq!(data.get_page_label(), "3–4");

    reading.ui.window().set_size(PhysicalSize::new(900, 900));
    reading.wait("one page", |data| data.get_mode() == 1);

    assert_eq!(data.get_page_label(), "3");
    assert_eq!(data.get_spread().row_count(), 1);

    reading.ui.window().set_size(PhysicalSize::new(1440, 900));
    reading.wait("two pages", |data| data.get_mode() == 2);

    assert_eq!(data.get_page_label(), "3–4");
}

#[test]
fn tall_pages_become_a_strip_that_a_click_moves_by_a_screen() {
    let reading = Reading::start(MangaReaderSettings::default(), &[&[TALL; 4], &[PAGE, PAGE]]);
    let data = reading.data();

    reading.wait("the strip", |data| {
        data.get_mode() == 0 && data.get_pages().iter().all(|page| page.loaded)
    });

    assert!(!data.get_rtl());

    let mut labels = vec![data.get_page_label().to_string()];
    let mut clicks = 0;

    while data.get_chapter_index() == 0 {
        assert!(clicks < 60, "the strip never ends: {labels:?}");

        reading.click(RIGHT);
        clicks += 1;

        let label = data.get_page_label().to_string();

        if data.get_chapter_index() == 0 && labels.last() != Some(&label) {
            labels.push(label);
        }
    }

    assert_eq!(labels, ["1", "2", "3", "4"]);
    assert!(clicks > 20, "{clicks}");
}

#[test]
fn a_chosen_long_strip_of_normal_pages_moves_from_page_to_page() {
    let reading = Reading::start(
        MangaReaderSettings {
            mode: MangaMode::Strip,
            zoom: 60,
            ..Default::default()
        },
        &[&[PAGE; 6]],
    );
    let data = reading.data();

    assert_eq!(data.get_mode(), 0);
    assert_eq!(data.get_page_label(), "1");
    assert_eq!(reading.after(RIGHT), "2");
    assert_eq!(reading.after(RIGHT), "3");
    assert_eq!(reading.after(LEFT), "2");
    assert_eq!(reading.after(LEFT), "1");
    assert_eq!(reading.after(LEFT), "1");
}
