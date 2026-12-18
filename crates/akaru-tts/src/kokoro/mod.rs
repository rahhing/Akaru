mod assets;

pub(crate) use assets::{DICTIONARIES, FILES, MISAKI_REVISION, VOICES};

mod decoder;
mod encoder;
mod layers;
mod signal;
mod weights;

use std::io;

use candle_core::{Device, Tensor};
use candle_nn::VarBuilder;

const SAMPLE_RATE: u32 = 24_000;

#[derive(Debug, thiserror::Error)]
enum Error {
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
    let repeats: Vec<_> = durations
        .iter()
        .enumerate()
        .flat_map(|(i, &count)| std::iter::repeat_n(i as u32, count))
        .collect();
    let frames = Tensor::from_slice(&repeats, repeats.len(), &Device::Cpu)?;

    let prosody = encoder::prosody(weights.clone(), &encoded, &frames)?;
    let text = encoder::text(weights.clone(), &ids, &frames)?;

    let samples = decoder::decode(weights.clone(), &text, &prosody, &voice)?;
    Ok((samples, durations))
}
