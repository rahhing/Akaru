#[cfg(test)]
mod parity;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{Embedding, Linear, VarBuilder, embedding, linear};
use serde::Deserialize;

#[cfg(target_arch = "x86_64")]
use super::swift::Swift;
use super::{
    Error,
    checkpoint::Checkpoint,
    decoder,
    gpu::{self, Gpu},
    read_config,
    sampling::{Place, Sampling, pick},
    transformer::{Config, Projection, Sequence, Transformer},
    weights,
};
use crate::{Accelerator, VoiceSpec};

pub(super) const GROUPS: usize = 16;
pub(super) type Frame = [u32; GROUPS];
pub(super) const CODEBOOK: usize = 2048;
const MAX_FRAMES: usize = 2048;
const MAX_PROMPT: usize = 2048;
const LINE_FEED: u32 = 198;
pub(super) const CODEC_END: usize = 2150;
pub(super) const END: u32 = CODEBOOK as u32;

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
    codec_pad_id: u32,
    codec_think_id: u32,
    codec_think_bos_id: u32,
    codec_think_eos_id: u32,
    codec_language_id: HashMap<String, u32>,
    spk_id: HashMap<String, u32>,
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

fn scores(hidden: &Tensor, head: &Projection) -> Result<Vec<f32>> {
    last(hidden)?
        .apply(head)?
        .squeeze(0)?
        .to_dtype(DType::F32)?
        .to_vec1()
}

fn last(x: &Tensor) -> Result<Tensor> {
    x.narrow(0, x.dim(0)? - 1, 1)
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
        sampling: Sampling,
        mut place: Place,
    ) -> Result<Tensor> {
        let mut sequence = self.model.sequence(GROUPS);
        let mut input = Tensor::cat(&[hidden, &first], 0)?;
        let mut sum = first;

        for (code, book) in frame[1..].iter_mut().zip(&self.codebooks) {
            if let Some(project) = &self.project {
                input = input.apply(project)?;
            }

            let scores = scores(&sequence.forward(input)?, &book.head)?;

            place.book += 1;
            *code = pick(&scores, sampling, place) as u32;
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

struct Processor {
    model: Transformer,
    predictor: Predictor,
    codec: Embedding,
    head: Projection,
    compute: DType,
    device: Device,
}

impl Processor {
    fn load(
        directory: &Path,
        talker: &TalkerConfig,
        device: &Device,
    ) -> std::result::Result<Self, Error> {
        let width = talker.transformer.hidden_size;
        let (dtype, compute) = if device.is_cpu() {
            (DType::BF16, DType::F32)
        } else {
            (DType::F16, DType::F16)
        };
        let vb = weights(directory, dtype, device)?.pp("talker");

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
            compute,
            device: device.clone(),
        })
    }
}

struct Speaking<'a> {
    processor: &'a Processor,
    sequence: Sequence<'a>,
    input: Tensor,
    pad: Tensor,
    seen: [bool; CODEBOOK],
    frame: u32,
}

impl Speaking<'_> {
    fn next(&mut self, semantic: Sampling, acoustic: Sampling, seed: u32) -> Result<Frame> {
        let processor = self.processor;
        let hidden = last(&self.sequence.forward(self.input.clone())?)?;

        let scores = scores(&hidden, &processor.head)?;
        let place = Place {
            seed,
            frame: self.frame,
            book: 0,
        };
        let mut frame = [0; GROUPS];

        frame[0] = pick(
            &candidates(&scores, &self.seen, self.frame, semantic.penalty),
            semantic,
            place,
        ) as u32;
        if frame[0] == END {
            return Ok(frame);
        }

        let first = processor
            .codec
            .embeddings()
            .narrow(0, frame[0] as usize, 1)?
            .to_dtype(processor.compute)?;

        self.input = (processor
            .predictor
            .predict(&hidden, first, &mut frame, acoustic, place)?
            + &self.pad)?;
        self.seen[frame[0] as usize] = true;
        self.frame += 1;
        Ok(frame)
    }
}

pub(super) fn candidates(
    scores: &[f32],
    seen: &[bool; CODEBOOK],
    frame: u32,
    penalty: f32,
) -> Vec<f32> {
    let mut candidates = scores[..CODEBOOK].to_vec();

    for (score, seen) in candidates.iter_mut().zip(seen) {
        if *seen {
            *score = if *score < 0.0 {
                *score * penalty
            } else {
                *score / penalty
            };
        }
    }
    candidates.push(if frame < 2 {
        f32::NEG_INFINITY
    } else {
        scores[CODEC_END]
    });
    candidates
}

enum Backend {
    Card(Arc<Gpu>),
    #[cfg(target_arch = "x86_64")]
    Swift(Box<Swift>),
    Processor(Box<Processor>),
}

impl Backend {
    fn on_processor(
        directory: &Path,
        prompts: &Prompts,
        device: &Device,
    ) -> std::result::Result<Self, Error> {
        let talker = &prompts.config.talker_config;

        #[cfg(target_arch = "x86_64")]
        if device.is_cpu() && Swift::fits(&talker.transformer, &talker.code_predictor_config) {
            return Ok(Self::Swift(Box::new(Swift::load(
                &prompts.checkpoint,
                &talker.transformer,
                &talker.code_predictor_config,
                talker.vocab_size,
                MAX_PROMPT + MAX_FRAMES,
            )?)));
        }

        Ok(Self::Processor(Box::new(Processor::load(
            directory, talker, device,
        )?)))
    }
}

