use std::{array, sync::LazyLock};

const WEIGHTS: &[u8] = include_bytes!("../weights.bin");

static NETWORK: LazyLock<Vec<f32>> = LazyLock::new(|| {
    WEIGHTS
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| half(u16::from_le_bytes(*bytes)))
        .collect()
});

pub const HEADS: usize = 0;
pub const THINGS: usize = 1;

fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from(bits >> 10 & 0x1f);
    let fraction = f32::from(bits & 0x3ff) / 1024.0;

    sign * if exponent == 0 {
        fraction * 2_f32.powi(-14)
    } else {
        (1.0 + fraction) * 2_f32.powi(exponent - 15)
    }
}

pub struct Planes {
    pub width: usize,
    pub height: usize,
    values: Vec<f32>,
}

impl Planes {
    pub fn new(channels: usize, width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            values: vec![0.0; channels * width * height],
        }
    }

    fn area(&self) -> usize {
        self.width * self.height
    }

    fn channels(&self) -> usize {
        self.values.len() / self.area()
    }

    pub fn plane(&self, channel: usize) -> &[f32] {
        &self.values[channel * self.area()..][..self.area()]
    }

    pub fn plane_mut(&mut self, channel: usize) -> &mut [f32] {
        let area = self.area();

        &mut self.values[channel * area..][..area]
    }

    fn add(mut self, other: &Self) -> Self {
        for (value, more) in self.values.iter_mut().zip(&other.values) {
            *value += more;
        }
        self
    }

    fn doubled(&self) -> Self {
        let mut large = Self::new(self.channels(), 2 * self.width, 2 * self.height);

        for channel in 0..self.channels() {
            let source = self.plane(channel);
            let width = self.width;

            for (y, row) in large
                .plane_mut(channel)
                .chunks_exact_mut(2 * width)
                .enumerate()
            {
                let source = &source[y / 2 * width..][..width];

                for (pair, value) in row.as_chunks_mut::<2>().0.iter_mut().zip(source) {
                    *pair = [*value; 2];
                }
            }
        }
        large
    }
}

fn blend<const TAPS: usize>(row: &mut [f32], sources: [&[f32]; TAPS], weights: [f32; TAPS]) {
    let count = row.len();
    let sources = sources.map(|source| &source[..count]);

    for (x, value) in row.iter_mut().enumerate() {
        let mut sum = *value;

        for tap in 0..TAPS {
            sum += weights[tap] * sources[tap][x];
        }
        *value = sum;
    }
}

fn rectify(row: &mut [f32]) {
    for value in row {
        *value = value.max(0.0);
    }
}

struct Spread {
    width: usize,
    stride: usize,
    values: Vec<f32>,
}

impl Spread {
    fn new(plane: &[f32], width: usize, edge: usize, stride: usize) -> Self {
        let wide = (width + 2 * edge).next_multiple_of(stride);
        let mut values = vec![0.0; wide * plane.len() / width];

        for (row, source) in values
            .chunks_exact_mut(wide)
            .zip(plane.chunks_exact(width))
        {
            for (x, value) in source.iter().enumerate() {
                let x = x + edge;

                row[x / stride + x % stride * (wide / stride)] = *value;
            }
        }
        Self {
            width: wide,
            stride,
            values,
        }
    }

    fn taps<const TAPS: usize>(&self, row: usize) -> [&[f32]; TAPS] {
        let row = &self.values[row * self.width..][..self.width];
        let part = self.width / self.stride;

        array::from_fn(|tap| &row[tap % self.stride * part..][..part][tap / self.stride..])
    }
}

fn sweep<const SIZE: usize>(
    output: &mut [f32],
    width: usize,
    source: &Spread,
    height: usize,
    kernel: &[f32],
) {
    let edge = SIZE / 2;

    for (y, row) in output.chunks_exact_mut(width).enumerate() {
        for (line, weights) in kernel.as_chunks::<SIZE>().0.iter().enumerate() {
            let at = y * source.stride + line;

            if (edge..height + edge).contains(&at) {
                blend(row, source.taps::<SIZE>(at - edge), *weights);
            }
        }
    }
}

