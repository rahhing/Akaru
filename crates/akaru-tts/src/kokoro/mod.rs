mod alignment;
mod assets;
mod decoder;
mod encoder;
mod english;
mod guess;
mod layers;
mod signal;
#[cfg(test)]
mod tests;
mod weights;

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use candle_core::{Device, Tensor};
use candle_nn::VarBuilder;

pub(crate) use self::assets::{DICTIONARIES, FILES, MISAKI_REVISION, VOICES};
use self::{alignment::Config, english::Lexicon};
use crate::{
    ModelSpec, Script, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming, delivery,
};

const SAMPLE_RATE: u32 = 24_000;
const FRAMES_PER_SECOND: usize = 40;
const SAMPLES_PER_FRAME: usize = SAMPLE_RATE as usize / FRAMES_PER_SECOND;
const SILENT_LINE: Duration = Duration::from_millis(450);
const MAX_PHONEMES: usize = 510;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Kokoro speed must be positive and finite, got {speed}")]
    Speed { speed: f32 },
    #[error("Kokoro predicted more than one minute of speech in one segment")]
    FrameLimit,
    #[error("Kokoro has no token for {phone}")]
    Phoneme { phone: char },
    #[error("Kokoro returned invalid audio for {frames} frames")]
    Audio { frames: usize },
    #[error("invalid Kokoro vocabulary or pronunciation data")]
    Dictionary(#[from] serde_json::Error),
    #[error("cannot read Kokoro data")]
    Read(#[from] io::Error),
    #[error("invalid Kokoro tensor archive")]
    Archive(#[from] zip::result::ZipError),
    #[error("Kokoro checkpoint has an invalid structure")]
    Checkpoint,
    #[error("invalid storage for Kokoro parameter {name}")]
    Parameter { name: String },
    #[error("expected 510 Kokoro voice embeddings of width 256")]
    VoiceShape,
    #[error("Kokoro tensor operation failed")]
    Tensor(#[from] candle_core::Error),
}

fn infer(
    weights: &VarBuilder<'_>,
    tokens: &[u32],
    voice: &Tensor,
    speed: f32,
) -> Result<(Vec<f32>, Vec<usize>), Error> {
    let ids = Tensor::from_slice(tokens, tokens.len(), &Device::Cpu)?;
    let voice = voice.narrow(0, tokens.len() - 3, 1)?;
    let style = voice.narrow(1, 128, 128)?;

    let (encoded, durations) = encoder::durations(weights.clone(), &ids, &style, speed)?;
    let frames_total = durations
        .iter()
        .copied()
        .fold(0usize, usize::saturating_add);

    if frames_total > 60 * FRAMES_PER_SECOND {
        return Err(Error::FrameLimit);
    }

    let repeats: Vec<_> = durations
        .iter()
        .enumerate()
        .flat_map(|(i, &count)| std::iter::repeat_n(i as u32, count))
        .collect();
    let frames = Tensor::from_slice(&repeats, repeats.len(), &Device::Cpu)?;

    let prosody = encoder::prosody(weights.clone(), &encoded, &frames)?;
    let text = encoder::text(weights.clone(), &ids, &frames)?;

    let samples = decoder::decode(weights.clone(), &text, &prosody, &voice)?;

    if samples.len() != SAMPLES_PER_FRAME * frames_total
        || !samples.iter().all(|sample| sample.is_finite())
    {
        return Err(Error::Audio {
            frames: frames_total,
        });
    }
    Ok((samples, durations))
}

struct Kokoro {
    spec: &'static ModelSpec,
    directory: PathBuf,
    config: Config,
    american: Lexicon,
    british: Lexicon,
    weights: VarBuilder<'static>,
}

pub fn load(spec: &'static ModelSpec, directory: &Path) -> Result<Box<dyn Synthesizer>, TtsError> {
    let config = serde_json::from_slice(&fs::read(directory.join("config.json"))?)
        .map_err(Error::Dictionary)?;
    let american = Lexicon::load(directory, false)?;
    let british = Lexicon::load(directory, true)?;
    let weights = weights::model(directory)?;

    Ok(Box::new(Kokoro {
        spec,
        directory: directory.to_owned(),
        config,
        american,
        british,
        weights,
    }))
}

fn join_same_source(mut words: Vec<WordTiming>, word: WordTiming) -> Vec<WordTiming> {
    match words.last_mut() {
        Some(last) if last.text.end > word.text.start => {
            last.text.end = last.text.end.max(word.text.end);
            last.end = word.end;
        }
        _ => words.push(word),
    }
    words
}

impl Synthesizer for Kokoro {
    fn model(&self) -> &'static ModelSpec {
        self.spec
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
        let voice = self
            .spec
            .voice(&request.voice)
            .and_then(|voice| voice.file)
            .ok_or_else(|| TtsError::UnknownVoice {
                model: self.spec.id,
                voice: request.voice.clone(),
            })?;
        let speed = request.speed;

        if !speed.is_finite() || speed <= 0.0 {
            return Err(Error::Speed { speed }.into());
        }

        let lexicon = if request.voice.starts_with('b') {
            &self.british
        } else {
            &self.american
        };
        let script = Script::new(&request.text, &request.corrections);

        if script.is_silent() {
            return Ok(SpeechChunk::silence(SAMPLE_RATE, SILENT_LINE));
        }

        let segments = self.config.segments(lexicon.units(script.text()), speed)?;
        let speaker = weights::voice(&self.directory, voice)?;
        let mut chunk = SpeechChunk {
            sample_rate: SAMPLE_RATE,
            ..Default::default()
        };

        for segment in segments {
            let (samples, durations) = infer(&self.weights, &segment.ids, &speaker, speed)?;
            let offset =
                Duration::from_secs_f64(chunk.samples.len() as f64 / f64::from(SAMPLE_RATE));

            segment.align(&durations, offset, &mut chunk.words);
            chunk.samples.extend(samples);
        }
        chunk.words = chunk
            .words
            .into_iter()
            .filter_map(|word| {
                Some(WordTiming {
                    text: script.source(word.text)?,
                    ..word
                })
            })
            .fold(Vec::new(), join_same_source);
        delivery::trim_edges(&mut chunk);

        Ok(chunk)
    }
}
