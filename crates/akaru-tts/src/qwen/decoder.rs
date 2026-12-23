use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{
    Conv1dConfig, ConvTranspose1dConfig, Func, Linear, VarBuilder, conv_transpose1d, conv1d, func,
    layer_norm, linear,
};
use rayon::prelude::*;
use serde::Deserialize;

#[cfg(target_arch = "x86_64")]
use super::waveform::Waveform;
use super::{
    Error,
    checkpoint::Checkpoint,
    gpu::{Gpu, PIECE},
    read_config,
    talker::{Frame, GROUPS},
    transformer::{Config, Transformer},
    weights,
};
use crate::waves;

pub(super) const CONTEXT: usize = 25;

#[derive(Deserialize)]
struct CodecConfig {
    output_sample_rate: u32,
    decode_upsample_rate: usize,
    decoder_config: DecoderConfig,
}

#[derive(Deserialize)]
struct DecoderConfig {
    #[serde(flatten)]
    transformer: Config,
    codebook_dim: usize,
    codebook_size: usize,
    latent_dim: usize,
    decoder_dim: usize,
    upsampling_ratios: Vec<usize>,
    upsample_rates: Vec<usize>,
}

pub(super) struct Outline {
    pub codebook: usize,
    pub latent: usize,
    pub hidden: usize,
    pub inner: usize,
    pub layers: usize,
    pub widest: usize,
    pub first_rates: Vec<usize>,
    pub rates: Vec<usize>,
    pub rotation: Vec<f32>,
    pub eps: f32,
    pub history: usize,
    pub samples_per_frame: usize,
}

impl Outline {
    fn new(codec: &CodecConfig) -> Self {
        let config = &codec.decoder_config;

        Self {
            codebook: config.codebook_dim,
            latent: config.latent_dim,
            hidden: config.transformer.hidden_size,
            inner: config.transformer.intermediate_size,
            layers: config.transformer.num_hidden_layers,
            widest: config.decoder_dim,
            first_rates: config.upsampling_ratios.clone(),
            rates: config.upsample_rates.clone(),
            rotation: config.transformer.rotation(PIECE + CONTEXT),
            eps: config.transformer.rms_norm_eps as f32,
            history: waveform_history(&config.upsample_rates),
            samples_per_frame: codec.decode_upsample_rate,
        }
    }

    pub fn inputs_per_frame(&self) -> usize {
        self.first_rates.iter().product()
    }
}

struct Quantizer {
    books: Vec<Vec<f32>>,
    output: Vec<f32>,
    width: usize,
}

impl Quantizer {
    fn load(
        config: &DecoderConfig,
        count: usize,
        checkpoint: &Checkpoint,
        prefix: &str,
    ) -> std::result::Result<Self, Error> {
        let width = config.codebook_dim / 2;
        let size = config.codebook_size;

        let books = (0..count)
            .map(|i| {
                let name = format!("{prefix}.vq.layers.{i}._codebook");
                let mut rows =
                    checkpoint.values(&format!("{name}.embedding_sum"), &[size, width])?;
                let usage = checkpoint.values(&format!("{name}.cluster_usage"), &[size])?;

                for (row, usage) in rows.chunks_exact_mut(width).zip(usage) {
                    let share = usage.max(1e-5).recip();

                    row.iter_mut().for_each(|value| *value *= share);
                }
                Ok(rows)
            })
            .collect::<std::result::Result<_, Error>>()?;

        Ok(Self {
            books,
            output: checkpoint.values(
                &format!("{prefix}.output_proj.weight"),
                &[config.codebook_dim, width, 1],
            )?,
            width,
        })
    }

    fn add(&self, codes: &[u32], latent: &mut [f32]) {
        let mut sum = vec![0.0; self.width];

        for (book, &code) in self.books.iter().zip(codes) {
            let row = &book[code as usize * self.width..][..self.width];

            for (total, value) in sum.iter_mut().zip(row) {
                *total += value;
            }
        }
        for (target, weights) in latent.iter_mut().zip(self.output.chunks_exact(self.width)) {
            *target += weights.iter().zip(&sum).map(|(a, b)| a * b).sum::<f32>();
        }
    }
}