struct Reader<'a>(&'a [f32]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> &'a [f32] {
        let (taken, rest) = self.0.split_at(count);

        self.0 = rest;
        taken
    }

    fn stem(&mut self, input: &Planes, outputs: usize) -> Planes {
        let inputs = input.channels();
        let kernels = self.take(outputs * inputs * 9);
        let biases = self.take(outputs);
        let sources: Vec<_> = (0..inputs)
            .map(|channel| Spread::new(input.plane(channel), input.width, 1, 2))
            .collect();
        let mut output = Planes::new(outputs, input.width / 2, input.height / 2);
        let width = output.width;

        for (channel, kernels) in kernels.chunks_exact(inputs * 9).enumerate() {
            let plane = output.plane_mut(channel);

            plane.fill(biases[channel]);
            for (source, kernel) in sources.iter().zip(kernels.chunks_exact(9)) {
                sweep::<3>(plane, width, source, input.height, kernel);
            }
            rectify(plane);
        }
        output
    }

    fn sweep<const SIZE: usize>(&mut self, input: &Planes, stride: usize) -> Planes {
        let channels = input.channels();
        let kernels = self.take(channels * SIZE * SIZE);
        let biases = self.take(channels);
        let mut output = Planes::new(channels, input.width / stride, input.height / stride);
        let width = output.width;

        for (channel, kernel) in kernels.chunks_exact(SIZE * SIZE).enumerate() {
            let source = Spread::new(input.plane(channel), input.width, SIZE / 2, stride);
            let plane = output.plane_mut(channel);

            plane.fill(biases[channel]);
            sweep::<SIZE>(plane, width, &source, input.height, kernel);
            rectify(plane);
        }
        output
    }

    fn mix(&mut self, input: &Planes, outputs: usize) -> Planes {
        let inputs = input.channels();
        let weights = self.take(outputs * inputs);
        let biases = self.take(outputs);
        let mut output = Planes::new(outputs, input.width, input.height);

        for (channel, weights) in weights.chunks_exact(inputs).enumerate() {
            let plane = output.plane_mut(channel);

            plane.fill(biases[channel]);
            for (group, weights) in weights.as_chunks::<4>().0.iter().enumerate() {
                blend(
                    plane,
                    array::from_fn(|tap| input.plane(4 * group + tap)),
                    *weights,
                );
            }
        }
        output
    }

    fn joined(&mut self, input: &Planes, outputs: usize) -> Planes {
        let mut output = self.mix(input, outputs);

        rectify(&mut output.values);
        output
    }

    fn step<const SIZE: usize>(
        &mut self,
        input: &Planes,
        outputs: usize,
        stride: usize,
    ) -> Planes {
        let swept = self.sweep::<SIZE>(input, stride);
        let output = self.joined(&swept, outputs);

        if stride == 1 && outputs == input.channels() {
            output.add(input)
        } else {
            output
        }
    }
}

fn overview(input: &Planes) -> Planes {
    let mut means = Planes::new(input.channels(), 1, 1);

    for (channel, mean) in means.values.iter_mut().enumerate() {
        *mean = input.plane(channel).iter().sum::<f32>() / input.area() as f32;
    }
    means
}

pub fn run(picture: &Planes) -> Planes {
    let mut layers = Reader(&NETWORK);
    let stem = layers.stem(picture, 16);

    let fine = layers.step::<3>(&stem, 32, 2);
    let fine = layers.step::<3>(&fine, 32, 1);

    let mut medium = layers.step::<3>(&fine, 64, 2);
    for _ in 0..2 {
        medium = layers.step::<3>(&medium, 64, 1);
    }

    let mut coarse = layers.step::<3>(&medium, 96, 2);
    for _ in 0..3 {
        coarse = layers.step::<5>(&coarse, 96, 1);
    }

    let mut whole = layers.step::<3>(&coarse, 128, 2);
    for _ in 0..2 {
        whole = layers.step::<5>(&whole, 128, 1);
    }

    let mood = layers.joined(&overview(&whole), 128);
    for channel in 0..128 {
        let shift = mood.plane(channel)[0];

        for value in whole.plane_mut(channel) {
            *value += shift;
        }
    }

    let coarse = layers.joined(&whole, 96).doubled().add(&coarse);
    let coarse = layers.step::<3>(&coarse, 64, 1);

    let medium = layers.step::<3>(&coarse.doubled().add(&medium), 64, 1);
    let medium = layers.step::<3>(&medium, 32, 1);

    let fine = layers.step::<3>(&medium.doubled().add(&fine), 32, 1);
    let mut output = layers.mix(&fine, 2);

    for value in &mut output.values {
        *value = 1.0 / (1.0 + (-*value).exp());
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{NETWORK, Planes, half, run};

    #[test]
    fn half_numbers_are_read() {
        for (bits, value) in [
            (0x0000, 0.0),
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x3555, 0.333_251_95),
            (0x0001, 5.960_464_5e-8),
            (0x7bff, 65_504.0),
        ] {
            assert_eq!(half(bits), value);
        }
    }

    #[test]
    fn every_weight_has_its_place() {
        let counted = |channels: usize, outputs: usize, size: usize| {
            channels * (size * size + 1) + outputs * (channels + 1)
        };
        let steps = [
            (16, 32, 3),
            (32, 32, 3),
            (32, 64, 3),
            (64, 64, 3),
            (64, 64, 3),
            (64, 96, 3),
            (96, 96, 5),
            (96, 96, 5),
            (96, 96, 5),
            (96, 128, 3),
            (128, 128, 5),
            (128, 128, 5),
            (96, 64, 3),
            (64, 64, 3),
            (64, 32, 3),
            (32, 32, 3),
        ]
        .map(|(channels, outputs, size)| counted(channels, outputs, size))
        .iter()
        .sum::<usize>();

        assert_eq!(
            NETWORK.len(),
            16 * (27 + 1) + steps + 128 * 129 + 96 * 129 + 2 * 33
        );
        assert!(NETWORK.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn answers_are_shares_at_a_quarter_of_the_size() {
        let answer = run(&Planes::new(3, 224, 128));

        assert_eq!((answer.width, answer.height), (56, 32));
        for channel in 0..2 {
            assert!(
                answer
                    .plane(channel)
                    .iter()
                    .all(|value| (0.0..=1.0).contains(value))
            );
        }
    }
}
