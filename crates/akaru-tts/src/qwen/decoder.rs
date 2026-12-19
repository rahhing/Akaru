use std::path::Path;

use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{
    Conv1dConfig, ConvTranspose1dConfig, Embedding, Func, Linear, VarBuilder, conv_transpose1d,
    conv1d, func, layer_norm, linear,
};
use rayon::prelude::*;
use serde::Deserialize;

use super::{
    Error, read_config,
    talker::{Frame, GROUPS},
    transformer::{Config, Transformer},
    weights,
};

const CHUNK: usize = 96;
const CONTEXT: usize = 25;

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

struct Quantizer {
    books: Vec<Embedding>,
    output: Linear,
}

impl Quantizer {
    fn load(config: &DecoderConfig, count: usize, vb: VarBuilder) -> Result<Self> {
        let dim = config.codebook_dim / 2;
        let size = config.codebook_size;

        let books = (0..count)
            .map(|i| {
                let book = vb.pp("vq.layers").pp(i).pp("_codebook");
                let sum = book.get((size, dim), "embedding_sum")?;
                let usage = book
                    .get(size, "cluster_usage")?
                    .maximum(1e-5f32)?
                    .unsqueeze(1)?;

                Ok(Embedding::new(sum.broadcast_div(&usage)?, dim))
            })
            .collect::<Result<_>>()?;
        let weight = vb
            .get((config.codebook_dim, dim, 1), "output_proj.weight")?
            .squeeze(2)?;

        Ok(Self {
            books,
            output: Linear::new(weight, None),
        })
    }

    fn decode(&self, frames: &[Frame], offset: usize) -> Result<Tensor> {
        let device = self.output.weight().device();
        let mut sum = Tensor::zeros(
            (frames.len(), self.books[0].hidden_size()),
            DType::F32,
            device,
        )?;

        for (i, book) in self.books.iter().enumerate() {
            let codes = frames
                .iter()
                .map(|frame| frame[offset + i])
                .collect::<Vec<_>>();
            let ids = Tensor::from_vec(codes, frames.len(), device)?;

            sum = (sum + ids.apply(book)?)?;
        }

        sum.apply(&self.output)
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
    let alpha = vb.get(dim, "alpha")?.exp()?.reshape((1, dim, 1))?;
    let beta = (vb.get(dim, "beta")?.exp()? + 1e-9)?
        .recip()?
        .reshape((1, dim, 1))?;

    Ok(func(move |x| {
        x + x
            .broadcast_mul(&alpha)?
            .sin()?
            .sqr()?
            .broadcast_mul(&beta)?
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

struct Vocoder {
    prefix: Vec<Func<'static>>,
    waveform: Vec<Func<'static>>,
    inputs_per_frame: usize,
    history: usize,
}

const DILATIONS: [usize; 3] = [1, 3, 9];
const KERNEL: usize = 7;

fn waveform_history(strides: &[usize]) -> usize {
    let residual = (KERNEL - 1) * DILATIONS.iter().sum::<usize>();

    strides.iter().rev().fold(KERNEL - 1, |history, stride| {
        (history + residual).div_ceil(*stride) + 1
    })
}

fn vocoder(config: &DecoderConfig, vb: VarBuilder) -> Result<Vocoder> {
    let mut layers = Vec::new();
    let latent = config.latent_dim;

    for (i, &factor) in config.upsampling_ratios.iter().enumerate() {
        let stage = vb.pp("upsample").pp(i);

        layers.push(upsample(stage.pp(0), latent, latent, factor, factor)?);
        layers.push(convnext(stage.pp(1), latent)?);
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
    Ok(Vocoder {
        prefix,
        waveform: layers,
        inputs_per_frame: config.upsampling_ratios.iter().product(),
        history: waveform_history(&config.upsample_rates),
    })
}

pub(super) struct Decoder {
    semantic: Quantizer,
    acoustic: Quantizer,
    pre_conv: Func<'static>,
    input: Linear,
    model: Transformer,
    output: Linear,
    vocoder: Vocoder,
    samples_per_frame: usize,
    pub sample_rate: u32,
}

impl Decoder {
    pub fn load(directory: &Path, device: &Device) -> std::result::Result<Self, Error> {
        let directory = directory.join("speech_tokenizer");
        let codec: CodecConfig = read_config(&directory, "config.json")?;
        let config = &codec.decoder_config;
        let vb = weights(&directory, DType::F32, device)?.pp("decoder");
        let model = vb.pp("pre_transformer");
        let latent = config.latent_dim;
        let hidden = config.transformer.hidden_size;

        Ok(Self {
            semantic: Quantizer::load(config, 1, vb.pp("quantizer.rvq_first"))?,
            acoustic: Quantizer::load(config, GROUPS - 1, vb.pp("quantizer.rvq_rest"))?,
            pre_conv: causal(vb.pp("pre_conv"), config.codebook_dim, latent, 3, 1, 1)?,
            input: linear(latent, hidden, model.pp("input_proj"))?,
            model: Transformer::load(&config.transformer, model.clone(), CHUNK + CONTEXT)?,
            output: linear(hidden, latent, model.pp("output_proj"))?,
            vocoder: vocoder(config, vb)?,
            samples_per_frame: codec.decode_upsample_rate,
            sample_rate: codec.output_sample_rate,
        })
    }

    fn decode_chunk(&self, frames: &[Frame], count: usize) -> Result<Tensor> {
        let latent = (self.semantic.decode(frames, 0)? + self.acoustic.decode(frames, 1)?)?;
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

        let length = audio.dim(2)?;
        let keep = count * self.vocoder.inputs_per_frame + self.vocoder.history;

        let skip = length.saturating_sub(keep);

        audio = audio.narrow(2, skip, length - skip)?.contiguous()?;
        for layer in &self.vocoder.waveform {
            audio = audio.apply(layer)?;
        }

        let samples = count * self.samples_per_frame;

        audio
            .narrow(2, audio.dim(2)?.saturating_sub(samples), samples)?
            .flatten_all()?
            .clamp(-1f32, 1f32)
    }

    pub fn decode(&self, frames: &[Frame], offset: usize) -> Result<Vec<f32>> {
        let mut samples = Vec::with_capacity((frames.len() - offset) * self.samples_per_frame);

        for start in (offset..frames.len()).step_by(CHUNK) {
            let context = CONTEXT.min(start);
            let end = (start + CHUNK).min(frames.len());

            let chunk = self.decode_chunk(&frames[start - context..end], end - start)?;

            samples.extend(chunk.to_vec1::<f32>()?);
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