fn depthwise(input: &Tensor, kernel: &Tensor, dilation: usize) -> Result<Tensor> {
    let (_, channels, length) = input.dims3()?;
    let width = kernel.dim(2)?;
    let data = input.flatten_all()?.to_vec1::<f32>()?;
    let weights = kernel.flatten_all()?.to_vec1::<f32>()?;

    let mut output = vec![0.; channels * length];

    for ((row, taps), result) in data
        .chunks_exact(length)
        .zip(weights.chunks_exact(width))
        .zip(output.chunks_exact_mut(length))
    {
        for (tap, weight) in taps.iter().rev().enumerate() {
            let start = (tap * dilation).min(length);

            for (dst, x) in result[start..].iter_mut().zip(row) {
                *dst += x * weight;
            }
        }
    }

    Tensor::from_vec(output, (1, channels, length), input.device())
}

fn causal_matrix(input: &Tensor, kernel: &Tensor, dilation: usize) -> Result<Tensor> {
    let (_, channels, length) = input.dims3()?;
    let width = kernel.dim(2)?;
    let matrix = kernel.flatten_from(1)?;

    if width == 1 {
        return matrix.matmul(&input.squeeze(0)?)?.unsqueeze(0);
    }

    let data = input.flatten_all()?.to_vec1::<f32>()?;
    let mut outputs = Vec::new();

    for start in (0..length).step_by(4096) {
        let count = (length - start).min(4096);
        let mut columns = vec![0.; channels * width * count];

        columns
            .par_chunks_mut(width * count)
            .zip(data.par_chunks(length))
            .for_each(|(column, row)| {
                for (tap, target) in column.chunks_mut(count).rev().enumerate() {
                    let shift = tap * dilation;
                    let padding = shift.saturating_sub(start).min(count);
                    let from = start.saturating_sub(shift);

                    target[padding..].copy_from_slice(&row[from..from + count - padding]);
                }
            });

        let block = Tensor::from_vec(columns, (channels * width, count), input.device())?;

        outputs.push(matrix.matmul(&block)?);
    }

    Tensor::cat(&outputs, 1)?.unsqueeze(0)
}

fn causal(
    vb: VarBuilder,
    input: usize,
    output: usize,
    kernel: usize,
    dilation: usize,
    groups: usize,
) -> Result<Func<'static>> {
    let config = Conv1dConfig {
        dilation,
        groups,
        ..Default::default()
    };
    let conv = conv1d(input, output, kernel, config, vb.pp("conv"))?;
    let padding = (kernel - 1) * dilation;

    Ok(func(move |x| {
        if !x.device().is_cpu()
            || x.dim(0)? != 1
            || (groups != 1 && (groups != input || groups != output))
        {
            return x.pad_with_zeros(2, padding, 0)?.apply(&conv);
        }

        let y = if groups == 1 {
            causal_matrix(x, conv.weight(), dilation)?
        } else {
            depthwise(x, conv.weight(), dilation)?
        };

        match conv.bias() {
            Some(bias) => y.broadcast_add(&bias.reshape((1, output, 1))?),
            None => Ok(y),
        }
    }))
}

fn upsample(
    vb: VarBuilder,
    input: usize,
    output: usize,
    kernel: usize,
    stride: usize,
) -> Result<Func<'static>> {
    let config = ConvTranspose1dConfig {
        stride,
        ..Default::default()
    };
    let conv = conv_transpose1d(input, output, kernel, config, vb.pp("conv"))?;

    Ok(func(move |x| {
        x.apply(&conv)?
            .narrow(2, 0, x.dim(2)? * stride)?
            .contiguous()
    }))
}

fn convnext(vb: VarBuilder, dim: usize) -> Result<Func<'static>> {
    let depthwise = causal(vb.pp("dwconv"), dim, dim, 7, 1, dim)?;
    let norm = layer_norm(dim, 1e-6, vb.pp("norm"))?;
    let expand = linear(dim, dim * 4, vb.pp("pwconv1"))?;
    let reduce = linear(dim * 4, dim, vb.pp("pwconv2"))?;
    let gamma = vb.get(dim, "gamma")?;

    Ok(func(move |x| {
        let hidden = x
            .apply(&depthwise)?
            .transpose(1, 2)?
            .contiguous()?
            .apply(&norm)?;
        let hidden = hidden
            .apply(&expand)?
            .gelu_erf()?
            .apply(&reduce)?
            .broadcast_mul(&gamma)?;

        x + hidden.transpose(1, 2)?
    }))
}

