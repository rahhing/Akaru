use std::arch::x86_64::{
    _mm512_add_ps, _mm512_fmadd_ps, _mm512_loadu_ps, _mm512_set1_ps, _mm512_setzero_ps,
    _mm512_storeu_ps,
};

use rayon::prelude::*;

use super::{
    Error,
    checkpoint::Checkpoint,
    decoder::{DILATIONS, KERNEL, Outline},
};
use crate::waves;

const LANES: usize = 16;
const GROUP: usize = 3 * LANES;
const TILE: usize = 8;
const DEPTH: usize = 256;
const PORTION: usize = 64;
const SEGMENT: usize = 32;
const HEAVY: usize = 256 * 1024;

type Tails<'a> = std::slice::IterMut<'a, Vec<f32>>;

fn portion(rows: usize) -> usize {
    (rows / (2 * rayon::current_num_threads()))
        .next_multiple_of(TILE)
        .clamp(TILE, PORTION)
}

struct Filter {
    weights: Vec<f32>,
    bias: Vec<f32>,
    input: usize,
    output: usize,
    taps: usize,
    dilation: usize,
    stride: usize,
}

struct Curve {
    alpha: Vec<f32>,
    beta: Vec<f32>,
}

struct Residual {
    first: Curve,
    dilated: Filter,
    second: Curve,
    pointwise: Filter,
}

struct Stage {
    curve: Curve,
    raise: Filter,
    residuals: Vec<Residual>,
}

pub(super) struct Waveform {
    entry: Filter,
    stages: Vec<Stage>,
    curve: Curve,
    exit: Filter,
}

pub(super) fn supported() -> bool {
    is_x86_feature_detected!("avx512f")
}

#[inline]
#[target_feature(enable = "avx512f")]
unsafe fn tile<const ROWS: usize>(
    inputs: [&[f32]; ROWS],
    weights: &[f32],
    output: &mut [f32],
    step: usize,
) {
    assert!(output.len() >= (ROWS - 1) * step + GROUP);
    assert!(inputs.iter().all(|row| row.len() * GROUP >= weights.len()));

    let mut sums = [[_mm512_setzero_ps(); 3]; ROWS];

    for (depth, weights) in weights.as_chunks::<GROUP>().0.iter().enumerate() {
        let lanes: [_; 3] =
            std::array::from_fn(|i| unsafe { _mm512_loadu_ps(weights.as_ptr().add(i * LANES)) });

        for (row, input) in sums.iter_mut().zip(&inputs) {
            let value = _mm512_set1_ps(unsafe { *input.get_unchecked(depth) });

            for (sum, lane) in row.iter_mut().zip(lanes) {
                *sum = _mm512_fmadd_ps(value, lane, *sum);
            }
        }
    }
    for (index, row) in sums.into_iter().enumerate() {
        for (i, sum) in row.into_iter().enumerate() {
            unsafe {
                let target = output.as_mut_ptr().add(index * step + i * LANES);
                let before = _mm512_loadu_ps(target);

                _mm512_storeu_ps(target, _mm512_add_ps(sum, before));
            }
        }
    }
}

impl Filter {
    fn new(
        (input, output): (usize, usize),
        (taps, dilation, stride): (usize, usize, usize),
        bias: Vec<f32>,
        weight: impl Fn(usize, usize, usize, usize) -> f32 + Sync,
    ) -> Self {
        let padded = output.next_multiple_of(GROUP);
        let part = taps * input * GROUP;

        let mut weights = vec![0.0; stride * padded / GROUP * part];
        let mut bias = bias;

        weights
            .par_chunks_mut(part)
            .enumerate()
            .for_each(|(index, part)| {
                let (phase, group) = (index / (padded / GROUP), index % (padded / GROUP));

                for (place, value) in part.iter_mut().enumerate() {
                    let (tap, from) = (place / GROUP / input, place / GROUP % input);
                    let to = group * GROUP + place % GROUP;

                    if to < output {
                        *value = weight(phase, tap, from, to);
                    }
                }
            });
        bias.resize(padded, 0.0);

        Self {
            weights,
            bias,
            input,
            output: padded,
            taps,
            dilation,
            stride,
        }
    }

