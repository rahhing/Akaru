use std::{
    cell::Cell,
    f32::consts::TAU,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;

use super::{
    Cast, DeviceError, DeviceMark, DeviceSpeech, DeviceVoice, DeviceVoices, Grade, Hearing,
    Speaker, TriedVoices, choose, marks_from_android, resample::resample, speaker::deliver,
    stand_ins, voices_once_loaded,
};
use crate::{Correction, SPEECH_RATE, Script, SpeechChunk, SpeechRequest, Synthesizer, TtsError};

const RATE: u32 = 22_050;
const HOP: usize = RATE as usize / 100;

fn voice(id: &str, tag: &str, grade: Grade) -> DeviceVoice {
    DeviceVoice {
        id: id.into(),
        name: Some(id.to_uppercase()),
        tag: tag.into(),
        language: tag[..2].into(),
        region: tag[3..].into(),
        grade,
        installed: true,
        ..DeviceVoice::default()
    }
}

fn languages(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}

fn order(cast: &Cast) -> Vec<&str> {
    cast.voices.iter().map(|voice| voice.id.as_str()).collect()
}

fn hum(frames: usize) -> Vec<f32> {
    (0..frames * HOP)
        .map(|i| 0.3 * (i as f32 / RATE as f32 * TAU * 180.0).sin())
        .collect()
}

fn mark(text: std::ops::Range<usize>, frame: usize) -> DeviceMark {
    DeviceMark {
        text,
        sample: frame * HOP,
    }
}

fn tenths(time: Duration) -> u128 {
    (time.as_millis() + 5) / 10 * 10
}

fn printed(source: &str, marks: Vec<DeviceMark>, samples: Vec<f32>) -> Vec<(String, u128, u128)> {
    let script = Script::new(source, &[]);
    let speech = DeviceSpeech {
        samples,
        sample_rate: RATE,
        marks,
    };

    deliver(speech, source, &script, 1.0)
        .unwrap()
        .words
        .into_iter()
        .map(|word| {
            (
                source[word.text].to_owned(),
                tenths(word.start),
                tenths(word.end),
            )
        })
        .collect()
}

#[test]
fn only_voices_that_keep_the_text_on_the_device_are_offered() {
    let refused = [
        DeviceVoice {
            sends_text_away: true,
            ..voice("cloud", "en-US", Grade::Best)
        },
        DeviceVoice {
            joke: true,
            ..voice("bells", "en-US", Grade::Best)
        },
        DeviceVoice {
            installed: false,
            ..voice("missing", "en-US", Grade::Best)
        },
    ];
    let voices = refused
        .into_iter()
        .chain([voice("here", "en-US", Grade::Plain)])
        .collect();

    assert_eq!(order(&Cast::of(voices, &languages(&["en"]))), ["here"]);
}

#[test]
fn the_best_voice_in_the_language_of_the_book_comes_first() {
    let voices = || {
        vec![
            voice("nora", "nb-NO", Grade::Best),
            voice("ava", "en-US", Grade::Best),
            voice("samantha", "en-US", Grade::Plain),
            voice("daniel", "en-GB", Grade::Plain),
            voice("rocko", "en-US", Grade::Robot),
            voice("kyoko", "ja-JP", Grade::Plain),
            voice("otoya", "ja-JP", Grade::Good),
            voice("anna", "de-DE", Grade::Plain),
        ]
    };

    let japanese = Cast::of(voices(), &languages(&["ja", "en", "de-DE"]));
    let british = Cast::of(voices(), &languages(&["en", "en", "en-GB"]));

    assert_eq!(
        order(&japanese),
        [
            "otoya", "kyoko", "ava", "samantha", "daniel", "rocko", "anna", "nora"
        ]
    );
    assert_eq!(japanese.familiar, 7);
    assert_eq!(order(&british)[..4], ["ava", "daniel", "samantha", "rocko"]);
}

#[test]
fn a_voice_without_a_name_gets_a_number_and_real_voices_replace_the_usual_one() {
    let nameless = |id: &str, usual| DeviceVoice {
        name: None,
        usual,
        ..voice(id, "en-US", Grade::Good)
    };
    let cast = Cast::of(
        vec![
            nameless("b", false),
            nameless("a", false),
            nameless("language", true),
            DeviceVoice {
                name: None,
                usual: true,
                ..voice("only-this", "en-GB", Grade::Plain)
            },
        ],
        &languages(&["en"]),
    );

    assert_eq!(
        cast.voices
            .iter()
            .map(|voice| (voice.id.as_str(), voice.name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("a", "Voice 1"),
            ("b", "Voice 2"),
            ("only-this", "Usual voice")
        ]
    );
}

#[test]
fn an_engine_that_still_loads_its_voices_is_asked_again() {
    let away = || DeviceVoice {
        sends_text_away: true,
        ..voice("cloud", "en-US", Grade::Best)
    };
    let asked = Cell::new(0);
    let patience = Duration::from_secs(20);

    let loading = voices_once_loaded(patience, || {
        asked.set(asked.get() + 1);
        Ok(if asked.get() < 3 {
            vec![away()]
        } else {
            vec![away(), voice("lark", "en-US", Grade::Plain)]
        })
    });

    assert_eq!(loading.unwrap().len(), 2);
    assert_eq!(asked.get(), 3);

    let without_a_voice = voices_once_loaded(Duration::ZERO, || {
        asked.set(asked.get() + 1);
        Ok(vec![away()])
    });

    assert_eq!(without_a_voice.unwrap().len(), 1);
    assert_eq!(asked.get(), 4);

    let refused = voices_once_loaded(patience, || Err(DeviceError::NoEngine));

    assert!(matches!(refused, Err(DeviceError::NoEngine)));
}

#[test]
fn a_chosen_voice_stays_unless_it_can_not_read_the_book() {
    let cast = Cast::of(
        vec![
            voice("ava", "en-US", Grade::Best),
            voice("daniel", "en-GB", Grade::Plain),
            voice("kyoko", "ja-JP", Grade::Plain),
        ],
        &languages(&["en", "ja"]),
    );
    let tried = TriedVoices::default();

    let chosen = |wanted, language| {
        choose(&cast.voices, wanted, language, &tried).map(|index| cast.voices[index].id.as_str())
    };

    assert_eq!(chosen("daniel", Some("en")), Some("daniel"));
    assert_eq!(chosen("daniel", None), Some("daniel"));
    assert_eq!(chosen("daniel", Some("ja")), Some("kyoko"));
    assert_eq!(chosen("daniel", Some("ko")), Some("daniel"));
    assert_eq!(chosen("gone", Some("en")), Some("ava"));
    assert_eq!(chosen("", Some("ko")), Some("ava"));
    assert_eq!(choose(&[], "ava", Some("en"), &tried), None);
}

#[test]
fn spoken_words_light_up_what_is_printed() {
    let source = "Dr. Vahl saw 21 ships.";
    let spoken = "Doctor Vahl saw twenty one ships.";

    assert_eq!(Script::new(source, &[]).text(), spoken);

    let marks = [
        (0..6, 0),
        (7..11, 40),
        (12..15, 80),
        (16..22, 100),
        (23..26, 130),
        (27..32, 150),
    ]
    .map(|(text, frame)| mark(text, frame))
    .to_vec();

    assert_eq!(
        printed(source, marks, hum(200)),
        [
            ("Dr.".into(), 0, 400),
            ("Vahl".into(), 400, 800),
            ("saw".into(), 800, 1000),
            ("21".into(), 1000, 1500),
            ("ships".into(), 1500, 2000),
        ]
    );
}

#[test]
fn words_written_without_spaces_light_up_one_by_one() {
    let source = "𠮷野さん、海へ行く。";
    let words = printed(
        source,
        vec![mark(0..5, 0), mark(6..8, 80), mark(8..10, 130)],
        hum(200),
    );

    assert_eq!(Script::new(source, &[]).text(), source);
    assert_eq!(
        words
            .iter()
            .map(|(word, ..)| word.as_str())
            .collect::<Vec<_>>(),
        ["𠮷野さん", "海へ", "行く"]
    );
}

#[test]
fn a_word_goes_dark_in_a_long_pause_and_stays_lit_in_a_short_one() {
    let pause = |frames: usize| [hum(50), vec![0.0; frames * HOP], hum(50)].concat();
    let marks = |frames: usize| vec![mark(0..4, 0), mark(6..10, 50 + frames)];

    let long = printed("Wait, then.", marks(40), pause(40));
    let short = printed("Wait, then.", marks(10), pause(10));

    assert_eq!(long[0].2, 500);
    assert_eq!(long[1].1, 900);
    assert_eq!(short[0].2, 600);
}

#[test]
fn marks_that_can_not_be_right_are_replaced_by_the_length_of_the_words() {
    let source = "The harbour lights burned yellow.";
    let ranges = [0..3, 4..11, 12..18, 19..25, 26..32];
    let marks = |frames: [usize; 5]| {
        ranges
            .iter()
            .cloned()
            .zip(frames)
            .map(|(text, frame)| mark(text, frame))
            .collect::<Vec<_>>()
    };

    let right = printed(source, marks([0, 20, 70, 110, 155]), hum(200));
    let guessed = printed(source, Vec::new(), hum(200));

    assert_eq!(right[4].1, 1550);
    assert_eq!(guessed.len(), 5);
    for wrong in [
        [0, 0, 0, 0, 0],
        [0, 40, 140, 220, 310],
        [0, 10, 35, 55, 77],
        [0, 70, 20, 110, 155],
    ] {
        assert_eq!(
            printed(source, marks(wrong), hum(200)),
            guessed,
            "{wrong:?}"
        );
    }
}

#[test]
fn both_orders_in_which_android_tells_a_word_are_understood() {
    let expected = [(0..2, 359), (3..6, 3359), (7..11, 4199)]
        .map(|(text, sample)| DeviceMark { text, sample });

    assert_eq!(
        marks_from_android(&[[359, 0, 2], [3359, 3, 6], [4199, 7, 11]], 20),
        expected
    );
    assert_eq!(
        marks_from_android(&[[0, 2, 359], [3, 6, 3359], [7, 11, 4199]], 20),
        expected
    );
    assert!(marks_from_android(&[[5, 90, 95]], 20).is_empty());
    assert!(marks_from_android(&[[-1, -1, -1]], 20).is_empty());
}

#[test]
fn another_rate_keeps_length_and_pitch_and_adds_nothing() {
    for from in [16_000, 22_050, 44_100, 48_000] {
        let input = (0..from)
            .map(|i| 0.5 * (i as f32 / from as f32 * TAU * 1_000.0).sin())
            .collect::<Vec<_>>();
        let output = resample(input, from, SPEECH_RATE);
        let furthest = output[2_000..22_000]
            .iter()
            .enumerate()
            .map(|(i, sample)| {
                let place = (i + 2_000) as f32 / SPEECH_RATE as f32;

                (sample - 0.5 * (place * TAU * 1_000.0).sin()).abs()
            })
            .fold(0.0, f32::max);

        assert_eq!(output.len(), SPEECH_RATE as usize, "{from}");
        assert!(furthest < 0.002, "{from}: {furthest}");
    }

    let high = (0..48_000)
        .map(|i| (i as f32 / 48_000.0 * TAU * 15_000.0).sin())
        .collect::<Vec<_>>();
    let loudest = resample(high, 48_000, SPEECH_RATE)[2_000..22_000]
        .iter()
        .fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));

    assert!(loudest < 0.01, "{loudest}");
}

