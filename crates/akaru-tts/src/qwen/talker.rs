use std::{
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{Embedding, Linear, VarBuilder, embedding, linear};
use candle_transformers::{
    generation::{LogitsProcessor, Sampling},
    utils::apply_repeat_penalty,
};
use serde::Deserialize;

use super::{
    Error, read_config,
    transformer::{Config, Projection, Transformer},
    weights,
};
use crate::VoiceSpec;

pub(super) const GROUPS: usize = 16;
pub(super) type Frame = [u32; GROUPS];
const CODEBOOK: usize = 2048;
const MAX_FRAMES: usize = 2048;
const MAX_PROMPT: usize = 2048;
const LINE_FEED: u32 = 198;

#[derive(Deserialize)]
struct ModelConfig {
    im_start_token_id: u32,
    assistant_token_id: u32,
    tts_pad_token_id: u32,
    tts_bos_token_id: u32,
    tts_eos_token_id: u32,
    talker_config: TalkerConfig,
}

#[derive(Deserialize)]
struct TalkerConfig {
    #[serde(flatten)]
    transformer: Config,
    code_predictor_config: Config,
    vocab_size: usize,
    text_hidden_size: usize,
    text_vocab_size: usize,
    codec_bos_id: u32,
    codec_eos_token_id: u32,
    codec_pad_id: u32,
    codec_think_id: u32,
    codec_think_bos_id: u32,
    codec_think_eos_id: u32,
    codec_language_id: HashMap<String, u32>,
    spk_id: HashMap<String, u32>,
}

#[derive(Deserialize)]
struct Generation {
    repetition_penalty: f32,
    temperature: f64,
    top_k: usize,
    subtalker_temperature: f64,
    subtalker_top_k: usize,
    max_new_tokens: usize,
}

struct Codebook {
    head: Projection,
    embedding: Embedding,
}

struct Predictor {
    model: Transformer,
    project: Option<Linear>,
    codebooks: Vec<Codebook>,
}

impl Predictor {
    fn load(config: &Config, width: usize, vb: VarBuilder, compute: DType) -> Result<Self> {
        let hidden = config.hidden_size;
        let model = Transformer::load(config, vb.pp("model"), GROUPS)?;
        let project = (hidden != width)
            .then(|| {
                linear(
                    width,
                    hidden,
                    vb.pp("small_to_mtp_projection").to_dtype(compute),
                )
            })
            .transpose()?;
        let codebooks = (0..GROUPS - 1)
            .map(|i| {
                Ok(Codebook {
                    head: Projection::load(hidden, CODEBOOK, vb.pp("lm_head").pp(i))?,
                    embedding: embedding(CODEBOOK, width, vb.pp("model.codec_embedding").pp(i))?,
                })
            })
            .collect::<Result<_>>()?;

        Ok(Self {
            model,
            project,
            codebooks,
        })
    }

    fn predict(
        &self,
        hidden: &Tensor,
        first: Tensor,
        frame: &mut Frame,
        sampler: &mut LogitsProcessor,
    ) -> Result<Tensor> {
        let mut sequence = self.model.sequence(GROUPS);
        let mut input = Tensor::cat(&[hidden, &first], 0)?;
        let mut sum = first;

        for (code, book) in frame[1..].iter_mut().zip(&self.codebooks) {
            if let Some(project) = &self.project {
                input = input.apply(project)?;
            }

            let hidden_state = sequence.forward(input)?;
            let logits = last(&hidden_state)?.apply(&book.head)?.squeeze(0)?;

            *code = sampler.sample(&logits)?;
            input = book
                .embedding
                .embeddings()
                .narrow(0, *code as usize, 1)?
                .to_dtype(hidden.dtype())?;
            sum = (sum + &input)?;
        }

        Ok(sum)
    }
}

fn last(x: &Tensor) -> Result<Tensor> {
    x.narrow(0, x.dim(0)? - 1, 1)
}

pub(super) struct Talker {
    model: Transformer,
    predictor: Predictor,
    codec: Embedding,
    head: Projection,
    text: Embedding,
    text_in: Linear,
    text_out: Linear,
    config: ModelConfig,
    sampling: Generation,
    compute: DType,
}

impl Talker {
    pub fn load(directory: &Path, device: &Device) -> std::result::Result<Self, Error> {
        let config: ModelConfig = read_config(directory, "config.json")?;
        let sampling = read_config(directory, "generation_config.json")?;
        let talker = &config.talker_config;
        let width = talker.transformer.hidden_size;
        let text = talker.text_hidden_size;
        let (dtype, compute) = if device.is_cpu() {
            (DType::BF16, DType::F32)
        } else {
            (DType::F16, DType::F16)
        };
        let vb = weights(directory, dtype, device)?.pp("talker");

        let project = vb.pp("text_projection").to_dtype(compute);

        Ok(Self {
            model: Transformer::load(&talker.transformer, vb.pp("model"), MAX_PROMPT + MAX_FRAMES)?,
            predictor: Predictor::load(
                &talker.code_predictor_config,
                width,
                vb.pp("code_predictor"),
                compute,
            )?,
            codec: embedding(talker.vocab_size, width, vb.pp("model.codec_embedding"))?,
            head: Projection::load(width, talker.vocab_size, vb.pp("codec_head"))?,
            text: embedding(talker.text_vocab_size, text, vb.pp("model.text_embedding"))?,
            text_in: linear(text, text, project.pp("linear_fc1"))?,
            text_out: linear(text, width, project.pp("linear_fc2"))?,
            config,
            sampling,
            compute,
        })
    }

    fn prompt(
        &self,
        ids: &[u32],
        voice: &VoiceSpec,
    ) -> std::result::Result<(Tensor, Tensor), Error> {
        let config = &self.config;
        let talker = &config.talker_config;
        let language = match voice.id {
            "dylan" => "beijing_dialect".to_owned(),
            "eric" => "sichuan_dialect".to_owned(),
            _ => voice.language.to_lowercase(),
        };

        let language = *talker
            .codec_language_id
            .get(&language)
            .ok_or(Error::Language(language))?;
        let speaker = *talker
            .spk_id
            .get(voice.id)
            .ok_or(Error::Speaker(voice.id))?;
        let device = self.text.embeddings().device();

        let mut codec = vec![
            talker.codec_think_id,
            talker.codec_think_bos_id,
            language,
            talker.codec_think_eos_id,
            speaker,
        ];
        let mut text = vec![
            config.im_start_token_id,
            config.assistant_token_id,
            LINE_FEED,
        ];

        let role_length = text.len();

        text.extend(std::iter::repeat_n(config.tts_pad_token_id, codec.len()));
        text.push(config.tts_bos_token_id);
        text.extend_from_slice(ids);
        text.extend([config.tts_eos_token_id, config.tts_pad_token_id]);
        codec.resize(text.len() - role_length - 1, talker.codec_pad_id);
        codec.push(talker.codec_bos_id);

        if text.len() > MAX_PROMPT {
            return Err(Error::PromptLength(text.len()));
        }

        let text = Tensor::new(text.as_slice(), device)?
            .apply(&self.text)?
            .to_dtype(self.compute)?
            .apply(&self.text_in)?
            .silu()?
            .apply(&self.text_out)?;
        let pad = last(&text)?;
        let codec = Tensor::new(codec.as_slice(), device)?
            .apply(&self.codec)?
            .to_dtype(self.compute)?;
        let role = text.narrow(0, 0, role_length)?;

        let prompt = (text.narrow(0, role_length, codec.dim(0)?)? + codec)?;

        Ok((Tensor::cat(&[role, prompt], 0)?, pad))
    }

    pub fn generate(
        &self,
        ids: &[u32],
        voice: &VoiceSpec,
        characters: usize,
        cancelled: &AtomicBool,
        mut emit: impl FnMut(&[Frame], bool) -> std::result::Result<(), Error>,
    ) -> std::result::Result<(), Error> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }

        let (mut input, pad) = self.prompt(ids, voice)?;
        let config = &self.sampling;
        let eos = self.config.talker_config.codec_eos_token_id;
        let seed = ids
            .iter()
            .fold(0u64, |seed, &id| seed.rotate_left(7) ^ u64::from(id));
        let mut rng = fastrand::Rng::with_seed(seed);

        let mut sampler = |k, temperature| {
            LogitsProcessor::from_sampling(rng.u64(..), Sampling::TopK { k, temperature })
        };

        let mut semantic = sampler(config.top_k, config.temperature.min(0.65));
        let mut acoustic = sampler(
            config.subtalker_top_k,
            config.subtalker_temperature.min(0.8),
        );
        let mut sequence = self.model.sequence(128);
        let mut history = Vec::new();
        let mut frames = Vec::new();
        let limit = config
            .max_new_tokens
            .min(MAX_FRAMES)
            .min(75 + characters * 8);

        for _ in 0..limit {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }

            let hidden = last(&sequence.forward(input)?)?;
            let logits = hidden.apply(&self.head)?.squeeze(0)?;
            let Some(id) = sample_semantic(
                &logits,
                &history,
                eos,
                config.repetition_penalty,
                &mut semantic,
            )?
            else {
                emit(&frames, true)?;
                return Ok(());
            };

            let mut frame = [0; GROUPS];
            let first = self
                .codec
                .embeddings()
                .narrow(0, id as usize, 1)?
                .to_dtype(self.compute)?;

            frame[0] = id;
            input = (self
                .predictor
                .predict(&hidden, first, &mut frame, &mut acoustic)?
                + &pad)?;
            history.push(id);
            frames.push(frame);
            if frames.len().is_multiple_of(20) {
                emit(&frames, false)?;
            }
        }

        Err(Error::GenerationLimit(limit))
    }
}