pub(super) struct Talker {
    backend: Backend,
    prompts: Prompts,
}

struct Prompts {
    checkpoint: Checkpoint,
    config: ModelConfig,
    project: (Linear, Linear),
    width: usize,
}

pub(super) struct Order<'a> {
    pub ids: &'a [u32],
    pub language: &'static str,
    pub voice: &'a VoiceSpec,
    pub semantic: Sampling,
    pub acoustic: Sampling,
    pub seed: u32,
    pub limit: usize,
    pub early: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    Natural,
    Limit,
    Stopped,
}

impl Prompts {
    fn load(directory: &Path) -> std::result::Result<Self, Error> {
        let config: ModelConfig = read_config(directory, "config.json")?;
        let checkpoint = Checkpoint::open(&directory.join("model.safetensors"))?;
        let width = config.talker_config.transformer.hidden_size;
        let text = config.talker_config.text_hidden_size;

        let layer = |name: &str, output: usize| {
            let prefix = format!("talker.text_projection.{name}");

            Ok::<_, Error>(Linear::new(
                checkpoint.tensor(&format!("{prefix}.weight"), &[output, text])?,
                Some(checkpoint.tensor(&format!("{prefix}.bias"), &[output])?),
            ))
        };
        let project = (layer("linear_fc1", text)?, layer("linear_fc2", width)?);

        Ok(Self {
            checkpoint,
            config,
            project,
            width,
        })
    }

    fn text(&self, ids: &[u32]) -> std::result::Result<Vec<f32>, Error> {
        let talker = &self.config.talker_config;
        let mut rows = Vec::with_capacity(ids.len() * talker.text_hidden_size);

        for &id in ids {
            rows.extend(self.checkpoint.row(
                "talker.model.text_embedding.weight",
                &[talker.text_vocab_size, talker.text_hidden_size],
                id as usize,
            )?);
        }

        let rows = Tensor::from_vec(rows, (ids.len(), talker.text_hidden_size), &Device::Cpu)?;
        let projected = rows
            .apply(&self.project.0)?
            .silu()?
            .apply(&self.project.1)?;

        Ok(projected.flatten_all()?.to_vec1()?)
    }

    fn codec(&self, id: u32) -> std::result::Result<Vec<f32>, Error> {
        self.checkpoint.row(
            "talker.model.codec_embedding.weight",
            &[self.config.talker_config.vocab_size, self.width],
            id as usize,
        )
    }

    fn pad(&self) -> std::result::Result<Vec<f32>, Error> {
        self.text(&[self.config.tts_pad_token_id])
    }

    fn build(&self, order: &Order<'_>) -> std::result::Result<Vec<f32>, Error> {
        let config = &self.config;
        let talker = &config.talker_config;
        let language = *talker
            .codec_language_id
            .get(order.language)
            .ok_or(Error::Language(order.language))?;
        let speaker = *talker
            .spk_id
            .get(order.voice.id)
            .ok_or(Error::Speaker(order.voice.id))?;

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

        let role = text.len();

        text.extend(std::iter::repeat_n(config.tts_pad_token_id, codec.len()));
        text.push(config.tts_bos_token_id);
        text.extend_from_slice(order.ids);
        text.extend([config.tts_eos_token_id, config.tts_pad_token_id]);
        codec.resize(text.len() - role - 1, talker.codec_pad_id);
        codec.push(talker.codec_bos_id);

        if text.len() > MAX_PROMPT {
            return Err(Error::PromptLength(text.len()));
        }

        let mut prompt = self.text(&text)?;
        let mut known = HashMap::new();

        for (target, id) in prompt[role * self.width..]
            .chunks_exact_mut(self.width)
            .zip(codec)
        {
            if let std::collections::hash_map::Entry::Vacant(slot) = known.entry(id) {
                slot.insert(self.codec(id)?);
            }
            for (sum, value) in target.iter_mut().zip(&known[&id]) {
                *sum += value;
            }
        }
        Ok(prompt)
    }
}

impl Talker {
    pub fn load(
        directory: &Path,
        codec: &decoder::Parts,
        accelerator: Accelerator,
        device: &Device,
    ) -> std::result::Result<Self, Error> {
        let prompts = Prompts::load(directory)?;
        let talker = &prompts.config.talker_config;
        let fits = talker.transformer.hidden_size == gpu::WIDTH
            && talker.code_predictor_config.hidden_size == gpu::WIDTH;

        let card = match accelerator {
            Accelerator::Processor => None,
            _ if !fits || !device.is_cpu() => None,
            Accelerator::Automatic | Accelerator::GraphicsCard => Gpu::load(
                &prompts.checkpoint,
                talker.transformer.num_hidden_layers,
                talker.code_predictor_config.num_hidden_layers,
                &talker.transformer.rotation(gpu::CAPACITY),
                &prompts.pad()?,
                codec.for_card(),
                false,
            )
            .ok(),
        };
        let backend = match card {
            Some(card) => Backend::Card(Arc::new(card)),
            None => Backend::on_processor(directory, &prompts, device)?,
        };

        Ok(Self { backend, prompts })
    }

