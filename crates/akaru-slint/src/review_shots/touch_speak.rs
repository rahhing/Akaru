use std::{
    f32::consts::TAU,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use akaru_tts::{DeviceError, DeviceMark, DeviceSpeech, DeviceVoice, DeviceVoices, Grade, ModelId};
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET,
    listen::{BOOK, LINES},
    runs_alone,
};
use crate::{BookReaderData, PageKind, TtsData, TtsPanel, navigation::Page};

const ALONE: &str = "speak";
const SMALL_PHONE: PhysicalSize = PhysicalSize {
    width: 360,
    height: 740,
};
const RATE: u32 = 22_050;
const LETTER: usize = 2_000;
const READ: Duration = Duration::from_millis(900);

struct MadeUpVoices {
    has_an_engine: bool,
}

fn voice(id: &str, name: &str, tag: &str, language: &str, region: &str) -> DeviceVoice {
    DeviceVoice {
        id: id.into(),
        name: Some(name.into()),
        tag: tag.into(),
        language: language.into(),
        region: region.into(),
        installed: true,
        ..DeviceVoice::default()
    }
}

impl DeviceVoices for MadeUpVoices {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        if !self.has_an_engine {
            return Err(DeviceError::NoEngine);
        }

        Ok(vec![
            voice("wren", "Wren", "en-GB", "English", "United Kingdom"),
            DeviceVoice {
                grade: Grade::Best,
                gender: "Female",
                ..voice("lark", "Lark", "en-US", "English", "United States")
            },
            voice("finch", "Finch", "en-US", "English", "United States"),
            voice("amsel", "Amsel", "de-DE", "German", "Germany"),
            voice("uguisu", "Uguisu", "ja-JP", "Japanese", "Japan"),
            voice("trast", "Trast", "sv-SE", "Swedish", "Sweden"),
            DeviceVoice {
                sends_text_away: true,
                ..voice("cloud", "Cloud", "en-US", "English", "United States")
            },
            DeviceVoice {
                joke: true,
                ..voice("bubbles", "Bubbles", "en-US", "English", "United States")
            },
        ])
    }

    fn languages(&self) -> Vec<String> {
        vec!["en-GB".into(), "de-DE".into()]
    }

    fn speak(
        &self,
        text: &str,
        _voice: &str,
        _cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        let mut marks = Vec::new();
        let mut at = 0;

        for word in text.split_inclusive(' ') {
            let end = at + word.trim_end().encode_utf16().count();

            marks.push(DeviceMark {
                text: at..end,
                sample: at * LETTER,
            });
            at += word.encode_utf16().count();
        }

        let samples = (0..at * LETTER)
            .map(|sample| (sample as f32 * 180.0 * TAU / RATE as f32).sin() * 0.2)
            .collect();

        Ok(DeviceSpeech {
            samples,
            sample_rate: RATE,
            marks,
        })
    }

    fn more_voices(&self) -> &'static str {
        "Better voices can be downloaded in Settings › Accessibility › Read & Speak › Voices."
    }
}

fn open_a_book(size: PhysicalSize, has_an_engine: bool) -> Live {
    let live = Live::new(size);
    let reader = live.ui.global::<BookReaderData>();
    let shelf = live.folder.path().join("Books");

    std::fs::create_dir_all(&shelf).unwrap();
    super::listen::write_book(&shelf.join(format!("{BOOK}.epub")), 1);
    akaru_player::profile::play_silently();
    live.app
        .offer_device_voices(Arc::new(MadeUpVoices { has_an_engine }));
    live.session
        .runtime
        .block_on(live.app.add_library_root(shelf))
        .unwrap();

    live.start(Page::Books, PageKind::Books);
    live.open_named(BOOK);
    live.until("the reader", || {
        live.ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > 5
    });
    live.rest();
    drop(reader);

    live
}

