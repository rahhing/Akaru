use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use akaru_app::link::LinkPreferences;
use akaru_tts::{ModelId, ModelSpec, SpeechChunk, SpeechRequest, Synthesizer, TtsError};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET,
    listen::{BOOK, QuietVoice, put_voice_in_place, write_book},
    pair::pair_with_a_computer,
    runs_alone,
    speak::{MadeUpVoices, READ},
};
use crate::{BookReaderData, NoticeData, PageKind, TtsData, TtsPanel, navigation::Page};

const ALONE: &str = "host";
const HEART: &str = "Heart, English · American · Female";

struct CountedVoice(Arc<AtomicUsize>);

impl Synthesizer for CountedVoice {
    fn model(&self) -> &'static ModelSpec {
        QuietVoice.model()
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        self.0.fetch_add(1, Ordering::Relaxed);

        QuietVoice.synthesize(request)
    }
}

fn lend_a_voice(live: &Live) -> Arc<AtomicUsize> {
    let lines = Arc::default();
    let voice = CountedVoice(Arc::clone(&lines));

    put_voice_in_place(&akaru_app::data_directory().unwrap());
    live.session
        .runtime
        .block_on(live.stage.at_the_computer(async |computer| {
            let profile = computer.active_profile().unwrap().id;
            let preferences = LinkPreferences {
                host: true,
                ..computer.link_preferences().unwrap()
            };

            computer
                .set_link_preferences(profile, preferences)
                .await
                .unwrap();
            computer.speak_silently_with(Box::new(voice)).unwrap();
        }))
        .unwrap();

    lines
}

fn reads_with_the_voice_of_a_computer(size: PhysicalSize) {
    let live = Live::new(size);
    let speech = live.ui.global::<TtsData>();
    let reader = live.ui.global::<BookReaderData>();
    let shelf = live.folder.path().join("Books");
    let moves_on = || speech.get_playing() && !speech.get_preparing() && speech.get_start() > 10;

    std::fs::create_dir_all(&shelf).unwrap();
    write_book(&shelf.join(format!("{BOOK}.epub")), 12);
    live.app
        .offer_device_voices(Arc::new(MadeUpVoices::default()));
    live.session
        .runtime
        .block_on(live.app.add_library_root(shelf))
        .unwrap();

    pair_with_a_computer(&live);

    let lines = lend_a_voice(&live);

    live.press_named("Close");
    live.rest();
    live.session.router.open(Page::Books);
    live.until("the books", || live.ui.get_page() == PageKind::Books);
    live.rest();
    live.open_named(BOOK);
    live.until("the reader", || {
        live.ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > 5
    });
    live.rest();
    live.press_named("Read aloud");
    live.until("the computer", || speech.get_models().row_count() == 3);

    let computer = speech.get_models().row_data(2).unwrap();

    assert_eq!(speech.get_voice_name(), "Lark");
    assert!(computer.name.starts_with("Akaru on"));

    live.press_named(if size.width < 600 { "Voice" } else { "Lark" });
    live.until("the voices", || speech.get_panel() == TtsPanel::Voices);
    live.wait(READ);
    live.press_named("Models");
    live.until("the models", || speech.get_panel() == TtsPanel::Models);
    live.wait(READ);
    live.press_named(&computer.name);
    live.wait(READ);
    live.take("live", "host-models");
    live.press_named("Choose voice");
    live.until("the voices", || speech.get_panel() == TtsPanel::Voices);
    live.press_named(HEART);
    live.wait(READ);
    live.take("live", "host-voices");

    let settings = live.app.tts_settings().unwrap();

    assert_eq!(settings.model, Some(ModelId::Kokoro82m));
    assert!(settings.host.is_some());

    live.press_named("Start listening");
    live.until("the words to move on", moves_on);
    live.take("live", "host-reading");

    assert!(lines.load(Ordering::Relaxed) > 0);
    assert_eq!(live.app.tts_host_trouble(), None);

    live.session
        .runtime
        .block_on(
            live.stage
                .at_the_computer(async |computer| computer.close_link()),
        )
        .unwrap();
    live.wait(READ);

    let heard = lines.load(Ordering::Relaxed);

    live.press_named("Next sentence");
    live.until("the voice of the phone", || {
        live.app.tts_host_trouble().is_some() && moves_on()
    });
    live.until("the notice", || {
        live.ui
            .global::<NoticeData>()
            .get_toasts()
            .iter()
            .any(|toast| toast.heading.contains("reads on with its own voice"))
    });
    live.wait(super::MOVEMENT);
    live.take("live", "host-away");

    assert_eq!(lines.load(Ordering::Relaxed), heard);
    assert_eq!(live.app.tts_settings().unwrap(), settings);

    live.press_named("Stop reading aloud");
    live.until("the end", || !speech.get_controls());
}

#[test]
fn a_computer_reads_aloud_for_a_phone() {
    if runs_alone(ALONE, "a_computer_reads_aloud_for_a_phone") {
        reads_with_the_voice_of_a_computer(PHONE);
    }
}

#[test]
fn a_computer_reads_aloud_for_a_tablet() {
    if runs_alone(ALONE, "a_computer_reads_aloud_for_a_tablet") {
        reads_with_the_voice_of_a_computer(TABLET);
    }
}
