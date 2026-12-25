use std::{
    cell::RefCell,
    ops::Range,
    ptr::NonNull,
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use akaru_app::App;
use akaru_tts::{DeviceError, DeviceMark, DeviceSpeech, DeviceVoice, DeviceVoices, Grade, Hearing};
use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, available, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_avf_audio::{
    AVAudioBuffer, AVAudioPCMBuffer, AVSpeechBoundary, AVSpeechSynthesisMarker,
    AVSpeechSynthesisMarkerMark, AVSpeechSynthesisVoice, AVSpeechSynthesisVoiceGender,
    AVSpeechSynthesisVoiceQuality, AVSpeechSynthesisVoiceTraits, AVSpeechSynthesizer,
    AVSpeechSynthesizerDelegate, AVSpeechUtterance, AVSpeechUtteranceDefaultSpeechRate,
};
use objc2_foundation::{NSArray, NSLocale, NSObject, NSObjectProtocol, NSString};
use parking_lot::Mutex;

use crate::mobile::on_main_thread;

const NO_LOOP: i32 = -1;
const NO_SUCH_VOICE: i32 = -2;
const NOT_PCM: i32 = -3;
const READ_AND_SPEAK: &str =
    "Better voices can be downloaded in Settings › Accessibility › Read & Speak › Voices.";
const SPOKEN_CONTENT: &str =
    "Better voices can be downloaded in Settings › Accessibility › Spoken Content › Voices.";
const OLD_ROBOTS: [&str; 2] = [".eloquence.", "com.apple.speech.synthesis.voice."];

thread_local! {
    static SPEAKER: RefCell<Option<Speaker>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Line {
    hearing: Hearing,
    frame_bytes: Mutex<usize>,
    told: Mutex<Vec<(Range<usize>, usize)>>,
}

impl Line {
    fn hear(&self, buffer: &AVAudioBuffer) {
        let Some(buffer) = buffer.downcast_ref::<AVAudioPCMBuffer>() else {
            self.hearing
                .end(Err(DeviceError::Refused { code: NOT_PCM }));
            return;
        };
        let frames = unsafe { buffer.frameLength() } as usize;

        if frames == 0 {
            if self.hearing.has_sound() {
                self.hearing.end(Ok(()));
            }
            return;
        }

        let Some(sound) = Sound::of(buffer, frames) else {
            let format = unsafe { buffer.format().commonFormat() }.0 as i32;

            self.hearing.end(Err(DeviceError::Format { format }));
            return;
        };

        *self.frame_bytes.lock() = sound.frame_bytes;
        self.hearing.sound(sound.rate, sound.samples);
    }

    fn mark(&self, markers: &NSArray<AVSpeechSynthesisMarker>) {
        let words = markers.iter().filter_map(|marker| {
            let (kind, text, offset) =
                unsafe { (marker.mark(), marker.textRange(), marker.byteSampleOffset()) };

            (kind == AVSpeechSynthesisMarkerMark::Word)
                .then_some((text.location..text.location + text.length, offset))
        });

        self.told.lock().extend(words);
    }

    fn marks(&self) -> Vec<DeviceMark> {
        let frame_bytes = (*self.frame_bytes.lock()).max(1);

        self.told
            .lock()
            .iter()
            .map(|(text, offset)| DeviceMark {
                text: text.clone(),
                sample: offset / frame_bytes,
            })
            .collect()
    }

    #[cfg(staged)]
    fn tell(&self, speech: &DeviceSpeech, work: std::time::Duration) {
        let told = self.told.lock();

        eprintln!(
            "akaru-slint: a line of {:.2} s took {} ms, {} Hz, {} bytes a frame, {} samples, {} words, first {:?}, last {:?}",
            speech.samples.len() as f64 / f64::from(speech.sample_rate.max(1)),
            work.as_millis(),
            speech.sample_rate,
            self.frame_bytes.lock(),
            speech.samples.len(),
            told.len(),
            told.first(),
            told.last(),
        );
    }
}

struct Sound {
    rate: u32,
    frame_bytes: usize,
    samples: Vec<f32>,
}

impl Sound {
    fn of(buffer: &AVAudioPCMBuffer, frames: usize) -> Option<Self> {
        let rate = unsafe { buffer.format().sampleRate() } as u32;
        let stride = unsafe { buffer.stride() }.max(1);
        let floats = unsafe { first_channel(buffer.floatChannelData(), frames, stride) };
        let shorts = unsafe { first_channel(buffer.int16ChannelData(), frames, stride) };
        let longs = unsafe { first_channel(buffer.int32ChannelData(), frames, stride) };

        let (sample_bytes, samples) = if let Some(floats) = floats {
            (size_of::<f32>(), floats)
        } else if let Some(shorts) = shorts {
            let samples = shorts.iter().map(|sample| f32::from(*sample) / 32_768.0);

            (size_of::<i16>(), samples.collect())
        } else {
            let samples = longs?;
            let samples = samples
                .iter()
                .map(|sample| (f64::from(*sample) / 2_147_483_648.0) as f32);

            (size_of::<i32>(), samples.collect())
        };

        Some(Self {
            rate,
            frame_bytes: sample_bytes * stride,
            samples,
        })
    }
}

unsafe fn first_channel<T: Copy>(
    channels: *mut NonNull<T>,
    frames: usize,
    stride: usize,
) -> Option<Vec<T>> {
    let first = unsafe { NonNull::new(channels)?.read() };
    let samples = unsafe { slice::from_raw_parts(first.as_ptr(), (frames - 1) * stride + 1) };

    Some(samples.iter().step_by(stride).copied().collect())
}

#[derive(Default)]
struct Spoken(Mutex<Option<Arc<Line>>>);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = AnyThread]
    #[name = "AkaruSpeechListener"]
    #[ivars = Spoken]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl AVSpeechSynthesizerDelegate for Listener {
        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn finished(&self, _synthesizer: &AVSpeechSynthesizer, _utterance: &AVSpeechUtterance) {
            if let Some(line) = self.ivars().0.lock().take() {
                line.hearing.end_when_quiet();
            }
        }

        #[unsafe(method(speechSynthesizer:didCancelSpeechUtterance:))]
        fn cancelled(&self, _synthesizer: &AVSpeechSynthesizer, _utterance: &AVSpeechUtterance) {
            if let Some(line) = self.ivars().0.lock().take() {
                line.hearing.end_when_quiet();
            }
        }
    }
);

