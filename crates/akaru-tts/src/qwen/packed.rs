use std::arch::x86_64::{
    __m512, __m512i, _CMP_LT_OQ, _mm_storeu_ps, _mm_storeu_si128, _mm512_abs_ps, _mm512_add_ps,
    _mm512_castps512_ps128, _mm512_cmp_ps_mask, _mm512_cvtepi32_epi8, _mm512_cvtepi32_ps,
    _mm512_cvtps_epi32, _mm512_cvtusepi32_epi8, _mm512_div_ps, _mm512_dpbusd_epi32,
    _mm512_fmadd_ps, _mm512_fnmadd_ps, _mm512_load_si512, _mm512_loadu_ps, _mm512_mask_sub_epi8,
    _mm512_maskz_compress_ps, _mm512_max_ps, _mm512_mul_ps, _mm512_permute_ps,
    _mm512_reduce_add_ps, _mm512_reduce_max_ps, _mm512_roundscale_ps, _mm512_scalef_ps,
    _mm512_set1_ps, _mm512_setzero_ps, _mm512_setzero_si512, _mm512_storeu_ps,
};

use rayon::prelude::*;

pub(super) const BLOCK: usize = 128;
const LANES: usize = 16;
const LINES: usize = BLOCK / 64;

#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Line([i8; 64]);

#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Signal {
    sizes: [u8; 64],
    steps: [f32; LANES],
    negative: u64,
}

pub(super) struct Packed {
    lines: Vec<Line>,
    steps: Vec<f32>,
    width: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Block([Signal; LINES]);

impl Block {
    pub const EMPTY: Self = Self(
        [Signal {
            sizes: [0; 64],
            steps: [0.0; LANES],
            negative: 0,
        }; LINES],
    );
}

pub(super) fn supported() -> bool {
    is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512vl")
        && is_x86_feature_detected!("avx512vnni")
}

#[inline]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn round_weights(values: &[f32; 64]) -> (Line, f32) {
    let (groups, _) = values.as_chunks::<LANES>();
    let mut peak = _mm512_setzero_ps();

    for group in groups {
        peak = _mm512_max_ps(
            peak,
            _mm512_abs_ps(unsafe { _mm512_loadu_ps(group.as_ptr()) }),
        );
    }

    let step = _mm512_reduce_max_ps(peak).max(1e-20) / 127.0;
    let inverse = _mm512_set1_ps(step.recip());
    let mut line = Line([0; 64]);

    for (target, group) in line.0.as_chunks_mut::<LANES>().0.iter_mut().zip(groups) {
        let value = _mm512_mul_ps(unsafe { _mm512_loadu_ps(group.as_ptr()) }, inverse);
        let bytes = _mm512_cvtepi32_epi8(_mm512_cvtps_epi32(value));

        unsafe { _mm_storeu_si128(target.as_mut_ptr().cast(), bytes) };
    }
    (line, step)
}

#[inline]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn round_signal(values: &[f32; 64], signal: &mut Signal) {
    const FIRST_OF_EACH_FOUR: u16 = 0x1111;

    let fine = _mm512_set1_ps(1.0 / 255.0);
    let least = _mm512_set1_ps(1e-20);

    signal.negative = 0;
    for (i, group) in values.as_chunks::<LANES>().0.iter().enumerate() {
        let value = unsafe { _mm512_loadu_ps(group.as_ptr()) };
        let size = _mm512_abs_ps(value);
        let pair = _mm512_max_ps(size, _mm512_permute_ps::<0b10_11_00_01>(size));
        let peak = _mm512_max_ps(pair, _mm512_permute_ps::<0b01_00_11_10>(pair));
        let step = _mm512_mul_ps(_mm512_max_ps(peak, least), fine);

        let bytes = _mm512_cvtusepi32_epi8(_mm512_cvtps_epi32(_mm512_div_ps(size, step)));
        let steps = _mm512_castps512_ps128(_mm512_maskz_compress_ps(FIRST_OF_EACH_FOUR, step));
        let negative = _mm512_cmp_ps_mask::<_CMP_LT_OQ>(value, _mm512_setzero_ps());

        unsafe {
            _mm_storeu_si128(
                signal.sizes[i * LANES..][..LANES].as_mut_ptr().cast(),
                bytes,
            );
            _mm_storeu_ps(signal.steps[i * 4..][..4].as_mut_ptr(), steps);
        }
        signal.negative |= u64::from(negative) << (i * LANES);
    }
}

