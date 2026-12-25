use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use akaru_app::App;
use akaru_tts::{
    DeviceError, DeviceSpeech, DeviceVoice, DeviceVoices, Hearing, marks_from_android,
    sound_from_android, voice_from_android, voices_once_loaded,
};
use jni::{
    Env,
    errors::Error,
    objects::{JByteArray, JClass, JObjectArray, JString},
    refs::Global,
};
use parking_lot::Mutex;

use super::java::{self, JavaError, SpeechEngine};

const START: Duration = Duration::from_secs(10);
const LOADING: Duration = Duration::from_secs(6);
const DONE: i32 = 0;
const STOPPED: i32 = 1;
const NOT_ACCEPTED: i32 = -1;
const JAVA_FAILED: i32 = -2;
const MORE_VOICES: &str = "More voices: search the settings of this device for “text-to-speech”.";

static NEXT: AtomicI64 = AtomicI64::new(1);
static STARTING: LazyLock<Mutex<HashMap<i64, mpsc::Sender<bool>>>> = LazyLock::new(Mutex::default);
static LINES: LazyLock<Mutex<HashMap<i64, Arc<Line>>>> = LazyLock::new(Mutex::default);

#[derive(Clone, Copy, Default)]
struct Format {
    rate: u32,
    encoding: i32,
    channels: usize,
}

#[derive(Default)]
struct Line {
    hearing: Hearing,
    format: Mutex<Format>,
    told: Mutex<Vec<[i32; 3]>>,
}

struct Expected(i64);

impl Drop for Expected {
    fn drop(&mut self) {
        LINES.lock().remove(&self.0);
    }
}

struct Engine {
    java: Global<SpeechEngine<'static>>,
    started: Instant,
    has_spoken: AtomicBool,
}

impl Engine {
    fn start() -> Result<Self, DeviceError> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let (sender, started) = mpsc::channel();

        STARTING.lock().insert(number, sender);

        let engine = java::call(|env, context| {
            let engine = SpeechEngine::new(env, context, number)?;

            env.new_global_ref(engine)
        })
        .map(|java| Self {
            java,
            started: Instant::now(),
            has_spoken: AtomicBool::new(false),
        });
        let works = started.recv_timeout(START).unwrap_or(false);

        STARTING.lock().remove(&number);

        let engine = engine.map_err(failed)?;

        if works {
            return Ok(engine);
        }

        let exists = java::call(|env, _| engine.java.exists(env)).map_err(failed)?;

        Err(if exists {
            DeviceError::NoAnswer
        } else {
            DeviceError::NoEngine
        })
    }

    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        let rows = java::call(|env, _| {
            let rows = self.java.list(env)?;

            if rows.is_null() {
                return Ok(None);
            }

            texts(env, &rows).map(Some)
        })
        .map_err(failed)?
        .ok_or(DeviceError::NoAnswer)?;

        Ok(rows
            .iter()
            .filter_map(|row| voice_from_android(row))
            .collect())
    }

    fn voices_once_loaded(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        let patience = LOADING.saturating_sub(self.started.elapsed());

        voices_once_loaded(patience, || self.voices())
    }

    fn speak(
        &self,
        text: &str,
        voice: &str,
        cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let line = Arc::new(Line::default());

        LINES.lock().insert(number, line.clone());

        let _expected = Expected(number);
        let accepted = java::call(|env, _| {
            let voice = JString::new(env, voice)?;
            let text = JString::new(env, text)?;

            self.java.speak(env, number, &voice, &text)
        })
        .map_err(failed)?;

        if !accepted {
            return Err(DeviceError::Refused { code: NOT_ACCEPTED });
        }

        let speech = if self.has_spoken.load(Ordering::Relaxed) {
            line.hearing.wait(cancelled)
        } else {
            line.hearing.wait_for_the_first_line(cancelled)
        };

        if speech
            .as_ref()
            .is_ok_and(|speech| !speech.samples.is_empty())
        {
            self.has_spoken.store(true, Ordering::Relaxed);
        }

        if cancelled.load(Ordering::Relaxed) || speech.is_err() {
            java::tell(|env, _| self.java.stop(env));
        }

        let marks = marks_from_android(&line.told.lock(), text.encode_utf16().count());

        Ok(DeviceSpeech { marks, ..speech? })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        java::tell(|env, _| self.java.close(env));
    }
}