impl Listener {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Spoken::default());

        unsafe { msg_send![super(this), init] }
    }
}

struct Speaker {
    synthesizer: Retained<AVSpeechSynthesizer>,
    listener: Retained<Listener>,
}

impl Speaker {
    fn new() -> Self {
        let synthesizer = unsafe { AVSpeechSynthesizer::new() };
        let listener = Listener::new();

        unsafe { synthesizer.setDelegate(Some(ProtocolObject::from_ref(&*listener))) };

        Self {
            synthesizer,
            listener,
        }
    }

    fn speak(&self, line: &Arc<Line>, text: &str, voice: &str) -> Result<(), DeviceError> {
        let voice = NSString::from_str(voice);
        let voice = unsafe { AVSpeechSynthesisVoice::voiceWithIdentifier(&voice) }.ok_or(
            DeviceError::Refused {
                code: NO_SUCH_VOICE,
            },
        )?;
        let text = NSString::from_str(text);
        let utterance = unsafe { AVSpeechUtterance::speechUtteranceWithString(&text) };

        unsafe {
            utterance.setVoice(Some(&voice));
            utterance.setRate(AVSpeechUtteranceDefaultSpeechRate);
            utterance.setPreUtteranceDelay(0.0);
            utterance.setPostUtteranceDelay(0.0);
        }

        let sound = line.clone();
        let hear = RcBlock::new(move |buffer: NonNull<AVAudioBuffer>| {
            sound.hear(unsafe { buffer.as_ref() });
        });
        let words = line.clone();
        let mark = RcBlock::new(move |markers: NonNull<NSArray<AVSpeechSynthesisMarker>>| {
            words.mark(unsafe { markers.as_ref() });
        });

        self.listener.ivars().0.lock().replace(line.clone());
        unsafe {
            self.synthesizer
                .writeUtterance_toBufferCallback_toMarkerCallback(
                    &utterance,
                    RcBlock::as_ptr(&hear),
                    RcBlock::as_ptr(&mark),
                );
        }

        Ok(())
    }

