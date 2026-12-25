use std::{fs::File, io::Write, path::Path, time::Duration};

use akaru_app::TtsSettings;
use akaru_tts::{
    ModelId, ModelSpec, ModelStore, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming,
};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::{LAID_TABLET, Live, PHONE, TABLET, TURNED, runs_alone};
use crate::{BookReaderData, PageKind, TtsData, navigation::Page};

const ALONE: &str = "listen";
pub(super) const BOOK: &str = "The Island Beyond the Reef";
const RATE: u32 = 24_000;
const LETTER: Duration = Duration::from_millis(45);
const TURNED_PAGE: Duration = Duration::from_millis(700);
pub(super) const LINES: [&str; 8] = [
    "In the last hour before dawn the wind returned. It came in little breaths at first, just \
     enough to stir the canvas.",
    "Beyond the headland the lanterns burned yellow through the mist. One by one the lights \
     slipped out of view.",
    "The chart lay open on the deck. A thin blue line wound between the shoals and stopped just \
     short of the reef.",
    "For a long while the only sound was the sea.",
    "Then a bell rang twice in the distance. The crew turned to look at the empty horizon.",
    "Nobody had marked a bell on any chart of these waters.",
    "The helm was put over without a word. The bow came round slowly, as if it were listening \
     too.",
    "By sunrise the island had a shape, and by noon it had a name.",
];

struct QuietVoice;

impl Synthesizer for QuietVoice {
    fn model(&self) -> &'static ModelSpec {
        akaru_tts::model(ModelId::Kokoro82m)
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        let mut words = Vec::new();
        let mut at = 0;

        for word in request.text.split_inclusive(' ') {
            let end = at + word.len();

            words.push(WordTiming {
                text: at..at + word.trim_end().len(),
                start: LETTER * at as u32,
                end: LETTER * end as u32,
            });
            at = end;
        }

        let length = (LETTER * at as u32).as_secs_f32() * RATE as f32;

        Ok(SpeechChunk {
            samples: vec![0.0; length as usize],
            sample_rate: RATE,
            words,
        })
    }
}

fn put_voice_in_place(data: &Path) {
    let spec = akaru_tts::model(ModelId::Kokoro82m);
    let store = ModelStore::new(data.join("tts").join("models"));

    let folder = store.directory(spec.id);

    for file in spec.files {
        let path = folder.join(file.path);

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().set_len(file.bytes).unwrap();
    }
    std::fs::write(folder.join(".verified"), spec.revision).unwrap();
}

