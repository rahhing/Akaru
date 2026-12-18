pub(crate) mod catalog;
mod decoder;
mod talker;
mod text;
mod transformer;

#[cfg(test)]
mod tests;

use std::{fs, io, path::Path, time::Duration};

use candle_core::{DType, Device};
use candle_nn::VarBuilder;
use serde::de::DeserializeOwned;
use unicode_segmentation::UnicodeSegmentation;

use self::{decoder::Decoder, talker::Talker, text::Tokenizer};
use crate::{ModelSpec, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming};

#[derive(Debug, thiserror::Error)]
enum Error {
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
    Language(String),
    #[error("Qwen does not have a token for speaker {0}")]
    Speaker(&'static str),
    #[error("Qwen prompt has too many tokens ({0})")]
    PromptLength(usize),
    #[error("Qwen did not finish in {0} frames")]
    GenerationLimit(usize),
    #[error("invalid Qwen playback speed {0}")]
    Speed(f32),
}

impl From<Error> for TtsError {
    fn from(error: Error) -> Self {
        match error {
            Error::File(source) => Self::Io(source),
            Error::Speed(_) => Self::Io(io::Error::new(io::ErrorKind::InvalidInput, error)),
            _ => Self::Io(io::Error::new(io::ErrorKind::InvalidData, error)),
        }
    }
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

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn load(
    spec: &'static ModelSpec,
    directory: &Path,
) -> Result<Box<dyn Synthesizer>, TtsError> {
    let device = if cfg!(feature = "cuda") {
        Device::new_cuda(0).unwrap_or(Device::Cpu)
    } else if cfg!(feature = "metal") {
        Device::new_metal(0).unwrap_or(Device::Cpu)
    } else {
        Device::Cpu
    };
    let tokenizer = Tokenizer::load(directory)?;
    let talker = Talker::load(directory, &device)?;
    let decoder = Decoder::load(directory, &device)?;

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

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        let voice = self
            .spec
            .voice(&request.voice)
            .ok_or_else(|| TtsError::UnknownVoice {
                model: self.spec.id,
                voice: request.voice.clone(),
            })?;
        let sample_rate = playback_rate(self.decoder.sample_rate, request.speed)?;
        let mut chunk = SpeechChunk {
            sample_rate,
            ..SpeechChunk::default()
        };
        let mut start = 0;

        while start < request.text.len() {
            let text = passage(&request.text[start..]);

            if !text.trim().is_empty() {
                let ids = self.tokenizer.encode(text)?;
                let frames = self.talker.generate(&ids, voice, text.chars().count())?;
                let samples = self.decoder.decode(&frames).map_err(Error::Tensor)?;

                append_estimated_timings(&mut chunk, text, start, samples.len());
                chunk.samples.extend(samples);
            }
            start += text.len();
        }

        Ok(chunk)
    }
}

fn passage(text: &str) -> &str {
    let Some((end, _)) = text.char_indices().nth(320) else {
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

fn playback_rate(rate: u32, speed: f32) -> Result<u32, Error> {
    let scaled = (rate as f32 * speed).round();

    if !(1.0..=u32::MAX as f32).contains(&scaled) {
        return Err(Error::Speed(speed));
    }
    Ok(scaled as u32)
}

fn append_estimated_timings(chunk: &mut SpeechChunk, text: &str, offset: usize, samples: usize) {
    let total: usize = text.unicode_words().map(|word| word.chars().count()).sum();
    let mut weight = 0;
    let time = |weight| {
        Duration::from_secs_f64(
            (chunk.samples.len() as f64 + samples as f64 * weight as f64 / total as f64)
                / f64::from(chunk.sample_rate),
        )
    };

    for (index, word) in text.unicode_word_indices() {
        let start = time(weight);
        let begin = offset + index;

        weight += word.chars().count();
        chunk.words.push(WordTiming {
            text: begin..begin + word.len(),
            start,
            end: time(weight),
        });
    }
}
