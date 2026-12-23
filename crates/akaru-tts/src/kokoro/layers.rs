use candle_core::{D, Module, Result, Tensor};
use candle_nn::{VarBuilder, linear, ops};
use rayon::prelude::*;

use crate::waves;

pub(super) fn layer_norm(weights: VarBuilder<'_>, x: &Tensor, epsilon: f32) -> Result<Tensor> {
    let channels = x.dim(D::Minus1)?;
    let scale = weights.get(channels, "weight")?;
    let shift = weights.get(channels, "bias")?;
    ops::layer_norm(x, &scale, &shift, epsilon)
}

pub(super) fn adaptive_norm(
    weights: VarBuilder<'_>,
    x: &Tensor,
    style: &Tensor,
    instance: bool,
) -> Result<Tensor> {
    let channels = x.dim(1)?;
    let parameters = linear(128, channels * 2, weights.pp("fc"))?.forward(style)?;

    let scale = (parameters.narrow(1, 0, channels)? + 1.0)?;
    let shift = parameters.narrow(1, channels, channels)?;

    if !instance {
        return ops::layer_norm(x, &scale.squeeze(0)?, &shift.squeeze(0)?, 1e-5);
    }

    let centered = x.broadcast_sub(&x.mean_keepdim(2)?)?;
    let deviation = (centered.sqr()?.mean_keepdim(2)? + 1e-5)?.sqrt()?;
    let factor = scale.unsqueeze(2)?.div(&deviation)?;
    centered
        .broadcast_mul(&factor)?
        .broadcast_add(&shift.unsqueeze(2)?)
}

fn add_bias(weights: VarBuilder<'_>, x: Tensor) -> Result<Tensor> {
    if !weights.contains_tensor("bias") {
        return Ok(x);
    }

    let channels = x.dim(1)?;
    x.broadcast_add(&weights.get(channels, "bias")?.reshape((1, channels, 1))?)
}

pub(super) fn conv(
    weights: VarBuilder<'_>,
    x: &Tensor,
    stride: usize,
    dilation: usize,
) -> Result<Tensor> {
    let kernel = weights.get_unchecked("weight")?;
    let width = kernel.dim(2)?;
    let padding = if width.is_multiple_of(2) {
        (width - stride) / 2
    } else {
        dilation * (width - 1) / 2
    };

    let y = if stride == 1 {
        same_length_conv(x, &kernel, padding, dilation)?
    } else {
        x.conv1d(&kernel, padding, stride, dilation, 1)?
    };
    add_bias(weights, y)
}

pub(super) fn upsample(weights: VarBuilder<'_>, x: &Tensor, stride: usize) -> Result<Tensor> {
    let kernel = weights.get_unchecked("weight")?;
    let y = x.conv_transpose1d(&kernel, 0, 0, stride, 1, 1)?;
    let padding = (kernel.dim(2)? - stride) / 2;
    add_bias(weights, y.narrow(2, padding, x.dim(2)? * stride)?)
}

pub(super) fn residual(weights: VarBuilder<'_>, x: &Tensor, style: &Tensor) -> Result<Tensor> {
    let mut shortcut = x.clone();
    let mut y = ops::leaky_relu(&adaptive_norm(weights.pp("norm1"), x, style, true)?, 0.2)?;

    if weights.contains_tensor("pool.weight") {
        let channels = x.dim(1)?;
        let kernel = weights.get((channels, 1, 3), "pool.weight")?;

        y = add_bias(
            weights.pp("pool"),
            y.conv_transpose1d(&kernel, 1, 1, 2, 1, channels)?,
        )?;
        shortcut = x.upsample_nearest1d(x.dim(2)? * 2)?;
    }
    if weights.contains_tensor("conv1x1.weight") {
        shortcut = conv(weights.pp("conv1x1"), &shortcut, 1, 1)?;
    }

    let y = conv(weights.pp("conv1"), &y, 1, 1)?;
    let y = ops::leaky_relu(&adaptive_norm(weights.pp("norm2"), &y, style, true)?, 0.2)?;
    let y = conv(weights.pp("conv2"), &y, 1, 1)?;

    (y + shortcut)? * std::f64::consts::FRAC_1_SQRT_2
}

fn style_and_wave(
    weights: VarBuilder<'_>,
    x: &Tensor,
    style: &Tensor,
    alpha: &Tensor,
) -> Result<Tensor> {
    let (_, channels, length) = x.dims3()?;
    let parameters = linear(128, channels * 2, weights.pp("fc"))?
        .forward(style)?
        .flatten_all()?
        .to_vec1::<f32>()?;

    let (scales, shifts) = parameters.split_at(channels);
    let alphas = alpha.flatten_all()?.to_vec1::<f32>()?;
    let mut values = x.flatten_all()?.to_vec1::<f32>()?;

    values
        .par_chunks_mut(length)
        .zip(scales.par_iter().zip(shifts).zip(&alphas))
        .for_each(|(row, ((scale, shift), &alpha))| {
            waves::instance_style(row, scale + 1.0, *shift);
            waves::snake(row, alpha, alpha.recip());
        });
    Tensor::from_vec(values, (1, channels, length), x.device())
}

