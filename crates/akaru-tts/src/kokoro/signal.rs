use std::{array, f32::consts::TAU};

use candle_core::{Device, Result, Tensor};
use candle_nn::VarBuilder;

use super::SAMPLE_RATE;

const HOP: usize = 5;
const WINDOW: usize = 20;
const BINS: usize = WINDOW / 2 + 1;
const OVERTONES: usize = 9;
const PERIOD: usize = 10 * 6 * HOP;

struct Fourier {
    window: [f32; WINDOW],
    basis: [[(f32, f32); WINDOW]; BINS],
}

impl Fourier {
    fn new() -> Self {
        let angle = |n: usize| TAU * (n % WINDOW) as f32 / WINDOW as f32;
        let window = array::from_fn(|n| 0.5 - 0.5 * angle(n).cos());
        let basis = array::from_fn(|bin| {
            array::from_fn(|n| {
                let (sin, cos) = angle(bin * n).sin_cos();
                (
                    cos,
                    if bin == 0 || bin == BINS - 1 {
                        0.0
                    } else {
                        sin
                    },
                )
            })
        });
        Self { window, basis }
    }

    fn transform(&self, samples: &[f32]) -> Vec<f32> {
        let frames = samples.len() / HOP + 1;
        let mut spectrum = vec![0.0; frames * BINS * 2];

        for frame in 0..frames {
            let chunk: [f32; WINDOW] = array::from_fn(|n| {
                let index = (frame * HOP + n).abs_diff(WINDOW / 2);
                let index = if index < samples.len() {
                    index
                } else {
                    2 * samples.len() - 2 - index
                };
                self.window[n] * samples[index]
            });
            for (bin, basis) in self.basis.iter().enumerate() {
                let mut real = 0.0;
                let mut imaginary = 0.0;

                for (&value, &(cos, sin)) in chunk.iter().zip(basis) {
                    real += value * cos;
                    imaginary -= value * sin;
                }
                spectrum[bin * frames + frame] = (real * real + imaginary * imaginary).sqrt();
                spectrum[(bin + BINS) * frames + frame] = imaginary.atan2(real);
            }
        }
        spectrum
    }

    fn inverse(&self, spectrum: &[f32]) -> Vec<f32> {
        let frames = spectrum.len() / (2 * BINS);
        let length = (frames - 1) * HOP;
        let mut samples = vec![0.0; length + WINDOW];
        let mut envelope = vec![0.0; length + WINDOW];

        for frame in 0..frames {
            let mut chunk = [0.0; WINDOW];

            for (bin, basis) in self.basis.iter().enumerate() {
                let magnitude = spectrum[bin * frames + frame];
                let (sine, cosine) = spectrum[(BINS + bin) * frames + frame].sin_cos();
                let scale = if bin == 0 || bin == BINS - 1 {
                    magnitude
                } else {
                    2.0 * magnitude
                };
                for (value, &(cos, sin)) in chunk.iter_mut().zip(basis) {
                    *value += scale * (cosine * cos - sine * sin);
                }
            }
            for (n, &value) in chunk.iter().enumerate() {
                let index = frame * HOP + n;

                samples[index] += value * self.window[n];
                envelope[index] += self.window[n].powi(2);
            }
        }

        (WINDOW / 2..length + WINDOW / 2)
            .map(|i| samples[i] / (WINDOW as f32 * envelope[i]))
            .collect()
    }
}

pub(super) fn source(weights: VarBuilder<'_>, pitch: &Tensor) -> Result<Tensor> {
    let pitch = pitch.flatten_all()?.to_vec1::<f32>()?;
    let mix = weights
        .get((1, OVERTONES), "weight")?
        .flatten_all()?
        .to_vec1::<f32>()?;
    let bias = weights.get(1, "bias")?.squeeze(0)?.to_scalar::<f32>()?;
    let mut cycles = [0.0f64; OVERTONES];

    let phases: Vec<[f32; OVERTONES]> = pitch
        .iter()
        .map(|&f0| {
            array::from_fn(|i| {
                let frequency = f0 * (i + 1) as f32 / SAMPLE_RATE as f32;

                cycles[i] += f64::from(frequency.rem_euclid(1.0));
                cycles[i] as f32 * TAU * PERIOD as f32
            })
        })
        .collect();
    let length = pitch.len() * PERIOD;
    let noise = Tensor::randn(0f32, 1f32, length * OVERTONES, &Device::Cpu)?.to_vec1::<f32>()?;
    let mut samples = Vec::with_capacity(length);

    for (i, random) in noise.as_chunks::<OVERTONES>().0.iter().enumerate() {
        let position = ((i as f32 + 0.5) / PERIOD as f32 - 0.5).max(0.0);
        let lower = position as usize;
        let upper = (lower + 1).min(phases.len() - 1);
        let fraction = position.fract();
        let voiced = pitch[i / PERIOD] > 10.0;
        let mut sample = bias;

        for j in 0..OVERTONES {
            let value = if voiced {
                let phase = (1.0 - fraction) * phases[lower][j] + fraction * phases[upper][j];
                phase.sin() * 0.1 + random[j] * 0.003
            } else {
                random[j] * (0.1 / 3.0)
            };

            sample += mix[j] * value;
        }
        samples.push(sample.tanh());
    }

    let spectrum = Fourier::new().transform(&samples);
    Tensor::from_vec(spectrum, (1, BINS * 2, length / HOP + 1), &Device::Cpu)
}

pub(super) fn waveform(output: &Tensor) -> Result<Vec<f32>> {
    let magnitude = output.narrow(1, 0, BINS)?.exp()?;
    let phase = output.narrow(1, BINS, BINS)?.sin()?;

    let spectrum = Tensor::cat(&[magnitude, phase], 1)?
        .flatten_all()?
        .to_vec1::<f32>()?;
    Ok(Fourier::new().inverse(&spectrum))
}

#[cfg(test)]
mod tests {
    use super::Fourier;

    #[test]
    fn centered_hann_transform_preserves_samples() {
        let x: Vec<_> = (0..600).map(|i| (i as f32 * 0.17).cos()).collect();
        let fft = Fourier::new();

        let y = fft.inverse(&fft.transform(&x));

        assert_eq!(x.len(), y.len());
        assert!(x.iter().zip(y).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