    fn stop(&self) {
        unsafe {
            self.synthesizer
                .stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
        }
    }
}

struct Voices;

impl DeviceVoices for Voices {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        Ok(autoreleasepool(|_| {
            let english = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("en"));

            unsafe { AVSpeechSynthesisVoice::speechVoices() }
                .iter()
                .map(|voice| described(&voice, &english))
                .collect()
        }))
    }

    fn languages(&self) -> Vec<String> {
        NSLocale::preferredLanguages()
            .iter()
            .map(|language| language.to_string())
            .collect()
    }

    fn speak(
        &self,
        text: &str,
        voice: &str,
        cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        #[cfg(staged)]
        let begun = std::time::Instant::now();
        let line = Arc::new(Line::default());
        let (asked, text, voice) = (line.clone(), text.to_owned(), voice.to_owned());

        on_main_thread(move || {
            SPEAKER.with_borrow_mut(|speaker| {
                let speaker = speaker.get_or_insert_with(Speaker::new);

                if let Err(error) = speaker.speak(&asked, &text, &voice) {
                    asked.hearing.end(Err(error));
                }
            });
        })
        .map_err(|_| DeviceError::Refused { code: NO_LOOP })?;

        let speech = line.hearing.wait(cancelled);

        if cancelled.load(Ordering::Relaxed) || speech.is_err() {
            let _the_loop_is_over = on_main_thread(|| {
                SPEAKER.with_borrow(|speaker| {
                    if let Some(speaker) = speaker {
                        speaker.stop();
                    }
                });
            });
        }

        let speech = speech?;

        #[cfg(staged)]
        line.tell(&speech, begun.elapsed());

        Ok(DeviceSpeech {
            marks: line.marks(),
            ..speech
        })
    }

    fn more_voices(&self) -> &'static str {
        if available!(ios = 26.0) {
            READ_AND_SPEAK
        } else {
            SPOKEN_CONTENT
        }
    }

    fn rest(&self) {
        let _the_loop_is_over = on_main_thread(|| SPEAKER.set(None));
    }
}

fn described(voice: &AVSpeechSynthesisVoice, english: &NSLocale) -> DeviceVoice {
    let (id, name, tag, quality, gender, traits) = unsafe {
        (
            voice.identifier().to_string(),
            voice.name().to_string(),
            voice.language().to_string(),
            voice.quality(),
            voice.gender(),
            voice.voiceTraits(),
        )
    };
    let mut parts = tag.split(['-', '_']);

    let language = parts.next().unwrap_or_default();
    let region = parts.find(|part| matches!(part.len(), 2 | 3)).unwrap_or("");

    let language = english
        .localizedStringForLanguageCode(&NSString::from_str(language))
        .map_or_else(|| tag.clone(), |name| name.to_string());
    let region = english
        .localizedStringForCountryCode(&NSString::from_str(region))
        .map(|name| name.to_string())
        .unwrap_or_default();

    DeviceVoice {
        name: Some(name),
        language,
        region,
        gender: match gender {
            AVSpeechSynthesisVoiceGender::Female => "Female",
            AVSpeechSynthesisVoiceGender::Male => "Male",
            _ => "",
        },
        grade: match quality {
            _ if OLD_ROBOTS.iter().any(|robot| id.contains(robot)) => Grade::Robot,
            AVSpeechSynthesisVoiceQuality::Premium => Grade::Best,
            AVSpeechSynthesisVoiceQuality::Enhanced => Grade::Good,
            _ => Grade::Plain,
        },
        usual: false,
        joke: traits.contains(AVSpeechSynthesisVoiceTraits::IsNoveltyVoice),
        installed: true,
        sends_text_away: false,
        id,
        tag,
    }
}

pub fn offer(app: &App) {
    app.offer_device_voices(Arc::new(Voices));
}