#[inline]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
pub(super) fn quantize(values: &[f32], blocks: &mut [Block]) {
    let signals = blocks.iter_mut().flat_map(|block| &mut block.0);

    for (values, signal) in values.as_chunks::<64>().0.iter().zip(signals) {
        round_signal(values, signal);
    }
}

impl Packed {
    pub fn new(halves: &[&[u8]], width: usize) -> Self {
        assert!(supported() && width.is_multiple_of(BLOCK));

        let (lines, steps) = halves
            .iter()
            .flat_map(|half| half.as_chunks::<128>().0)
            .collect::<Vec<_>>()
            .into_par_iter()
            .with_min_len(512)
            .map(|bytes| {
                let mut values = [0.0; 64];

                for (value, half) in values.iter_mut().zip(bytes.as_chunks::<2>().0) {
                    *value = f32::from_bits(u32::from(u16::from_le_bytes(*half)) << 16);
                }
                unsafe { round_weights(&values) }
            })
            .unzip();

        Self {
            lines,
            steps,
            width: width / 64,
        }
    }

    #[cfg(test)]
    pub fn rows(&self) -> usize {
        self.steps.len() / self.width
    }

    #[inline]
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    pub fn row(&self, row: usize, input: &[Block]) -> f32 {
        let span = row * self.width..(row + 1) * self.width;
        let weights = self.lines[span.clone()].iter().zip(&self.steps[span]);
        let none = _mm512_setzero_si512();
        let mut total = _mm512_setzero_ps();

        for ((line, step), signal) in weights.zip(input.iter().flat_map(|block| &block.0)) {
            unsafe {
                let line = _mm512_load_si512(line.0.as_ptr().cast::<__m512i>());
                let turned = _mm512_mask_sub_epi8(line, signal.negative, none, line);
                let sizes = _mm512_load_si512(signal.sizes.as_ptr().cast::<__m512i>());

                let sums = _mm512_cvtepi32_ps(_mm512_dpbusd_epi32(none, sizes, turned));
                let scaled = _mm512_mul_ps(sums, _mm512_loadu_ps(signal.steps.as_ptr()));

                total = _mm512_fmadd_ps(scaled, _mm512_set1_ps(*step), total);
            }
        }
        _mm512_reduce_add_ps(total)
    }
}

#[inline]
#[target_feature(enable = "avx512f")]
fn exponential(x: __m512) -> __m512 {
    let turns =
        _mm512_roundscale_ps::<8>(_mm512_mul_ps(x, _mm512_set1_ps(std::f32::consts::LOG2_E)));
    let rest = _mm512_fnmadd_ps(turns, _mm512_set1_ps(0.693_359_4), x);

    let rest = _mm512_fnmadd_ps(turns, _mm512_set1_ps(-2.121_944_4e-4), rest);
    let mut sum = _mm512_set1_ps(1.0 / 720.0);

    for factor in [1.0 / 120.0, 1.0 / 24.0, 1.0 / 6.0, 0.5, 1.0, 1.0] {
        sum = _mm512_fmadd_ps(sum, rest, _mm512_set1_ps(factor));
    }
    _mm512_scalef_ps(sum, turns)
}

#[inline]
#[target_feature(enable = "avx512f")]
pub(super) fn gate(open: &[f32; BLOCK], value: &mut [f32; BLOCK]) {
    let one = _mm512_set1_ps(1.0);

    for (open, value) in open
        .as_chunks::<LANES>()
        .0
        .iter()
        .zip(value.as_chunks_mut::<LANES>().0)
    {
        unsafe {
            let x = _mm512_loadu_ps(open.as_ptr());
            let share = _mm512_add_ps(one, exponential(_mm512_mul_ps(x, _mm512_set1_ps(-1.0))));
            let product = _mm512_mul_ps(_mm512_loadu_ps(value.as_ptr()), x);

            _mm512_storeu_ps(value.as_mut_ptr(), _mm512_div_ps(product, share));
        }
    }
}