#[test]
fn speed_moves_the_words_with_the_sound() {
    let source = "Wait, then.";
    let script = Script::new(source, &[]);
    let speech = DeviceSpeech {
        samples: hum(200),
        sample_rate: RATE,
        marks: vec![mark(0..4, 0), mark(6..10, 100)],
    };

    let chunk = deliver(speech, source, &script, 2.0).unwrap();

    assert_eq!(chunk.sample_rate, SPEECH_RATE);
    assert_eq!(chunk.samples.len().div_ceil(1_000), 24);
    assert_eq!(tenths(chunk.words[1].start), 500);
}

#[test]
fn waiting_ends_with_the_speech_with_a_refusal_or_when_nothing_comes() {
    let never = AtomicBool::new(false);
    let hearing = Arc::new(Hearing::default());
    let voice = hearing.clone();

    let speaking = thread::spawn(move || {
        voice.sound(RATE, [0.1, 0.2]);
        voice.marks([mark(0..2, 0)]);
        voice.sound(RATE, [0.3]);
        voice.end(Ok(()));
        voice.end(Err(DeviceError::Refused { code: -4 }));
    });
    let speech = hearing.wait(&never).unwrap();

    speaking.join().unwrap();

    assert_eq!(speech.samples, [0.1, 0.2, 0.3]);
    assert_eq!(speech.marks.len(), 1);

    let refused = Hearing::default();

    refused.end(Err(DeviceError::Refused { code: -4 }));

    assert_eq!(refused.wait(&never), Err(DeviceError::Refused { code: -4 }));

    let quiet = Hearing::default();

    quiet.sound(RATE, [0.1]);
    quiet.end_when_quiet();

    assert_eq!(quiet.wait(&never).unwrap().samples, [0.1]);

    let cut_off = Hearing::default();

    cut_off.sound(RATE, [0.1]);

    assert_eq!(
        cut_off
            .wait_for(&never, Duration::from_millis(50))
            .unwrap()
            .samples,
        [0.1]
    );

    let began = Instant::now();
    let silent = Hearing::default().wait_for(&never, Duration::from_millis(50));

    assert_eq!(silent, Err(DeviceError::NoAnswer));
    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!(
        Hearing::default().wait(&AtomicBool::new(true)),
        Ok(DeviceSpeech::default())
    );
}