fn snake(vb: VarBuilder, dim: usize) -> Result<Func<'static>> {
    let alpha = vb.get(dim, "alpha")?.exp()?.to_vec1::<f32>()?;
    let beta = (vb.get(dim, "beta")?.exp()? + 1e-9)?
        .recip()?
        .to_vec1::<f32>()?;

    Ok(func(move |x| {
        let shape = x.dims3()?;
        let mut values = x.flatten_all()?.to_vec1::<f32>()?;

        values
            .par_chunks_mut(shape.2)
            .zip(alpha.par_iter().zip(&beta))
            .for_each(|(row, (&alpha, &beta))| waves::snake(row, alpha, beta));
        Tensor::from_vec(values, shape, x.device())
    }))
}

fn residual(vb: VarBuilder, dim: usize, dilation: usize) -> Result<Func<'static>> {
    let first = snake(vb.pp("act1"), dim)?;
    let dilated = causal(vb.pp("conv1"), dim, dim, KERNEL, dilation, 1)?;
    let second = snake(vb.pp("act2"), dim)?;
    let pointwise = causal(vb.pp("conv2"), dim, dim, 1, 1, 1)?;

    Ok(func(move |x| {
        let hidden = x.apply(&first)?.apply(&dilated)?;

        x + hidden.apply(&second)?.apply(&pointwise)?
    }))
}

enum Sound {
    #[cfg(target_arch = "x86_64")]
    Swift(Box<Waveform>),
    Plain(Vec<Func<'static>>),
}

struct Vocoder {
    prefix: Vec<Func<'static>>,
    sound: Sound,
    inputs_per_frame: usize,
    history: usize,
}

pub(super) const DILATIONS: [usize; 3] = [1, 3, 9];
pub(super) const KERNEL: usize = 7;

fn waveform_history(strides: &[usize]) -> usize {
    let residual = (KERNEL - 1) * DILATIONS.iter().sum::<usize>();

    strides.iter().rev().fold(KERNEL - 1, |history, stride| {
        (history + residual).div_ceil(*stride) + 1
    })
}

fn vocoder(parts: &Parts, vb: VarBuilder) -> std::result::Result<Vocoder, Error> {
    let config = &parts.codec.decoder_config;
    let mut layers = Vec::new();
    let latent = config.latent_dim;

    for (i, &factor) in config.upsampling_ratios.iter().enumerate() {
        let stage = vb.pp("upsample").pp(i);

        layers.push(upsample(stage.pp(0), latent, latent, factor, factor)?);
        layers.push(convnext(stage.pp(1), latent)?);
    }

    let sound = |sound, prefix| Vocoder {
        prefix,
        sound,
        inputs_per_frame: config.upsampling_ratios.iter().product(),
        history: waveform_history(&config.upsample_rates),
    };

    #[cfg(target_arch = "x86_64")]
    {
        let outline = Outline::new(&parts.codec);

        if vb.device().is_cpu() && Waveform::fits(&outline) {
            let waveform = Waveform::load(&parts.checkpoint, &outline)?;

            return Ok(sound(Sound::Swift(Box::new(waveform)), layers));
        }
    }

    let decoder = vb.pp("decoder");
    let mut dim = config.decoder_dim;

    layers.push(causal(decoder.pp(0), latent, dim, KERNEL, 1, 1)?);

    let prefix = layers;
    let mut layers = Vec::new();

    for (i, &stride) in config.upsample_rates.iter().enumerate() {
        let block = decoder.pp(i + 1).pp("block");

        layers.push(snake(block.pp(0), dim)?);
        layers.push(upsample(block.pp(1), dim, dim / 2, 2 * stride, stride)?);
        dim /= 2;

        for (j, dilation) in DILATIONS.into_iter().enumerate() {
            layers.push(residual(block.pp(j + 2), dim, dilation)?);
        }
    }

    let tail = config.upsample_rates.len() + 1;

    layers.push(snake(decoder.pp(tail), dim)?);
    layers.push(causal(decoder.pp(tail + 1), dim, 1, KERNEL, 1, 1)?);
    Ok(sound(Sound::Plain(layers), prefix))
}

struct Processor {
    pre_conv: Func<'static>,
    input: Linear,
    model: Transformer,
    output: Linear,
    vocoder: Vocoder,
    device: Device,
}

enum Backend {
    Card(Arc<Gpu>),
    Processor(Box<Processor>),
}

pub(super) struct Decoder {
    semantic: Quantizer,
    acoustic: Quantizer,
    backend: Backend,
    width: usize,
    samples_per_frame: usize,
    pub sample_rate: u32,
}

pub(super) struct Parts {
    checkpoint: Checkpoint,
    codec: CodecConfig,
    directory: PathBuf,
}

impl Parts {
    pub fn open(directory: &Path) -> std::result::Result<Self, Error> {
        let directory = directory.join("speech_tokenizer");

        Ok(Self {
            checkpoint: Checkpoint::open(&directory.join("model.safetensors"))?,
            codec: read_config(&directory, "config.json")?,
            directory,
        })
    }