#[inline]
#[target_feature(enable = "avx512f")]
pub(super) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [_mm512_setzero_ps(); 4];

    for (a, b) in a
        .as_chunks::<{ LANES * 4 }>()
        .0
        .iter()
        .zip(b.as_chunks::<{ LANES * 4 }>().0)
    {
        for (i, sum) in sums.iter_mut().enumerate() {
            *sum = unsafe {
                _mm512_fmadd_ps(
                    _mm512_loadu_ps(a[i * LANES..][..LANES].as_ptr()),
                    _mm512_loadu_ps(b[i * LANES..][..LANES].as_ptr()),
                    *sum,
                )
            };
        }
    }
    _mm512_reduce_add_ps(_mm512_add_ps(
        _mm512_add_ps(sums[0], sums[1]),
        _mm512_add_ps(sums[2], sums[3]),
    ))
}

#[inline]
#[target_feature(enable = "avx512f")]
pub(super) fn normalize(input: &[f32], scale: &[f32], eps: f32, output: &mut [f32]) {
    let mean = dot(input, input) / input.len() as f32;
    let factor = _mm512_set1_ps((mean + eps).sqrt().recip());

    for ((x, scale), out) in input
        .as_chunks::<LANES>()
        .0
        .iter()
        .zip(scale.as_chunks::<LANES>().0)
        .zip(output.as_chunks_mut::<LANES>().0)
    {
        unsafe {
            let value = _mm512_mul_ps(_mm512_loadu_ps(x.as_ptr()), factor);

            _mm512_storeu_ps(
                out.as_mut_ptr(),
                _mm512_mul_ps(value, _mm512_loadu_ps(scale.as_ptr())),
            );
        }
    }
}

#[inline]
#[target_feature(enable = "avx512f")]
pub(super) fn rotate(values: &mut [f32; BLOCK], rotation: &[f32]) {
    let (low, high) = values.split_at_mut(BLOCK / 2);
    let (cosines, sines) = rotation.split_at(BLOCK / 2);

    for i in 0..BLOCK / 2 {
        let (a, b) = (low[i], high[i]);

        low[i] = a * cosines[i] - b * sines[i];
        high[i] = a * sines[i] + b * cosines[i];
    }
}