#[derive(Default)]
struct Listening {
    asked: Mutex<Vec<String>>,
    rested: AtomicBool,
}

impl DeviceVoices for Listening {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        Ok(vec![
            voice("ava", "en-US", Grade::Best),
            voice("anna", "de-DE", Grade::Plain),
            DeviceVoice {
                sends_text_away: true,
                ..voice("cloud", "en-US", Grade::Best)
            },
        ])
    }

    fn languages(&self) -> Vec<String> {
        languages(&["en-US"])
    }

    fn speak(
        &self,
        text: &str,
        _voice: &str,
        _cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        self.asked.lock().push(text.to_owned());

        Ok(DeviceSpeech {
            samples: hum(30),
            sample_rate: RATE,
            marks: Vec::new(),
        })
    }

    fn rest(&self) {
        self.rested.store(true, Ordering::Relaxed);
    }
}

#[test]
fn the_reader_s_corrections_reach_the_device_and_only_english_becomes_words() {
    let device = Arc::new(Listening::default());
    let speaker = Speaker::new(device.clone(), Arc::default()).unwrap();
    let ask = |text: &str, voice: &str| {
        speaker.synthesize(&SpeechRequest {
            corrections: [Correction {
                written: "Vahl".into(),
                spoken: "Vaal".into(),
            }]
            .into(),
            ..SpeechRequest::new(text, voice)
        })
    };

    ask("Vahl counted 3 ships…", "ava").unwrap();
    ask("Vahl zählte 3 Schiffe…", "anna").unwrap();

    let nothing = ask("* * *", "ava").unwrap();

    assert_eq!(
        *device.asked.lock(),
        ["Vaal counted three ships.", "Vaal zählte 3 Schiffe."]
    );
    assert_eq!(nothing.sample_rate, SPEECH_RATE);
    assert!(nothing.samples.iter().all(|sample| *sample == 0.0));
    assert!(matches!(
        ask("Vahl.", "cloud"),
        Err(TtsError::UnknownVoice { .. })
    ));
    assert_eq!(device.asked.lock().len(), 2);

    drop(speaker);

    assert!(device.rested.load(Ordering::Relaxed));
}