fn sample_semantic(
    logits: &Tensor,
    history: &[u32],
    eos: u32,
    penalty: f32,
    sampler: &mut LogitsProcessor,
) -> Result<Option<u32>> {
    let logits = logits.to_dtype(DType::F32)?.to_device(&Device::Cpu)?;
    let mut candidates = logits.narrow(0, 0, CODEBOOK)?;

    if history.len() >= 2 {
        candidates = Tensor::cat(&[candidates, logits.narrow(0, eos as usize, 1)?], 0)?;
    }

    let scores = apply_repeat_penalty(&candidates, penalty, history)?;
    let id = sampler.sample(&scores)?;

    Ok((id < CODEBOOK as u32).then_some(id))
}

#[test]
fn semantic_sampling_suppresses_reserved_ids_and_early_stops() {
    let mut scores = vec![0f32; 3072];

    scores[7] = 10.0;
    scores[8] = 9.9;
    scores[2150] = 15.0;
    scores[3061] = 20.0;

    let logits = Tensor::from_vec(scores, 3072, &Device::Cpu).unwrap();
    let mut sampler = LogitsProcessor::from_sampling(1, Sampling::ArgMax);

    let mut next =
        |history: &[u32]| sample_semantic(&logits, history, 2150, 1.05, &mut sampler).unwrap();

    assert_eq!(next(&[]), Some(7));
    assert_eq!(next(&[7]), Some(8));
    assert_eq!(next(&[7, 8]), None);
}