#[inline]
#[target_feature(enable = "avx512f")]
pub(super) fn attend(
    query: &[f32],
    keys: &[f32],
    values: &[f32],
    scores: &mut Vec<f32>,
    context: &mut [f32; BLOCK],
) {
    let scale = (BLOCK as f32).sqrt().recip();

    scores.clear();
    scores.extend(
        keys.as_chunks::<BLOCK>()
            .0
            .iter()
            .map(|key| dot(query, key) * scale),
    );

    let count = scores.len();
    let best = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);

    scores.resize(count.next_multiple_of(LANES), f32::NEG_INFINITY);

    let mut total = _mm512_setzero_ps();

    for group in scores.as_chunks_mut::<LANES>().0 {
        unsafe {
            let shifted = _mm512_add_ps(_mm512_loadu_ps(group.as_ptr()), _mm512_set1_ps(-best));
            let share = exponential(_mm512_max_ps(shifted, _mm512_set1_ps(-100.0)));

            _mm512_storeu_ps(group.as_mut_ptr(), share);
        }
    }
    for score in &mut scores[count..] {
        *score = 0.0;
    }
    for group in scores.as_chunks::<LANES>().0 {
        total = _mm512_add_ps(total, unsafe { _mm512_loadu_ps(group.as_ptr()) });
    }

    let whole = _mm512_reduce_add_ps(total).recip();
    let mut sums = [_mm512_setzero_ps(); BLOCK / LANES];

    for (score, value) in scores[..count].iter().zip(values.as_chunks::<BLOCK>().0) {
        let share = _mm512_set1_ps(score * whole);

        for (sum, part) in sums.iter_mut().zip(value.as_chunks::<LANES>().0) {
            *sum = _mm512_fmadd_ps(share, unsafe { _mm512_loadu_ps(part.as_ptr()) }, *sum);
        }
    }
    for (out, sum) in context.as_chunks_mut::<LANES>().0.iter_mut().zip(sums) {
        unsafe { _mm512_storeu_ps(out.as_mut_ptr(), sum) };
    }
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, Block, Packed, attend, gate, normalize, quantize, supported};

    fn wave(count: usize, step: f32) -> Vec<f32> {
        (0..count).map(|i| (i as f32 * step + 0.1).sin()).collect()
    }

    fn halves(values: &[f32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|x| ((x.to_bits() >> 16) as u16).to_le_bytes())
            .collect()
    }

    #[test]
    fn packed_rows_stay_close_to_the_exact_products() {
        if !supported() {
            return;
        }

        let weights = halves(&wave(47 * 256, 0.056));
        let input = wave(256, 0.061);
        let packed = Packed::new(&[&weights], 256);
        let mut blocks = [Block::EMPTY; 2];

        unsafe { quantize(&input, &mut blocks) };

        assert_eq!(packed.rows(), 47);

        for (row, weights) in weights.as_chunks::<512>().0.iter().enumerate() {
            let exact = weights
                .as_chunks::<2>()
                .0
                .iter()
                .zip(&input)
                .map(|(half, x)| f32::from_bits(u32::from(u16::from_le_bytes(*half)) << 16) * x)
                .sum::<f32>();
            let packed = unsafe { packed.row(row, &blocks) };

            assert!((exact - packed).abs() < 0.3, "{row}: {exact} {packed}");
        }
    }

    #[test]
    fn silence_stays_silent() {
        if !supported() {
            return;
        }

        let weights = halves(&wave(3 * 128, 0.3));
        let packed = Packed::new(&[&weights], 128);
        let mut blocks = [Block::EMPTY];

        unsafe { quantize(&[0.0; BLOCK], &mut blocks) };

        assert!((0..3).all(|row| unsafe { packed.row(row, &blocks) }.abs() < 1e-6));
    }

    #[test]
    fn gates_norms_and_attention_match_plain_arithmetic() {
        if !supported() {
            return;
        }

        let open = wave(BLOCK, 0.7).try_into().unwrap();
        let source = wave(BLOCK, 0.2);
        let mut gated = source.clone().try_into().unwrap();
        let mut normal = vec![0.0; BLOCK];

        unsafe {
            gate(&open, &mut gated);
            normalize(&source, &open, 1e-6, &mut normal);
        }

        let mean = source.iter().map(|x| x * x).sum::<f32>() / BLOCK as f32;

        for i in 0..BLOCK {
            let expected = source[i] * open[i] / (1.0 + (-open[i]).exp());

            assert!((gated[i] - expected).abs() < 1e-5);
            assert!((normal[i] - source[i] * open[i] / (mean + 1e-6).sqrt()).abs() < 1e-5);
        }

        let keys = wave(BLOCK * 5, 0.31);
        let values = wave(BLOCK * 5, 0.17);
        let mut context = [0.0; BLOCK];
        let scores = keys
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .map(|key| {
                let sum = key.iter().zip(&source).map(|(a, b)| a * b).sum::<f32>();

                (sum / (BLOCK as f32).sqrt()).exp()
            })
            .collect::<Vec<_>>();
        let whole = scores.iter().sum::<f32>();

        unsafe { attend(&source, &keys, &values, &mut Vec::new(), &mut context) };

        for (i, actual) in context.iter().enumerate() {
            let expected = (0..5)
                .map(|p| scores[p] / whole * values[p * BLOCK + i])
                .sum::<f32>();

            assert!((actual - expected).abs() < 1e-5, "{actual} {expected}");
        }
    }
}