    fn causal(
        checkpoint: &Checkpoint,
        name: &str,
        (input, output): (usize, usize),
        (kernel, dilation): (usize, usize),
    ) -> Result<Self, Error> {
        let weights =
            checkpoint.values(&format!("{name}.conv.weight"), &[output, input, kernel])?;
        let bias = checkpoint.values(&format!("{name}.conv.bias"), &[output])?;

        Ok(Self::new(
            (input, output),
            (kernel, dilation, 1),
            bias,
            |_, tap, from, to| weights[(to * input + from) * kernel + kernel - 1 - tap],
        ))
    }

    fn raising(
        checkpoint: &Checkpoint,
        name: &str,
        (input, output): (usize, usize),
        stride: usize,
    ) -> Result<Self, Error> {
        let kernel = 2 * stride;
        let weights =
            checkpoint.values(&format!("{name}.conv.weight"), &[input, output, kernel])?;
        let bias = checkpoint.values(&format!("{name}.conv.bias"), &[output])?;

        Ok(Self::new(
            (input, output),
            (2, 1, stride),
            bias,
            |phase, tap, from, to| weights[(from * output + to) * kernel + phase + tap * stride],
        ))
    }

    fn apply(&self, input: &[f32], tail: &mut Vec<f32>) -> Vec<f32> {
        let rows = input.len() / self.input;
        let step = self.stride * self.output;
        let portion = if self.weights.len() > HEAVY {
            rows.div_ceil(rayon::current_num_threads())
                .next_multiple_of(TILE)
        } else {
            portion(rows)
        };

        let mut output = vec![0.0; rows * step];

        tail.resize(self.reach() * self.input, 0.0);
        tail.extend_from_slice(input);
        output
            .par_chunks_mut(portion * step)
            .enumerate()
            .for_each(|(index, output)| unsafe { self.portion(tail, index * portion, output) });
        tail.drain(..rows * self.input);
        output
    }

    fn reach(&self) -> usize {
        (self.taps - 1) * self.dilation
    }

    #[target_feature(enable = "avx512f")]
    unsafe fn portion(&self, input: &[f32], first: usize, output: &mut [f32]) {
        let step = self.stride * self.output;
        let rows = output.len() / step;
        let groups = self.output / GROUP;

        for row in output.chunks_exact_mut(self.output) {
            row.copy_from_slice(&self.bias);
        }
        for (index, weights) in self
            .weights
            .chunks_exact(self.taps * self.input * GROUP)
            .enumerate()
        {
            let place = index / groups * self.output + index % groups * GROUP;

            for (tap, weights) in weights.chunks_exact(self.input * GROUP).enumerate() {
                let start = first + self.reach() - tap * self.dilation;
                let input = &input[start * self.input..];

                for (part, weights) in weights.chunks(DEPTH * GROUP).enumerate() {
                    let row = |index: usize| {
                        &input[index * self.input + part * DEPTH..(index + 1) * self.input]
                    };
                    let whole = rows / TILE * TILE;

                    for start in (0..whole).step_by(TILE) {
                        unsafe {
                            tile::<TILE>(
                                std::array::from_fn(|i| row(start + i)),
                                weights,
                                &mut output[start * step + place..],
                                step,
                            );
                        }
                    }
                    for start in whole..rows {
                        unsafe {
                            tile::<1>(
                                [row(start)],
                                weights,
                                &mut output[start * step + place..],
                                step,
                            );
                        }
                    }
                }
            }
        }
    }
}