    pub fn for_card(&self) -> (&Checkpoint, Outline) {
        (&self.checkpoint, Outline::new(&self.codec))
    }
}

impl Processor {
    fn load(parts: &Parts, device: &Device) -> std::result::Result<Self, Error> {
        let config = &parts.codec.decoder_config;
        let vb = weights(&parts.directory, DType::F32, device)?.pp("decoder");
        let model = vb.pp("pre_transformer");
        let latent = config.latent_dim;
        let hidden = config.transformer.hidden_size;

        Ok(Self {
            pre_conv: causal(vb.pp("pre_conv"), config.codebook_dim, latent, 3, 1, 1)?,
            input: linear(latent, hidden, model.pp("input_proj"))?,
            model: Transformer::load(&config.transformer, model.clone(), PIECE + CONTEXT)?,
            output: linear(hidden, latent, model.pp("output_proj"))?,
            vocoder: vocoder(parts, vb)?,
            device: device.clone(),
        })
    }

    fn decode(&self, latents: Vec<f32>, width: usize, count: usize) -> Result<Vec<f32>> {
        let frames = latents.len() / width;
        let latent = Tensor::from_vec(latents, (frames, width), &self.device)?;
        let hidden = latent
            .t()?
            .unsqueeze(0)?
            .contiguous()?
            .apply(&self.pre_conv)?;
        let hidden = hidden.squeeze(0)?.t()?.contiguous()?.apply(&self.input)?;
        let hidden = self
            .model
            .sequence(0)
            .forward(hidden)?
            .apply(&self.output)?;
        let mut audio = hidden.t()?.unsqueeze(0)?.contiguous()?;

        for layer in &self.vocoder.prefix {
            audio = audio.apply(layer)?;
        }

        let keep = count * self.vocoder.inputs_per_frame + self.vocoder.history;

        match &self.vocoder.sound {
            #[cfg(target_arch = "x86_64")]
            Sound::Swift(waveform) => {
                let latents = audio.squeeze(0)?.t()?.contiguous()?.flatten_all()?;

                Ok(waveform.play(&latents.to_vec1()?, keep))
            }
            Sound::Plain(layers) => {
                let skip = audio.dim(2)?.saturating_sub(keep);

                audio = audio.narrow(2, skip, audio.dim(2)? - skip)?.contiguous()?;
                for layer in layers {
                    audio = audio.apply(layer)?;
                }
                audio.flatten_all()?.clamp(-1f32, 1f32)?.to_vec1()
            }
        }
    }
}

impl Decoder {
    pub fn load(
        parts: &Parts,
        card: Option<Arc<Gpu>>,
        device: &Device,
    ) -> std::result::Result<Self, Error> {
        let config = &parts.codec.decoder_config;
        let book = |count, name: &str| {
            Quantizer::load(
                config,
                count,
                &parts.checkpoint,
                &format!("decoder.quantizer.{name}"),
            )
        };

        Ok(Self {
            semantic: book(1, "rvq_first")?,
            acoustic: book(GROUPS - 1, "rvq_rest")?,
            backend: match card {
                Some(card) => Backend::Card(card),
                None => Backend::Processor(Box::new(Processor::load(parts, device)?)),
            },
            width: config.codebook_dim,
            samples_per_frame: parts.codec.decode_upsample_rate,
            sample_rate: parts.codec.output_sample_rate,
        })
    }