    pub fn card(&self) -> Option<Arc<Gpu>> {
        match &self.backend {
            Backend::Card(card) => Some(card.clone()),
            _ => None,
        }
    }

    pub fn device_name(&self) -> Option<&str> {
        match &self.backend {
            Backend::Card(card) => Some(&card.name),
            _ => None,
        }
    }

    pub fn generate(
        &self,
        order: &Order<'_>,
        cancelled: &AtomicBool,
        mut emit: impl FnMut(&[Frame], bool) -> std::result::Result<bool, Error>,
    ) -> std::result::Result<Ending, Error> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }

        let prompt = self.prompts.build(order)?;
        let tokens = prompt.len() / self.prompts.width;
        let mut frames: Vec<Frame> = Vec::new();
        let mut due = Rhythm::new(order.early);

        let mut step: Box<dyn FnMut(usize) -> std::result::Result<Vec<Frame>, Error> + '_> =
            match &self.backend {
                Backend::Card(card) => {
                    let mut session = card.begin(&prompt)?;

                    Box::new(move |count| {
                        Ok(session.frames(count, order.semantic, order.acoustic, order.seed)?)
                    })
                }
                #[cfg(target_arch = "x86_64")]
                Backend::Swift(swift) => {
                    let mut recital = swift.begin(prompt, self.prompts.pad()?, order.limit);

                    Box::new(move |count| {
                        Ok(recital.frames(count, order.semantic, order.acoustic, order.seed))
                    })
                }
                Backend::Processor(processor) => {
                    let mut speaking = Speaking {
                        processor,
                        sequence: processor.model.sequence(128),
                        input: Tensor::from_vec(
                            prompt,
                            (tokens, self.prompts.width),
                            &processor.device,
                        )?
                        .to_dtype(processor.compute)?,
                        pad: Tensor::from_vec(
                            self.prompts.pad()?,
                            (1, self.prompts.width),
                            &processor.device,
                        )?
                        .to_dtype(processor.compute)?,
                        seen: [false; CODEBOOK],
                        frame: 0,
                    };

                    Box::new(move |_| {
                        Ok(vec![speaking.next(
                            order.semantic,
                            order.acoustic,
                            order.seed,
                        )?])
                    })
                }
            };
        let limit = order.limit.min(MAX_FRAMES);

        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }

            let count = due.remaining(frames.len()).min(limit - frames.len());
            let batch = step(count.min(gpu::BATCH))?;
            let finished = batch.is_empty() || batch.iter().any(|frame| frame[0] == END);

            frames.extend(batch.into_iter().take_while(|frame| frame[0] != END));
            if finished {
                emit(&frames, true)?;
                return Ok(Ending::Natural);
            }
            if frames.len() >= limit {
                emit(&frames, true)?;
                return Ok(Ending::Limit);
            }
            if due.remaining(frames.len()) == 0 {
                due.advance(frames.len());
                if !emit(&frames, false)? {
                    return Ok(Ending::Stopped);
                }
            }
        }
    }
}

const FIRST_PIECE: usize = 6;
const LONGEST_PIECE: usize = 24;

struct Rhythm {
    next: usize,
    stride: usize,
}

impl Rhythm {
    fn new(early: bool) -> Self {
        let next = if early { FIRST_PIECE } else { LONGEST_PIECE };

        Self { next, stride: next }
    }

    fn remaining(&self, frames: usize) -> usize {
        self.next.saturating_sub(frames)
    }

    fn advance(&mut self, frames: usize) {
        self.stride = (self.stride * 2).min(LONGEST_PIECE);
        self.next = frames + self.stride;
    }
}

#[test]
fn candidates_hold_back_early_ends_and_soften_repeats() {
    let mut scores = vec![0f32; 3072];
    let mut seen = [false; CODEBOOK];

    scores[7] = 10.0;
    scores[8] = -10.0;
    scores[CODEC_END] = 15.0;
    seen[7] = true;
    seen[8] = true;

    let early = candidates(&scores, &seen, 1, 2.0);
    let later = candidates(&scores, &seen, 2, 2.0);

    assert_eq!((early[7], early[8]), (5.0, -20.0));
    assert_eq!(early[CODEBOOK], f32::NEG_INFINITY);
    assert_eq!(later[CODEBOOK], 15.0);
    assert_eq!(later.len(), CODEBOOK + 1);
}

#[test]
fn a_line_that_plays_early_comes_in_growing_pieces() {
    let pieces = |early| {
        let mut rhythm = Rhythm::new(early);
        let mut frames = 0;

        std::array::from_fn(|_| {
            frames += rhythm.remaining(frames);
            rhythm.advance(frames);
            frames
        })
    };

    assert_eq!(pieces(true), [6, 18, 42, 66, 90]);
    assert_eq!(pieces(false), [24, 48, 72, 96, 120]);
}