fn failed(error: JavaError) -> DeviceError {
    eprintln!(
        "akaru-slint: the voices of this device: {error}: {:?}",
        std::error::Error::source(&error)
    );

    DeviceError::Refused { code: JAVA_FAILED }
}

fn texts(env: &mut Env<'_>, texts: &JObjectArray<'_, JString<'_>>) -> Result<Vec<String>, Error> {
    (0..texts.len(env)?)
        .map(|place| {
            env.with_local_frame(4, |env| texts.get_element(env, place)?.try_to_string(env))
        })
        .collect()
}

#[derive(Default)]
struct Voices {
    engine: Mutex<Option<Engine>>,
}

impl Voices {
    fn with_engine<T>(
        &self,
        work: impl Fn(&Engine) -> Result<T, DeviceError>,
    ) -> Result<T, DeviceError> {
        let mut slot = self.engine.lock();

        if let Some(engine) = slot.as_ref() {
            match work(engine) {
                Err(
                    DeviceError::Refused {
                        code: NOT_ACCEPTED | JAVA_FAILED,
                    }
                    | DeviceError::NoAnswer,
                ) => {}
                answer => return answer,
            }
        }

        *slot = None;
        work(slot.insert(Engine::start()?))
    }
}

impl DeviceVoices for Voices {
    fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
        self.with_engine(Engine::voices_once_loaded)
    }

    fn languages(&self) -> Vec<String> {
        java::call(|env, _| {
            let languages = SpeechEngine::languages(env)?;

            texts(env, &languages)
        })
        .unwrap_or_default()
    }

    fn speak(
        &self,
        text: &str,
        voice: &str,
        cancelled: &AtomicBool,
    ) -> Result<DeviceSpeech, DeviceError> {
        self.with_engine(|engine| engine.speak(text, voice, cancelled))
    }

    fn more_voices(&self) -> &'static str {
        MORE_VOICES
    }

    fn rest(&self) {
        *self.engine.lock() = None;
    }
}

pub fn offer(app: &App) {
    app.offer_device_voices(Arc::new(Voices::default()));
}

fn line(number: i64) -> Option<Arc<Line>> {
    LINES.lock().get(&number).cloned()
}

pub fn heard_start(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    engine: i64,
    works: bool,
) -> Result<(), Error> {
    if let Some(sender) = STARTING.lock().remove(&engine) {
        let _nobody_waits = sender.send(works);
    }

    Ok(())
}

pub fn heard_format(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    number: i64,
    rate: i32,
    encoding: i32,
    channels: i32,
) -> Result<(), Error> {
    if let Some(line) = line(number) {
        *line.format.lock() = Format {
            rate: rate.unsigned_abs(),
            encoding,
            channels: channels.unsigned_abs() as usize,
        };
    }

    Ok(())
}

pub fn heard_sound(
    env: &mut Env<'_>,
    _class: JClass<'_>,
    number: i64,
    sound: JByteArray<'_>,
) -> Result<(), Error> {
    let Some(line) = line(number) else {
        return Ok(());
    };
    let format = *line.format.lock();
    let bytes = env.convert_byte_array(&sound)?;

    match sound_from_android(format.encoding, format.channels, &bytes) {
        Ok(samples) => line.hearing.sound(format.rate, samples),
        Err(error) => line.hearing.end(Err(error)),
    }

    Ok(())
}

pub fn heard_word(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    number: i64,
    first: i32,
    second: i32,
    third: i32,
) -> Result<(), Error> {
    if let Some(line) = line(number) {
        line.told.lock().push([first, second, third]);
    }

    Ok(())
}

pub fn heard_end(
    _env: &mut Env<'_>,
    _class: JClass<'_>,
    number: i64,
    code: i32,
) -> Result<(), Error> {
    if let Some(line) = line(number) {
        line.hearing.end(match code {
            DONE | STOPPED => Ok(()),
            code => Err(DeviceError::Refused { code }),
        });
    }

    Ok(())
}