struct Moody {
    asked: Mutex<Vec<String>>,
    refusing: Mutex<Vec<&'static str>>,
    silent: Vec<&'static str>,
}

impl Moody {
    fn that_refuse(voices: &[&'static str]) -> Self {
        Self {
            asked: Mutex::default(),
            refusing: Mutex::new(voices.to_vec()),
            silent: Vec::new(),
        }
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock())
    }
}

impl DeviceVoices for Moody {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        Ok(vec![
            voice("a", "en-US", Grade::Good),
            voice("b", "en-US", Grade::Good),
            voice("c", "en-GB", Grade::Good),
            voice("d", "en-GB", Grade::Plain),
            voice("e", "de-DE", Grade::Best),
        ])
    }

    fn languages(&self) -> Vec<String> {
        languages(&["en-US"])
    }

    fn speak(
        &self,
        _text: &str,
        voice: &str,
        _cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        self.asked.lock().push(voice.to_owned());

        if self.refusing.lock().contains(&voice) {
            return Err(DeviceError::Refused { code: -4 });
        }
        if self.silent.contains(&voice) {
            return Err(DeviceError::NoAnswer);
        }

        Ok(DeviceSpeech {
            samples: hum(30),
            sample_rate: RATE,
            marks: Vec::new(),
        })
    }
}

