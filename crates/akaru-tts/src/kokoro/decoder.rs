use candle_core::{Result, Tensor};
use candle_nn::{VarBuilder, ops};

use super::{
    layers::{conv, harmonics, residual, upsample},
    signal,
};

fn curve(weights: &VarBuilder<'_>, name: &str, x: &Tensor, style: &Tensor) -> Result<Tensor> {
    let mut y = x.clone();

    for i in 0..3 {
        y = residual(weights.pp(name).pp(i), &y, style)?;
    }
    conv(weights.pp(format!("{name}_proj")), &y, 1, 1)
}

pub(super) fn decode(
    weights: VarBuilder<'_>,
    text: &Tensor,
    prosody: &Tensor,
    voice: &Tensor,
) -> Result<Vec<f32>> {
    let style = voice.narrow(1, 128, 128)?;
    let predictor = weights.pp("predictor");

    let pitch = curve(&predictor, "F0", prosody, &style)?;
    let energy = curve(&predictor, "N", prosody, &style)?;
    let style = voice.narrow(1, 0, 128)?;
    let decoder = weights.pp("decoder");

    let f0 = conv(decoder.pp("F0_conv"), &pitch, 2, 1)?;
    let noise = conv(decoder.pp("N_conv"), &energy, 2, 1)?;
    let asr = conv(decoder.pp("asr_res.0"), text, 1, 1)?;

    let input = Tensor::cat(&[text, &f0, &noise], 1)?;
    let mut x = residual(decoder.pp("encode"), &input, &style)?;

    for i in 0..4 {
        let input = Tensor::cat(&[&x, &asr, &f0, &noise], 1)?;

        x = residual(decoder.pp("decode").pp(i), &input, &style)?;
    }

    let generator = decoder.pp("generator");
    let source = signal::source(generator.pp("m_source.l_linear"), &pitch)?;

    for (i, stride) in [10, 6].into_iter().enumerate() {
        let noise = conv(
            generator.pp("noise_convs").pp(i),
            &source,
            if i == 0 { 6 } else { 1 },
            1,
        )?;
        let noise = harmonics(generator.pp("noise_res").pp(i), &noise, &style)?;

        x = upsample(
            generator.pp("ups").pp(i),
            &ops::leaky_relu(&x, 0.1)?,
            stride,
        )?;
        if i == 1 {
            x = Tensor::cat(&[&x.narrow(2, 1, 1)?, &x], 2)?;
        }
        x = (x + noise)?;

        let blocks = generator.pp("resblocks");
        let mut sum = harmonics(blocks.pp(i * 3), &x, &style)?;

        for j in 1..3 {
            sum = (sum + harmonics(blocks.pp(i * 3 + j), &x, &style)?)?;
        }
        x = (sum / 3.0)?;
    }

    let output = conv(generator.pp("conv_post"), &ops::leaky_relu(&x, 0.01)?, 1, 1)?;
    signal::waveform(&output)
}