pub(super) fn write_book(path: &Path, times: usize) {
    let lines: String = LINES
        .iter()
        .cycle()
        .take(LINES.len() * times)
        .map(|line| format!("<p>{line}</p>"))
        .collect();
    let options = SimpleFileOptions::default();
    let mut archive = ZipWriter::new(File::create(path).unwrap());

    for (name, text) in [
        ("mimetype", "application/epub+zip".to_owned()),
        (
            "META-INF/container.xml",
            r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "package.opf",
            format!(r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:akaru:made-up</dc:identifier><dc:title>{BOOK}</dc:title><dc:language>en</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#),
        ),
        (
            "chapter.xhtml",
            format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{BOOK}</title></head><body><h2>The crossing</h2>{lines}</body></html>"#),
        ),
    ] {
        archive.start_file(name, options).unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
}

fn reads_from_the_tapped_line(size: PhysicalSize) {
    let live = Live::new(size);
    let speech = live.ui.global::<TtsData>();
    let reader = live.ui.global::<BookReaderData>();
    let shelf = live.folder.path().join("Books");

    std::fs::create_dir_all(&shelf).unwrap();
    write_book(&shelf.join(format!("{BOOK}.epub")), 1);
    put_voice_in_place(&akaru_app::data_directory().unwrap());
    live.app.speak_silently_with(Box::new(QuietVoice)).unwrap();
    live.session.runtime.block_on(async {
        live.app.add_library_root(shelf).await.unwrap();

        let profile = live.app.tracking().unwrap().profile_id().clone();

        live.app
            .set_tts_settings(
                profile,
                TtsSettings {
                    model: Some(ModelId::Kokoro82m),
                    ..TtsSettings::default()
                },
            )
            .await
            .unwrap();
    });

    live.start(Page::Books, PageKind::Books);
    live.take("live", "books");
    live.open_named(BOOK);
    live.until("the reader", || {
        live.ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > 5
    });
    live.rest();
    live.take("live", "reader");
    live.press_named("Read aloud");
    live.press_named("Heart, English · American · Female");
    live.take("live", "voices");
    live.press_named("Start listening");
    live.until("the voice", || speech.get_controls());
    live.wait(Duration::from_millis(900));
    live.take("live", "reading");

    let block = 2;
    let line = live.placed_text(LINES[block - 1]).unwrap();

    live.press(LogicalPoint::new(line.min_x() + 40.0, line.min_y() + 14.0));
    live.until("the tapped line", || speech.get_paragraph() == block as i32);
    if !speech.get_playing() {
        live.press_named("Play");
    }
    live.until("the words to move on", || {
        speech.get_playing() && !speech.get_preparing() && speech.get_start() > 10
    });
    live.take("live", "tapped-line");
    live.until("the next line", || {
        speech.get_paragraph() == block as i32 + 1
    });
    live.press_named("Pause");
    live.until("the pause", || !speech.get_playing());
    live.press_named("Stop reading aloud");
    live.until("the end", || !speech.get_controls());
    live.rest();
    live.press_named("Reader settings");
    live.until("the settings", || reader.get_options());
    live.wait(super::MOVEMENT);
    live.take("live", "book-settings");
    live.press_named("Scroll");
    live.until("one long page", || reader.get_scroll());
    live.press_named("Close");
    live.until("the settings to close", || !reader.get_options());
    live.rest();
    live.take("live", "book-scroll");
}

#[test]
fn read_aloud_starts_at_the_tapped_line_on_a_phone() {
    if runs_alone(ALONE, "read_aloud_starts_at_the_tapped_line_on_a_phone") {
        reads_from_the_tapped_line(PHONE);
    }
}

#[test]
fn read_aloud_starts_at_the_tapped_line_on_a_tablet() {
    if runs_alone(ALONE, "read_aloud_starts_at_the_tapped_line_on_a_tablet") {
        reads_from_the_tapped_line(TABLET);
    }
}

#[test]
fn read_aloud_starts_at_the_tapped_line_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "read_aloud_starts_at_the_tapped_line_on_a_laid_tablet",
    ) {
        reads_from_the_tapped_line(LAID_TABLET);
    }
}

fn a_book_keeps_its_place(size: PhysicalSize, turned: PhysicalSize) {
    let mut live = Live::new(size);

    let ui = live.ui.clone_strong();
    let reader = ui.global::<BookReaderData>();
    let shelf = live.folder.path().join("Books");

    std::fs::create_dir_all(&shelf).unwrap();
    write_book(&shelf.join(format!("{BOOK}.epub")), 12);
    live.session
        .runtime
        .block_on(live.app.add_library_root(shelf))
        .unwrap();

    live.start(Page::Books, PageKind::Books);
    live.open_named(BOOK);
    live.until("the reader", || {
        ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > LINES.len()
    });
    live.rest();

    for look in ["pages", "scroll"] {
        for _ in 0..3 {
            reader.invoke_action("next".into());
            live.wait(TURNED_PAGE);
        }

        let place = reader.get_block();

        assert!(place > 3, "{look}: {place}");

        for (step, size) in [turned, size, turned, size].into_iter().enumerate() {
            live.turn(size);
            live.rest();
            live.take("live", &format!("book-{look}-{step}"));

            assert_eq!(reader.get_block(), place, "{look} {size:?}");
        }

        if !reader.get_scroll() {
            live.press_named("Reader settings");
            live.press_named("Scroll");
            live.press_named("Close");
            live.until("one long page", || reader.get_scroll());
            live.rest();
        }
    }
}

#[test]
fn a_book_keeps_its_place_when_a_phone_is_turned() {
    if runs_alone(ALONE, "a_book_keeps_its_place_when_a_phone_is_turned") {
        a_book_keeps_its_place(PHONE, TURNED);
    }
}

#[test]
fn a_book_keeps_its_place_when_a_tablet_is_turned() {
    if runs_alone(ALONE, "a_book_keeps_its_place_when_a_tablet_is_turned") {
        a_book_keeps_its_place(TABLET, LAID_TABLET);
    }
}
