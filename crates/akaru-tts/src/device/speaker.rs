use std::{
    collections::HashMap,
    iter,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use parking_lot::Mutex;

use super::{
    DeviceError, DeviceSpeech, DeviceVoice, DeviceVoices, SPEC, TriedVoices, cast, marks, resample,
};
use crate::{
    Language, ModelId, ModelSpec, SPEECH_RATE, Script, SpeechChunk, SpeechRequest, Synthesizer,
    TtsError, delivery, speech::SILENT_LINE, tempo,
};

const RATES: std::ops::RangeInclusive<u32> = 8_000..=96_000;
const SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=2.0;

pub struct Speaker {
    device: Arc<dyn DeviceVoices>,
    tried: Arc<TriedVoices>,
    tags: Mutex<HashMap<String, String>>,
}

impl Speaker {
    pub fn new(
        device: Arc<dyn DeviceVoices>,
        tried: Arc<TriedVoices>,
    ) -> Result<Self, DeviceError> {
        let tags = Mutex::new(tags(device.as_ref())?);

        Ok(Self {
            device,
            tried,
            tags,
        })
    }

    fn tag(&self, voice: &str) -> Result<String, TtsError> {
        if let Some(tag) = self.tags.lock().get(voice) {
            return Ok(tag.clone());
        }

        let known = tags(self.device.as_ref())?;
        let tag = known.get(voice).cloned();

        *self.tags.lock() = known;
        tag.ok_or_else(|| TtsError::UnknownVoice {
            model: ModelId::Device,
            voice: voice.to_owned(),
        })
    }

    fn say(
        &self,
        request: &SpeechRequest,
        voice: &str,
        cancelled: &AtomicBool,
    ) -> Result<SpeechChunk, TtsError> {
        let script = script(request, &self.tag(voice)?);

        if script.is_silent() {
            return Ok(SpeechChunk::silence(SPEECH_RATE, SILENT_LINE));
        }

        let speech = self.device.speak(script.text(), voice, cancelled)?;

        if cancelled.load(Ordering::Relaxed) {
            return Err(TtsError::Cancelled);
        }
        if speech.samples.is_empty() {
            return Ok(SpeechChunk::silence(SPEECH_RATE, SILENT_LINE));
        }
        self.tried.spoke(voice);

        Ok(deliver(speech, &request.text, &script, request.speed)?)
    }

    fn candidates<'a>(&self, request: &'a SpeechRequest) -> Vec<&'a str> {
        let all = iter::once(&request.voice)
            .chain(request.stand_ins.iter())
            .map(String::as_str);
        let willing = all
            .clone()
            .filter(|voice| !self.tried.refused(voice))
            .collect::<Vec<_>>();

        if willing.is_empty() {
            all.collect()
        } else {
            willing
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.device.rest();
    }
}

fn tags(device: &dyn DeviceVoices) -> Result<HashMap<String, String>, DeviceError> {
    Ok(device
        .voices()?
        .into_iter()
        .filter(DeviceVoice::is_usable)
        .map(|voice| (voice.id, voice.tag))
        .collect())
}

fn script(request: &SpeechRequest, tag: &str) -> Script {
    let reads_letters_of_another_language =
        Language::of(&request.text) == Language::English && !cast::speaks(tag, "en");

    if reads_letters_of_another_language {
        Script::in_another_language(&request.text, &request.corrections)
    } else {
        Script::new(&request.text, &request.corrections)
    }
}

pub(super) fn deliver(
    speech: DeviceSpeech,
    source: &str,
    script: &Script,
    speed: f32,
) -> Result<SpeechChunk, DeviceError> {
    let DeviceSpeech {
        samples,
        sample_rate,
        marks,
    } = speech;

    if !RATES.contains(&sample_rate) {
        return Err(DeviceError::Rate { rate: sample_rate });
    }

    let words = marks::words(source, script, &marks, &samples, sample_rate);
    let mut chunk = SpeechChunk {
        samples: resample::resample(samples, sample_rate, SPEECH_RATE),
        sample_rate: SPEECH_RATE,
        words,
    };

    delivery::trim_edges(&mut chunk);
    chunk.samples = tempo::stretch(chunk.samples, SPEECH_RATE, speed);
    for word in &mut chunk.words {
        word.start = word.start.div_f32(speed);
        word.end = word.end.div_f32(speed);
    }

    Ok(chunk)
}

impl Synthesizer for Speaker {
    fn model(&self) -> &'static ModelSpec {
        &SPEC
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        self.synthesize_with_progress(request, &AtomicBool::new(false), &mut |_| {})
    }

    fn synthesize_with_progress(
        &self,
        request: &SpeechRequest,
        cancelled: &AtomicBool,
        _prefix: &mut dyn FnMut(&SpeechChunk),
    ) -> Result<SpeechChunk, TtsError> {
        let speed = request.speed;

        if !SPEEDS.contains(&speed) {
            return Err(DeviceError::Speed { speed }.into());
        }

        let mut refusal = DeviceError::NoAnswer;

        for voice in self.candidates(request) {
            match self.say(request, voice, cancelled) {
                Err(TtsError::Device(
                    error @ (DeviceError::Refused { .. } | DeviceError::NoAnswer),
                )) if !self.tried.has_spoken(voice) => {
                    self.tried.refuse(voice);
                    refusal = error;
                }
                answer => return answer,
            }
        }

        Err(refusal.into())
    }
}