impl Curve {
    fn load(checkpoint: &Checkpoint, name: &str, width: usize) -> Result<Self, Error> {
        let values = |part: &str| checkpoint.values(&format!("{name}.{part}"), &[width]);

        Ok(Self {
            alpha: values("alpha")?.into_iter().map(f32::exp).collect(),
            beta: values("beta")?
                .into_iter()
                .map(|x| (x.exp() + 1e-9).recip())
                .collect(),
        })
    }

    fn apply(&self, values: &mut [f32]) {
        let width = self.alpha.len();

        values
            .par_chunks_mut(portion(values.len() / width) * width)
            .for_each(|rows| waves::snakes(rows, &self.alpha, &self.beta));
    }
}

impl Residual {
    fn apply(&self, values: &mut [f32], tails: &mut Tails<'_>) {
        let mut hidden = values.to_vec();

        self.first.apply(&mut hidden);

        let mut hidden = self.dilated.apply(&hidden, tails.next().unwrap());

        self.second.apply(&mut hidden);

        let change = self.pointwise.apply(&hidden, tails.next().unwrap());

        let width = self.pointwise.output;
        let part = portion(values.len() / width) * width;

        values
            .par_chunks_mut(part)
            .zip(change.par_chunks(part))
            .for_each(|(values, change)| {
                for (value, change) in values.iter_mut().zip(change) {
                    *value += change;
                }
            });
    }
}

impl Waveform {
    pub fn load(checkpoint: &Checkpoint, outline: &Outline) -> Result<Self, Error> {
        let prefix = "decoder.decoder";
        let mut width = outline.widest;

        let entry = Filter::causal(
            checkpoint,
            &format!("{prefix}.0"),
            (outline.latent, width),
            (KERNEL, 1),
        )?;
        let stages = outline
            .rates
            .iter()
            .enumerate()
            .map(|(index, &stride)| {
                let block = format!("{prefix}.{}.block", index + 1);
                let curve = Curve::load(checkpoint, &format!("{block}.0"), width)?;
                let raise = Filter::raising(
                    checkpoint,
                    &format!("{block}.1"),
                    (width, width / 2),
                    stride,
                )?;

                width /= 2;

                let residuals = DILATIONS
                    .into_iter()
                    .enumerate()
                    .map(|(index, dilation)| {
                        let name = format!("{block}.{}", index + 2);

                        Ok(Residual {
                            first: Curve::load(checkpoint, &format!("{name}.act1"), width)?,
                            dilated: Filter::causal(
                                checkpoint,
                                &format!("{name}.conv1"),
                                (width, width),
                                (KERNEL, dilation),
                            )?,
                            second: Curve::load(checkpoint, &format!("{name}.act2"), width)?,
                            pointwise: Filter::causal(
                                checkpoint,
                                &format!("{name}.conv2"),
                                (width, width),
                                (1, 1),
                            )?,
                        })
                    })
                    .collect::<Result<_, Error>>()?;

                Ok(Stage {
                    curve,
                    raise,
                    residuals,
                })
            })
            .collect::<Result<_, Error>>()?;
        let tail = outline.rates.len() + 1;

        Ok(Self {
            entry,
            stages,
            curve: Curve::load(checkpoint, &format!("{prefix}.{tail}"), width)?,
            exit: Filter::causal(
                checkpoint,
                &format!("{prefix}.{}", tail + 1),
                (width, 1),
                (KERNEL, 1),
            )?,
        })
    }

    pub fn fits(outline: &Outline) -> bool {
        supported() && (outline.widest >> outline.rates.len()).is_multiple_of(GROUP)
    }

    pub fn play(&self, latents: &[f32], keep: usize) -> Vec<f32> {
        let entered = self.entry.apply(latents, &mut Vec::new());
        let start = entered.len().saturating_sub(keep * self.entry.output);
        let mut tails = vec![Vec::new(); self.filters()];

        entered[start..]
            .chunks(SEGMENT * self.entry.output)
            .flat_map(|segment| self.segment(segment.to_vec(), tails.iter_mut()))
            .collect()
    }