pub(super) fn harmonics(weights: VarBuilder<'_>, x: &Tensor, style: &Tensor) -> Result<Tensor> {
    let mut output = x.clone();

    for (i, dilation) in [1, 3, 5].into_iter().enumerate() {
        let mut y = output.clone();

        for (stage, spacing) in [(1, dilation), (2, 1)] {
            let norm = weights.pp(format!("adain{stage}")).pp(i);
            let alpha = weights.get((1, x.dim(1)?, 1), &format!("alpha{stage}.{i}"))?;

            y = conv(
                weights.pp(format!("convs{stage}")).pp(i),
                &style_and_wave(norm, &y, style, &alpha)?,
                1,
                spacing,
            )?;
        }
        output = (y + output)?;
    }
    Ok(output)
}

const TILE: usize = 1024;

fn same_length_conv(
    x: &Tensor,
    kernel: &Tensor,
    padding: usize,
    dilation: usize,
) -> Result<Tensor> {
    let (_, channels, length) = x.dims3()?;
    let width = kernel.dim(2)?;
    let matrix = kernel.flatten_from(1)?;

    if width == 1 {
        return matrix.matmul(&x.squeeze(0)?)?.unsqueeze(0);
    }

    let input = x.flatten_all()?.to_vec1::<f32>()?;
    let mut outputs = Vec::new();

    for start in (0..length).step_by(TILE) {
        let count = (length - start).min(TILE);
        let mut columns = vec![0.0; channels * width * count];

        columns
            .par_chunks_mut(width * count)
            .zip(input.par_chunks(length))
            .for_each(|(taps, row)| {
                for (tap, target) in taps.chunks_exact_mut(count).enumerate() {
                    let position = start + tap * dilation;
                    let left = padding.saturating_sub(position).min(count);
                    let from = position.saturating_sub(padding).min(length);

                    let len = (count - left).min(length - from);

                    target[left..left + len].copy_from_slice(&row[from..from + len]);
                }
            });

        let block = Tensor::from_vec(columns, (channels * width, count), x.device())?;

        outputs.push(matrix.matmul(&block)?);
    }
    Tensor::cat(&outputs, 1)?.unsqueeze(0)
}

#[cfg(test)]
mod tests {
    use candle_core::{Device, Result, Tensor};
    use candle_nn::VarBuilder;

    use super::{adaptive_norm, same_length_conv, style_and_wave};

    #[test]
    fn styled_waves_match_the_separate_tensor_operations() -> Result<()> {
        let device = Device::Cpu;
        let weights = VarBuilder::from_tensors(
            [
                (
                    "fc.weight".to_owned(),
                    Tensor::randn(0.0f32, 0.1, (6, 128), &device)?,
                ),
                (
                    "fc.bias".to_owned(),
                    Tensor::randn(0.0f32, 0.1, 6, &device)?,
                ),
            ]
            .into(),
            candle_core::DType::F32,
            &device,
        );
        let input = Tensor::randn(0.1f32, 0.4, (1, 3, 75), &device)?;
        let style = Tensor::randn(0.0f32, 1.0, (1, 128), &device)?;
        let alpha = Tensor::new(&[[[0.7f32], [1.3], [2.0]]], &device)?;

        let styled = adaptive_norm(weights.clone(), &input, &style, true)?;
        let wave = styled
            .broadcast_mul(&alpha)?
            .sin()?
            .sqr()?
            .broadcast_div(&alpha)?;
        let actual = style_and_wave(weights, &input, &style, &alpha)?;

        let difference = (actual - (styled + wave)?)?
            .abs()?
            .max_all()?
            .to_scalar::<f32>()?;

        assert!(difference < 1e-4, "{difference}");
        Ok(())
    }

    #[test]
    fn tiled_convolution_matches_candle_across_padding_and_tile_edges() -> Result<()> {
        for length in [5, 2050] {
            let input = Tensor::randn(0.0f32, 0.2, (1, 3, length), &Device::Cpu)?;
            let kernel = Tensor::randn(0.0f32, 0.2, (4, 3, 7), &Device::Cpu)?;

            let expected = input.conv1d(&kernel, 15, 1, 5, 1)?;
            let actual = same_length_conv(&input, &kernel, 15, 5)?;

            let difference = (actual - expected)?.abs()?.max_all()?.to_scalar::<f32>()?;

            assert!(difference < 1e-5);
        }
        Ok(())
    }
}
