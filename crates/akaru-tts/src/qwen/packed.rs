use std::arch::x86_64::{
    __m512i, _mm512_cvtepi32_ps, _mm512_dpbusd_epi32, _mm512_fmadd_ps, _mm512_loadu_si512,
    _mm512_reduce_add_ps, _mm512_set1_ps, _mm512_setzero_ps, _mm512_setzero_si512,
};

use candle_core::{CpuStorage, Result, Storage, Tensor};
use rayon::prelude::*;

const BLOCK: usize = 128;

struct Block {
    values: [i8; BLOCK],
    scale: f32,
    bias: i32,
}

impl Block {
    fn quantize(data: [f32; BLOCK], unsigned: bool) -> Self {
        let peak = data.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
        let scale = peak.max(1e-20) / 127.0;
        let inverse = scale.recip();
        let mut values = data.map(|x| (x * inverse).round_ties_even() as i8);
        let mut bias = 0;

        if unsigned {
            for value in &mut values {
                *value ^= i8::MIN;
            }
        } else {
            bias = values.iter().map(|x| i32::from(*x)).sum::<i32>() * 128;
        }

        Self {
            values,
            scale,
            bias,
        }
    }
}

pub(super) struct Packed {
    blocks: Vec<Block>,
    width: usize,
}

impl Packed {
    pub fn from_weights(weights: &Tensor, width: usize) -> Option<Self> {
        if width == 0 || !width.is_multiple_of(BLOCK) || !is_x86_feature_detected!("avx512vnni") {
            return None;
        }

        let (storage, layout) = weights.storage_and_layout();
        let Storage::Cpu(CpuStorage::BF16(values)) = &*storage else {
            return None;
        };
        let (start, end) = layout.contiguous_offsets()?;

        let blocks = values[start..end]
            .as_chunks::<BLOCK>()
            .0
            .par_iter()
            .with_min_len(512)
            .map(|w| Block::quantize(w.map(|x| x.to_f32()), false))
            .collect();

        Some(Self { blocks, width })
    }

    pub fn project(&self, x: &Tensor) -> Result<Tensor> {
        let (rows, width) = x.dims2()?;

        if width != self.width {
            return Err(candle_core::Error::ShapeMismatchBinaryOp {
                lhs: x.shape().clone(),
                rhs: (self.width, self.blocks.len() * BLOCK / self.width).into(),
                op: "matmul",
            }
            .bt());
        }

        let values = x.flatten_all()?.to_vec1::<f32>()?;
        let inputs = values
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .map(|v| Block::quantize(*v, true))
            .collect::<Vec<_>>();
        let stride = self.width / BLOCK;
        let output = self.blocks.len() / stride;

        let mut projected = vec![0.0; rows * output];

        projected
            .par_chunks_mut(32)
            .enumerate()
            .for_each(|(i, chunk)| {
                let start = i * 32;
                for (j, value) in chunk.iter_mut().enumerate() {
                    let row = (start + j) / output * stride;
                    let col = (start + j) % output * stride;

                    *value =
                        unsafe { dot(&inputs[row..row + stride], &self.blocks[col..col + stride]) };
                }
            });

        Tensor::from_vec(projected, (rows, output), x.device())
    }
}

#[target_feature(enable = "avx512vnni")]
fn dot(input: &[Block], weights: &[Block]) -> f32 {
    let mut total = _mm512_setzero_ps();
    let mut bias = 0.0;

    for (x, w) in input.iter().zip(weights) {
        let mut acc = _mm512_setzero_si512();

        for (a, b) in x
            .values
            .as_chunks::<64>()
            .0
            .iter()
            .zip(w.values.as_chunks::<64>().0)
        {
            let a = unsafe { _mm512_loadu_si512(a.as_ptr().cast::<__m512i>()) };
            let b = unsafe { _mm512_loadu_si512(b.as_ptr().cast::<__m512i>()) };

            acc = _mm512_dpbusd_epi32(acc, a, b);
        }

        let scale = x.scale * w.scale;

        total = _mm512_fmadd_ps(_mm512_cvtepi32_ps(acc), _mm512_set1_ps(scale), total);
        bias += scale * w.bias as f32;
    }

    _mm512_reduce_add_ps(total) - bias
}

#[cfg(test)]
mod tests {
    use candle_core::{DType, Device, Tensor};

    use super::{BLOCK, Block, Packed};

    #[test]
    fn block_scaling_includes_silence_and_both_signs() {
        let silence = Block::quantize([0.; BLOCK], false);
        let mut values = [0.; BLOCK];

        values[..3].copy_from_slice(&[-3., 0., 3.]);

        let signed = Block::quantize(values, false);
        let shifted = Block::quantize(values, true);

        assert_eq!(silence.values, [0; BLOCK]);
        assert_eq!(silence.bias, 0);
        assert_eq!(&signed.values[..3], &[-127, 0, 127]);
        assert_eq!(&shifted.values[..3], &[1, -128, -1]);
    }

    #[test]
    fn multirow_projection_stays_close_to_the_dense_product() {
        if !is_x86_feature_detected!("avx512vnni") {
            return;
        }

        let matrix = |rows: usize, step: f32| {
            let data = (0..rows * 256)
                .map(|i| (i as f32 * step + 0.1f32).sin())
                .collect::<Vec<_>>();
            Tensor::from_vec(data, (rows, 256), &Device::Cpu).unwrap()
        };
        let weights = matrix(47, 0.056f32).to_dtype(DType::BF16).unwrap();
        let inputs = matrix(3, 0.061f32);
        let packed = Packed::from_weights(&weights, 256).unwrap();

        let actual = packed.project(&inputs).unwrap();
        let dense = inputs
            .matmul(&weights.to_dtype(DType::F32).unwrap().t().unwrap())
            .unwrap();

        let error = (&actual - dense)
            .unwrap()
            .abs()
            .unwrap()
            .max_all()
            .unwrap()
            .to_scalar::<f32>()
            .unwrap();

        assert_eq!(actual.dims(), &[3, 47]);
        assert!(error < 1., "{error}");
        assert!(packed.project(&inputs.narrow(1, 0, 128).unwrap()).is_err());
    }
}