fn speaks_at_once(size: PhysicalSize) {
    let live = open_a_book(size, true);
    let speech = live.ui.global::<TtsData>();
    let slim = size.width < 600;
    let stored = || {
        live.wait(READ);
        live.app.tts_settings().unwrap()
    };

    live.press_named("Read aloud");
    live.until("the buttons", || speech.get_controls());
    live.wait(READ);
    live.take("live", "speak-ready");

    assert_eq!(speech.get_panel(), TtsPanel::Closed);
    assert_eq!(speech.get_voice_name(), "Lark");
    assert_eq!(stored().model, Some(ModelId::Device));

    let block = 2;
    let line = live.placed_text(LINES[block - 1]).unwrap();

    live.press(LogicalPoint::new(line.min_x() + 40.0, line.min_y() + 14.0));
    live.until("the tapped line", || speech.get_paragraph() == block as i32);
    live.press_named("Play");
    live.until("the words to move on", || {
        speech.get_playing() && !speech.get_preparing() && speech.get_start() > 10
    });
    live.press_named("Pause");
    live.until("the pause", || !speech.get_playing());
    live.take("live", "speak-tapped-line");

    let printed = LINES[block - 1];
    let second = printed.find("One by one").unwrap() as i32;
    let word = &printed[speech.get_start() as usize..speech.get_end() as usize];

    assert_eq!(speech.get_paragraph(), block as i32);
    assert!(speech.get_start() < second);
    assert!(
        printed.split_whitespace().any(|part| part.contains(word)),
        "{word}"
    );

    live.press_named("Next sentence");
    live.until("the next sentence", || {
        speech.get_paragraph() == block as i32 && speech.get_start() >= second
    });
    live.press_named("Previous sentence");
    live.until("the sentence before", || {
        speech.get_paragraph() == block as i32 && speech.get_start() < second
    });
    live.press_named("Pause");
    live.until("the pause", || !speech.get_playing());

    live.press_named(if slim { "Voice" } else { "Lark" });
    live.until("the voices", || speech.get_panel() == TtsPanel::Voices);
    live.wait(READ);
    live.take("live", "speak-voices");

    assert_eq!(speech.get_model().voices.row_count(), 4);

    live.press_named("Voices in other languages");
    live.until("every voice", || speech.get_model().voices.row_count() == 6);
    live.press_named("Wren, English · United Kingdom");
    live.until("another voice", || speech.get_voice_name() == "Wren");
    live.press_named("Increase Reading speed");
    live.until("a quicker voice", || speech.get_speed() == "1.1×");
    live.take("live", "speak-another-voice");

    let settings = stored();

    assert_eq!(settings.voice, "wren");
    assert_eq!(settings.speed, 1.1);

    live.press_named("Start listening");
    live.until("the other voice", || {
        speech.get_playing() && !speech.get_preparing() && speech.get_start() > 0
    });

    live.press_named("Read aloud settings");
    live.until("the settings", || speech.get_panel() == TtsPanel::Settings);
    live.wait(READ);
    live.take("live", "speak-settings");
    live.open_named("Advanced");
    live.wait(READ);

    assert_eq!(speech.get_tuning().row_count(), 2);

    live.take("live", "speak-advanced");
    live.press_named("Compare models");
    live.until("the models", || speech.get_panel() == TtsPanel::Models);
    live.wait(READ);
    live.take("live", "speak-models");

    assert_eq!(speech.get_models().row_count(), 2);
    assert_eq!(speech.get_model().fit, "Recommended for this computer");

    live.press_named("Kokoro 82M");
    live.wait(READ);
    live.take("live", "speak-kokoro");
    live.press_named("Close");
    live.until("the sheet to close", || {
        speech.get_panel() == TtsPanel::Closed
    });
    live.press_named("Stop reading aloud");
    live.until("the end", || !speech.get_controls());
}

fn says_what_is_missing(size: PhysicalSize) {
    let live = open_a_book(size, false);
    let speech = live.ui.global::<TtsData>();

    live.press_named("Read aloud");
    live.until("the models", || speech.get_panel() == TtsPanel::Models);
    live.wait(READ);
    live.take("live", "speak-no-engine");

    assert!(!speech.get_controls());
    assert_eq!(speech.get_model().name, "Kokoro 82M");

    live.press_named("Voices of this device");
    live.wait(READ);
    live.take("live", "speak-no-engine-why");

    assert!(speech.get_model().issue.contains("Google Play"));
}

#[test]
fn the_device_reads_at_once_on_a_phone() {
    if runs_alone(ALONE, "the_device_reads_at_once_on_a_phone") {
        speaks_at_once(PHONE);
    }
}

#[test]
fn the_device_reads_at_once_on_a_small_phone() {
    if runs_alone(ALONE, "the_device_reads_at_once_on_a_small_phone") {
        speaks_at_once(SMALL_PHONE);
    }
}

#[test]
fn the_device_reads_at_once_on_a_tablet() {
    if runs_alone(ALONE, "the_device_reads_at_once_on_a_tablet") {
        speaks_at_once(TABLET);
    }
}

#[test]
fn the_device_reads_at_once_on_a_laid_tablet() {
    if runs_alone(ALONE, "the_device_reads_at_once_on_a_laid_tablet") {
        speaks_at_once(LAID_TABLET);
    }
}

#[test]
fn a_phone_without_an_engine_says_how_to_get_one() {
    if runs_alone(ALONE, "a_phone_without_an_engine_says_how_to_get_one") {
        says_what_is_missing(PHONE);
    }
}
