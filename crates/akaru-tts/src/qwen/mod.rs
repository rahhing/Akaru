pub(crate) mod catalog;
mod checkpoint;
#[cfg(target_arch = "x86_64")]
mod crew;
mod decoder;
mod gpu;
#[cfg(target_arch = "x86_64")]
mod packed;
mod sampling;
#[cfg(target_arch = "x86_64")]
mod stack;
#[cfg(target_arch = "x86_64")]
mod swift;
mod talker;
mod text;
mod transformer;
#[cfg(target_arch = "x86_64")]
mod waveform;

#[cfg(test)]
mod tests;

use std::{fs, io, path::Path, sync::atomic::AtomicBool, time::Duration};

use candle_core::{DType, Device};
use candle_nn::VarBuilder;
use serde::de::DeserializeOwned;

pub use self::gpu::GpuError;
use self::{
    decoder::Decoder,
    sampling::Sampling,
    talker::{Order, Talker},
    text::Tokenizer,
};
use crate::{
    Accelerator, Language, ModelSpec, Script, SpeechChunk, SpeechRequest, Synthesizer, TtsError,
    VoiceSpec, WordTiming,
    delivery::{self, Expected, Fault},
    speech::SILENT_LINE,
    tempo,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Qwen generation cancelled")]
    Cancelled,
    #[error("Qwen model file could not be read")]
    File(#[from] io::Error),
    #[error("invalid Qwen configuration in {file}")]
    Config {
        file: &'static str,
        source: serde_json::Error,
    },
    #[error("invalid Qwen BPE merge on line {line}")]
    Merge { line: usize },
    #[error("Qwen token splitting failed")]
    Tokenization(#[from] fancy_regex::Error),
    #[error("Qwen tensor operation failed: {0}")]
    Tensor(#[from] candle_core::Error),
    #[error("Qwen does not have a token for language {0}")]
    Language(&'static str),
    #[error("Qwen does not have a token for speaker {0}")]
    Speaker(&'static str),
    #[error("Qwen prompt has too many tokens ({0})")]
    PromptLength(usize),
    #[error("Qwen checkpoint has an invalid header")]
    CheckpointHeader,
    #[error("Qwen checkpoint has no usable parameter {0}")]
    Parameter(String),
    #[error(transparent)]
    Gpu(#[from] gpu::GpuError),
    #[error("invalid Qwen playback speed {0}")]
    Speed(f32),
}

fn read_config<T: DeserializeOwned>(directory: &Path, file: &'static str) -> Result<T, Error> {
    let bytes = fs::read(directory.join(file))?;

    serde_json::from_slice(&bytes).map_err(|source| Error::Config { file, source })
}

fn weights(directory: &Path, dtype: DType, device: &Device) -> Result<VarBuilder<'static>, Error> {
    let data = fs::read(directory.join("model.safetensors"))?;

    Ok(VarBuilder::from_buffered_safetensors(data, dtype, device)?)
}

struct Qwen {
    spec: &'static ModelSpec,
    tokenizer: Tokenizer,
    talker: Talker,
    decoder: Decoder,
}

pub(crate) fn load(
    spec: &'static ModelSpec,
    directory: &Path,
    accelerator: Accelerator,
) -> Result<Box<dyn Synthesizer>, TtsError> {
    let device = if cfg!(feature = "cuda") {
        Device::new_cuda(0).unwrap_or(Device::Cpu)
    } else if cfg!(feature = "metal") {
        Device::new_metal(0).unwrap_or(Device::Cpu)
    } else {
        Device::Cpu
    };
    let tokenizer = Tokenizer::load(directory)?;
    let parts = decoder::Parts::open(directory)?;

    let talker = Talker::load(directory, &parts, accelerator, &device)?;
    let decoder = Decoder::load(&parts, talker.card(), &device)?;

    Ok(Box::new(Qwen {
        spec,
        tokenizer,
        talker,
        decoder,
    }))
}

impl Synthesizer for Qwen {
    fn model(&self) -> &'static ModelSpec {
        self.spec
    }

    fn graphics_card(&self) -> Option<&str> {
        self.talker.device_name()
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        self.synthesize_with_progress(request, &AtomicBool::new(false), &mut |_| {})
    }

    fn synthesize_with_progress(
        &self,
        request: &SpeechRequest,
        cancelled: &AtomicBool,
        prefix: &mut dyn FnMut(&SpeechChunk),
    ) -> Result<SpeechChunk, TtsError> {
        let voice = self
            .spec
            .voice(&request.voice)
            .ok_or_else(|| TtsError::UnknownVoice {
                model: self.spec.id,
                voice: request.voice.clone(),
            })?;

        validate(request.speed)?;

        let rate = self.decoder.sample_rate;
        let mut whole = SpeechChunk {
            sample_rate: rate,
            ..SpeechChunk::default()
        };
        let mut start = 0;

        while start < request.text.len() {
            let source = passage(&request.text[start..]);
            let script = Script::new(source, &request.corrections);

            if script.is_silent() {
                if !source.trim().is_empty() {
                    whole
                        .samples
                        .extend(SpeechChunk::silence(rate, SILENT_LINE).samples);
                }
                start += source.len();
                continue;
            }

            let expected = Expected::of(&script);
            let line = Line {
                voice,
                expected,
                ids: self.tokenizer.encode(script.text())?,
                script,
                speed: request.speed,
                early: request.early && expected.usual > LONG_LINE,
                start,
            };
            let spoken =
                self.speak(&line, &whole, cancelled, prefix)
                    .map_err(|error| match error {
                        Error::Cancelled => TtsError::Cancelled,
                        error => TtsError::Qwen(error),
                    })?;

            whole = line.join(&whole, &spoken, None);
            start += source.len();
        }

        Ok(whole)
    }
}

fn validate(speed: f32) -> Result<(), Error> {
    if !(0.5..=2.0).contains(&speed) {
        return Err(Error::Speed(speed));
    }
    Ok(())
}

const HOLDBACK: f32 = 0.12;
const LONG_LINE: f32 = 2.7;
const FRAMES_PER_SECOND: f32 = 12.5;

const CALM: [Manner; 3] = [
    Manner {
        semantic: Sampling {
            temperature: 0.6,
            top_k: 50,
            top_p: 0.9,
            penalty: 1.05,
        },
        acoustic: Sampling {
            temperature: 0.7,
            top_k: 50,
            top_p: 0.9,
            penalty: 1.0,
        },
    },
    Manner {
        semantic: Sampling {
            temperature: 0.4,
            top_k: 20,
            top_p: 0.8,
            penalty: 1.05,
        },
        acoustic: Sampling {
            temperature: 0.5,
            top_k: 20,
            top_p: 0.8,
            penalty: 1.0,
        },
    },
    Manner {
        semantic: Sampling {
            temperature: 0.75,
            top_k: 50,
            top_p: 0.85,
            penalty: 1.1,
        },
        acoustic: Sampling {
            temperature: 0.6,
            top_k: 50,
            top_p: 0.85,
            penalty: 1.0,
        },
    },
];

#[derive(Clone, Copy)]
struct Manner {
    semantic: Sampling,
    acoustic: Sampling,
}

struct Line<'a> {
    voice: &'a VoiceSpec,
    script: Script,
    ids: Vec<u32>,
    expected: Expected,
    speed: f32,
    early: bool,
    start: usize,
}

struct Attempt {
    samples: Vec<f32>,
    fault: Option<Fault>,
    released: bool,
}

impl Attempt {
    fn accept(&mut self, samples: Vec<f32>, fault: Option<Fault>) -> bool {
        if self.released {
            if samples.len() > self.samples.len() {
                self.samples = samples;
            }
            return true;
        }
        self.samples = samples;
        self.fault = fault;
        fault.is_none()
    }
}

impl Line<'_> {
    fn join(&self, before: &SpeechChunk, spoken: &[f32], unfinished: Option<f64>) -> SpeechChunk {
        let rate = before.sample_rate;
        let samples = tempo::stretch(spoken.to_vec(), rate, self.speed);
        let offset = Duration::from_secs_f64(before.samples.len() as f64 / f64::from(rate));

        let kept = if unfinished.is_some() {
            samples
                .len()
                .saturating_sub((rate as f32 * HOLDBACK / self.speed) as usize)
        } else {
            samples.len()
        };
        let mut chunk = before.clone();

        chunk.words.extend(
            delivery::timings(&self.script, &samples, rate, unfinished)
                .into_iter()
                .map(|word| WordTiming {
                    text: self.start + word.text.start..self.start + word.text.end,
                    start: offset + word.start,
                    end: offset + word.end,
                }),
        );
        chunk.samples.extend_from_slice(&samples[..kept]);
        chunk
    }
}

impl Qwen {
    fn speak(
        &self,
        line: &Line<'_>,
        before: &SpeechChunk,
        cancelled: &AtomicBool,
        prefix: &mut dyn FnMut(&SpeechChunk),
    ) -> Result<Vec<f32>, Error> {
        let mut best: Option<Attempt> = None;

        for (index, manner) in CALM.iter().enumerate() {
            let attempt =
                self.attempt(line, *manner, index as u32, before, cancelled, &mut *prefix)?;
            let done = attempt.fault.is_none() || attempt.released;
            let weight = |attempt: &Attempt| attempt.fault.map_or(0.0, Fault::weight);

            if best
                .as_ref()
                .is_none_or(|best| weight(&attempt) < weight(best))
            {
                best = Some(attempt);
            }
            if done {
                break;
            }
        }
        Ok(best.map(|attempt| attempt.samples).unwrap_or_default())
    }

    fn attempt(
        &self,
        line: &Line<'_>,
        manner: Manner,
        index: u32,
        before: &SpeechChunk,
        cancelled: &AtomicBool,
        prefix: &mut dyn FnMut(&SpeechChunk),
    ) -> Result<Attempt, Error> {
        let rate = self.decoder.sample_rate;
        let order = Order {
            ids: &line.ids,
            language: language_name(line.script.language, line.voice),
            voice: line.voice,
            semantic: manner.semantic,
            acoustic: manner.acoustic,
            seed: seed(&line.ids, index),
            limit: (line.expected.most * FRAMES_PER_SECOND) as usize + 10,
            early: line.early,
        };
        let mut raw = Vec::new();
        let mut decoded = 0;
        let mut attempt = Attempt {
            samples: Vec::new(),
            fault: None,
            released: false,
        };

        self.talker
            .generate(&order, cancelled, |frames, finished| {
                raw.extend(self.decoder.decode(frames, decoded)?);
                decoded = frames.len();

                let samples = delivery::tidy(&raw, rate, finished);
                let fault = delivery::fault(&samples, rate, line.expected, finished);

                if !attempt.accept(samples, fault) {
                    return Ok(false);
                }
                if line.early && !finished {
                    let usual = f64::from(line.expected.usual / line.speed);
                    let chunk = line.join(before, &attempt.samples, Some(usual));

                    if chunk.samples.len() > before.samples.len() {
                        attempt.released = true;
                        prefix(&chunk);
                    }
                }
                Ok(true)
            })?;

        Ok(attempt)
    }
}

fn seed(ids: &[u32], attempt: u32) -> u32 {
    ids.iter()
        .fold(attempt.wrapping_mul(0x9e37_79b9), |seed, &id| {
            (seed.rotate_left(7) ^ id).wrapping_mul(0x0100_0193)
        })
}

fn language_name(language: Language, voice: &VoiceSpec) -> &'static str {
    match (language, voice.id) {
        (Language::Chinese, "dylan") => "beijing_dialect",
        (Language::Chinese, "eric") => "sichuan_dialect",
        (Language::Chinese, _) => "chinese",
        (Language::English, _) => "english",
        (Language::Japanese, _) => "japanese",
        (Language::Korean, _) => "korean",
        (Language::Russian, _) => "russian",
    }
}

fn passage(text: &str) -> &str {
    let Some((end, _)) = text.char_indices().nth(160) else {
        return text;
    };
    let prefix = &text[..end];
    let boundary = prefix
        .char_indices()
        .rev()
        .find(|(_, ch)| matches!(ch, '.' | '?' | '!' | '。' | '？' | '！' | '\n'))
        .or_else(|| {
            prefix
                .char_indices()
                .rev()
                .find(|(_, ch)| ch.is_whitespace())
        });

    match boundary {
        Some((index, ch)) => &prefix[..index + ch.len_utf8()],
        None => prefix,
    }
}