fn read(speaker: &Speaker, voice: &str, others: &[String]) -> Result<SpeechChunk, TtsError> {
    speaker.synthesize(&SpeechRequest {
        stand_ins: others.into(),
        ..SpeechRequest::new("The lamp was cold.", voice)
    })
}

fn is_a_refusal(answer: &Result<SpeechChunk, TtsError>) -> bool {
    matches!(
        answer,
        Err(TtsError::Device(DeviceError::Refused { code: -4 }))
    )
}

#[test]
fn the_next_best_voice_reads_when_the_one_akaru_chose_refuses() {
    let device = Arc::new(Moody::that_refuse(&["a", "b"]));
    let tried = Arc::new(TriedVoices::default());

    let speaker = Speaker::new(device.clone(), tried.clone()).unwrap();
    let cast = Cast::of(device.voices().unwrap(), &device.languages());

    let others = stand_ins(&cast.voices, "a", &tried);

    assert_eq!(others, ["b", "c"]);

    let first = read(&speaker, "a", &others);
    let asked_first = device.asked();
    let second = read(&speaker, "a", &others);
    let asked_second = device.asked();

    assert!(!first.unwrap().samples.is_empty());
    assert!(second.is_ok());
    assert_eq!(asked_first, ["a", "b", "c"]);
    assert_eq!(asked_second, ["c"]);
    assert!(tried.refused("a") && tried.refused("b") && !tried.refused("c"));

    let next = choose(&cast.voices, "", Some("en"), &tried).unwrap();

    assert_eq!(cast.voices[next].id, "c");
    assert_eq!(stand_ins(&cast.voices, "c", &tried), ["d"]);
}

#[test]
fn a_voice_that_stays_silent_is_passed_over_like_one_that_refuses() {
    let device = Arc::new(Moody {
        silent: vec!["b"],
        ..Moody::that_refuse(&["a"])
    });
    let tried = Arc::new(TriedVoices::default());

    let speaker = Speaker::new(device.clone(), tried.clone()).unwrap();
    let others = ["b".to_owned(), "c".to_owned()];

    let answer = read(&speaker, "a", &others);

    assert!(answer.is_ok());
    assert_eq!(device.asked(), ["a", "b", "c"]);
    assert!(tried.refused("b"));
}

#[test]
fn three_voices_are_tried_and_no_more() {
    let device = Arc::new(Moody::that_refuse(&["a", "b", "c", "d"]));
    let tried = Arc::new(TriedVoices::default());

    let speaker = Speaker::new(device.clone(), tried.clone()).unwrap();
    let cast = Cast::of(device.voices().unwrap(), &device.languages());

    let answer = read(&speaker, "a", &stand_ins(&cast.voices, "a", &tried));

    assert!(is_a_refusal(&answer));
    assert_eq!(device.asked(), ["a", "b", "c"]);
}

#[test]
fn a_picked_voice_is_never_replaced_and_may_try_again() {
    let device = Arc::new(Moody::that_refuse(&["a"]));
    let speaker = Speaker::new(device.clone(), Arc::default()).unwrap();

    let at_first = read(&speaker, "a", &[]);

    device.refusing.lock().clear();

    let later = read(&speaker, "a", &[]);

    assert!(is_a_refusal(&at_first));
    assert!(later.is_ok());
    assert_eq!(device.asked(), ["a", "a"]);
}

#[test]
fn a_voice_that_has_spoken_is_not_replaced_in_the_middle_of_a_book() {
    let device = Arc::new(Moody::that_refuse(&[]));
    let speaker = Speaker::new(device.clone(), Arc::default()).unwrap();
    let others = ["b".to_owned()];

    let first = read(&speaker, "a", &others);

    device.refusing.lock().push("a");

    let second = read(&speaker, "a", &others);

    assert!(first.is_ok());
    assert!(is_a_refusal(&second));
    assert_eq!(device.asked(), ["a", "a"]);
}