    fn filters(&self) -> usize {
        let raised = self
            .stages
            .iter()
            .map(|stage| 1 + 2 * stage.residuals.len());

        raised.sum::<usize>() + 1
    }

    fn segment(&self, mut values: Vec<f32>, mut tails: Tails<'_>) -> Vec<f32> {
        for stage in &self.stages {
            stage.curve.apply(&mut values);
            values = stage.raise.apply(&values, tails.next().unwrap());
            for residual in &stage.residuals {
                residual.apply(&mut values, &mut tails);
            }
        }
        self.curve.apply(&mut values);

        self.exit
            .apply(&values, tails.next().unwrap())
            .chunks_exact(self.exit.output)
            .map(|row| row[0].clamp(-1.0, 1.0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use candle_core::{Device, Tensor};

    use super::{Filter, supported};

    fn wave(count: usize, step: f32) -> Vec<f32> {
        (0..count).map(|i| (i as f32 * step + 0.2).sin()).collect()
    }

    fn turned(values: Tensor) -> Vec<f32> {
        values
            .squeeze(0)
            .unwrap()
            .t()
            .unwrap()
            .contiguous()
            .unwrap()
            .flatten_all()
            .unwrap()
            .to_vec1()
            .unwrap()
    }

    fn close(ours: &[f32], theirs: &[f32]) {
        assert_eq!(ours.len(), theirs.len());

        for (a, b) in ours.iter().zip(theirs) {
            assert!((a - b).abs() < 2e-3, "{a} {b}");
        }
    }

    fn in_pieces(filter: &Filter, source: &[f32]) -> Vec<f32> {
        let mut tail = Vec::new();

        source
            .chunks(50 * filter.input)
            .flat_map(|piece| filter.apply(piece, &mut tail))
            .collect()
    }

    #[test]
    fn filters_give_the_same_sound_as_plain_convolutions() {
        if !supported() {
            return;
        }

        let device = Device::Cpu;
        let (input, output, rows) = (300, 96, 141);

        let source = wave(rows * input, 0.37);
        let tensor = Tensor::from_slice(&source, (rows, input), &device)
            .unwrap()
            .t()
            .unwrap()
            .unsqueeze(0)
            .unwrap()
            .contiguous()
            .unwrap();
        let bias = wave(output, 0.9);
        let shift = Tensor::from_slice(&bias, (1, output, 1), &device).unwrap();

        for (kernel, dilation) in [(7, 3), (1, 1)] {
            let weights = wave(output * input * kernel, 0.013);
            let filter = Filter::new(
                (input, output),
                (kernel, dilation, 1),
                bias.clone(),
                |_, tap, from, to| weights[(to * input + from) * kernel + kernel - 1 - tap],
            );
            let weights = Tensor::from_slice(&weights, (output, input, kernel), &device).unwrap();
            let expected = tensor
                .pad_with_zeros(2, (kernel - 1) * dilation, 0)
                .unwrap()
                .conv1d(&weights, 0, 1, dilation, 1)
                .unwrap()
                .broadcast_add(&shift)
                .unwrap();

            close(&in_pieces(&filter, &source), &turned(expected));
        }

        let stride = 5;
        let kernel = 2 * stride;
        let weights = wave(output * input * kernel, 0.017);

        let filter = Filter::new(
            (input, output),
            (2, 1, stride),
            bias.clone(),
            |phase, tap, from, to| weights[(from * output + to) * kernel + phase + tap * stride],
        );
        let weights = Tensor::from_slice(&weights, (input, output, kernel), &device).unwrap();
        let expected = tensor
            .conv_transpose1d(&weights, 0, 0, stride, 1, 1)
            .unwrap()
            .narrow(2, 0, rows * stride)
            .unwrap()
            .broadcast_add(&shift)
            .unwrap();

        close(&in_pieces(&filter, &source), &turned(expected));
    }
}