    fn latents(&self, frames: &[Frame]) -> Vec<f32> {
        let mut latents = vec![0.0; frames.len() * self.width];

        for (frame, latent) in frames.iter().zip(latents.chunks_exact_mut(self.width)) {
            self.semantic.add(&frame[..1], latent);
            self.acoustic.add(&frame[1..], latent);
        }
        latents
    }

    pub fn decode(&self, frames: &[Frame], offset: usize) -> std::result::Result<Vec<f32>, Error> {
        let mut samples = Vec::with_capacity((frames.len() - offset) * self.samples_per_frame);

        for start in (offset..frames.len()).step_by(PIECE) {
            let context = CONTEXT.min(start);
            let end = (start + PIECE).min(frames.len());

            let latents = self.latents(&frames[start - context..end]);
            let count = end - start;

            let audio = match &self.backend {
                Backend::Card(card) => card.decode(&latents, count)?,
                Backend::Processor(processor) => processor.decode(latents, self.width, count)?,
            };
            let kept = audio.len().saturating_sub(count * self.samples_per_frame);

            samples.extend_from_slice(&audio[kept..]);
        }

        Ok(samples)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use candle_core::{DType, Device, Tensor};
    use candle_nn::VarBuilder;

    use super::{causal, causal_matrix, depthwise, upsample};

    #[test]
    fn causal_cpu_filters_match_candle_across_tile_and_padding_boundaries()
    -> candle_core::Result<()> {
        for length in [4, 4103] {
            let input = Tensor::randn(0.0f32, 0.1, (1, 3, length), &Device::Cpu)?;

            for (width, groups) in [(7, 3), (7, 1), (1, 1)] {
                let weights = Tensor::randn(0.0f32, 0.1, (3, 3 / groups, width), &Device::Cpu)?;
                let expected = input
                    .pad_with_zeros(2, (width - 1) * 9, 0)?
                    .conv1d(&weights, 0, 1, 9, groups)?;
                let actual = if groups == 1 {
                    causal_matrix(&input, &weights, 9)?
                } else {
                    depthwise(&input, &weights, 9)?
                };

                let difference = (actual - expected)?.abs()?.max_all()?.to_scalar::<f32>()?;

                assert!(difference < 1e-5);
            }
        }
        Ok(())
    }

    #[test]
    fn causal_filters_keep_the_left_context_and_trim_the_transposed_tail() {
        let device = Device::Cpu;
        let weights = Tensor::new(&[[[1f32, 2.0, 3.0, 4.0]]], &device).unwrap();
        let bias = Tensor::new(&[0f32], &device).unwrap();

        let tensors = HashMap::from([
            ("decoder.decoder.1.block.1.conv.weight".to_owned(), weights),
            ("decoder.decoder.1.block.1.conv.bias".to_owned(), bias),
        ]);
        let vb =
            VarBuilder::from_tensors(tensors, DType::F32, &device).pp("decoder.decoder.1.block.1");
        let input = Tensor::new(&[[[1f32, 2.0, 3.0]]], &device).unwrap();
        let conv = causal(vb.clone(), 1, 1, 4, 2, 1).unwrap();
        let transposed = upsample(vb, 1, 1, 4, 2).unwrap();

        let filtered = input
            .apply(&conv)
            .unwrap()
            .flatten_all()
            .unwrap()
            .to_vec1::<f32>()
            .unwrap();
        let audio = input
            .apply(&transposed)
            .unwrap()
            .flatten_all()
            .unwrap()
            .to_vec1::<f32>()
            .unwrap();

        assert_eq!(filtered, [4.0, 8.0, 15.0]);
        assert_eq!(audio, [1.0, 2.0, 5.0, 8.0, 9.0, 14.0]);
    }
}
