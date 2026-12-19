use candle_core::{CpuStorage, DType, Module, Result, Storage, Tensor};
use candle_nn::{
    RmsNorm, VarBuilder, kv_cache::KvCache, ops::softmax_last_dim, rms_norm, rotary_emb::rope,
};
use candle_transformers::utils::{build_additive_causal_mask, repeat_kv};
use rayon::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Config {
    pub hidden_size: usize,
    intermediate_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    num_key_value_heads: usize,
    head_dim: usize,
    rms_norm_eps: f64,
    rope_theta: f64,
    sliding_window: Option<usize>,
}

pub(super) enum Projection {
    Dense(Tensor),
    #[cfg(target_arch = "x86_64")]
    Packed(super::packed::Packed),
}

impl Projection {
    pub fn load(input: usize, output: usize, vb: VarBuilder) -> Result<Self> {
        let weights = vb.get((output, input), "weight")?;

        #[cfg(target_arch = "x86_64")]
        if let Some(matrix) = super::packed::Packed::from_weights(&weights, input) {
            return Ok(Self::Packed(matrix));
        }

        Ok(Self::Dense(weights))
    }
}

impl Module for Projection {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        let (rows, width) = x.dims2()?;
        let matrix = match self {
            Self::Dense(matrix) => matrix,
            #[cfg(target_arch = "x86_64")]
            Self::Packed(matrix) => return matrix.project(x),
        };
        let (output, input) = matrix.dims2()?;

        if rows <= 2
            && width == input
            && width.is_multiple_of(16)
            && let (storage, layout) = matrix.storage_and_layout()
            && let Storage::Cpu(CpuStorage::BF16(weights)) = &*storage
        {
            let start = layout.start_offset();
            let weights = &weights[start..start + input * output];
            let values = x.flatten_all()?.to_vec1::<f32>()?;
            let mut projected = Vec::with_capacity(rows * output);

            for row in values.chunks_exact(width) {
                let products = weights.par_chunks_exact(width).with_min_len(32).map(|w| {
                    let mut sums = [0f32; 16];

                    for (a, b) in row.as_chunks::<16>().0.iter().zip(w.as_chunks::<16>().0) {
                        for i in 0..16 {
                            sums[i] += a[i] * f32::from_bits(u32::from(b[i].to_bits()) << 16);
                        }
                    }

                    sums.into_iter().sum::<f32>()
                });

                projected.par_extend(products);
            }
            return Tensor::from_vec(projected, (rows, output), x.device());
        }

        x.matmul(&matrix.to_dtype(x.dtype())?.t()?)
    }
}

struct Attention {
    query: Projection,
    key: Projection,
    value: Projection,
    out: Projection,
    norms: Option<(RmsNorm, RmsNorm)>,
    heads: usize,
    kv_heads: usize,
    dim: usize,
}

struct Positions {
    cos: Tensor,
    sin: Tensor,
    mask: Option<Tensor>,
}

impl Attention {
    fn load(config: &Config, vb: VarBuilder, compute: DType) -> Result<Self> {
        let width = config.hidden_size;
        let heads = config.num_attention_heads;
        let kv_heads = config.num_key_value_heads;
        let dim = config.head_dim;
        let norms = if config.sliding_window.is_some() {
            None
        } else {
            let norm = |name| rms_norm(dim, config.rms_norm_eps, vb.pp(name).to_dtype(compute));

            Some((norm("q_norm")?, norm("k_norm")?))
        };

        Ok(Self {
            query: Projection::load(width, heads * dim, vb.pp("q_proj"))?,
            key: Projection::load(width, kv_heads * dim, vb.pp("k_proj"))?,
            value: Projection::load(width, kv_heads * dim, vb.pp("v_proj"))?,
            out: Projection::load(heads * dim, width, vb.pp("o_proj"))?,
            norms,
            heads,
            kv_heads,
            dim,
        })
    }

    fn forward(&self, x: &Tensor, pos: &Positions, cache: Option<&mut KvCache>) -> Result<Tensor> {
        let length = x.dim(0)?;
        let split = |projection: &Projection, heads| {
            x.apply(projection)?
                .reshape((1, length, heads, self.dim))?
                .transpose(1, 2)?
                .contiguous()
        };
        let mut query = split(&self.query, self.heads)?;
        let mut key = split(&self.key, self.kv_heads)?;
        let value = split(&self.value, self.kv_heads)?;

        if let Some((q, k)) = &self.norms {
            query = query.apply(q)?;
            key = key.apply(k)?;
        }

        let query = rope(&query, &pos.cos, &pos.sin)?;
        let key = rope(&key, &pos.cos, &pos.sin)?;
        let (key, value) = match cache {
            Some(cache) => cache.append(&key, &value)?,
            None => (key, value),
        };
        let groups = self.heads / self.kv_heads;

        if length == 1
            && let Some(context) = single_token_attention(&query, &key, &value, groups)?
        {
            return context.apply(&self.out);
        }

        let key = repeat_kv(key, groups)?;
        let value = repeat_kv(value, groups)?;
        let scores = (query.matmul(&key.t()?)? / (self.dim as f64).sqrt())?;
        let scores = match &pos.mask {
            Some(mask) => scores.broadcast_add(mask)?,
            None => scores,
        };

        let context = softmax_last_dim(&scores)?.matmul(&value)?;

        context
            .transpose(1, 2)?
            .reshape((length, self.heads * self.dim))?
            .apply(&self.out)
    }
}

fn single_token_attention(
    query: &Tensor,
    key: &Tensor,
    value: &Tensor,
    groups: usize,
) -> Result<Option<Tensor>> {
    let (_, heads, _, dim) = query.dims4()?;
    let length = key.dim(2)?;
    let (qs, q) = query.storage_and_layout();
    let (ks, k) = key.storage_and_layout();
    let (vs, v) = value.storage_and_layout();

    let (
        Storage::Cpu(CpuStorage::F32(queries)),
        Storage::Cpu(CpuStorage::F32(keys)),
        Storage::Cpu(CpuStorage::F32(values)),
    ) = (&*qs, &*ks, &*vs)
    else {
        return Ok(None);
    };

    if !dim.is_multiple_of(8)
        || q.stride()[3] != 1
        || k.stride()[2..] != [dim, 1]
        || v.stride()[2..] != [dim, 1]
    {
        return Ok(None);
    }

    let scale = (dim as f32).sqrt().recip();
    let mut scores = vec![0.; length];
    let mut context = vec![0.; heads * dim];

    for (head, output) in context.chunks_exact_mut(dim).enumerate() {
        let q_start = q.start_offset() + head * q.stride()[1];
        let k_start = k.start_offset() + head / groups * k.stride()[1];
        let v_start = v.start_offset() + head / groups * v.stride()[1];
        let row = &queries[q_start..q_start + dim];
        let mut max = f32::NEG_INFINITY;

        for (score, key) in scores.iter_mut().zip(keys[k_start..].chunks_exact(dim)) {
            let mut sums = [0.; 8];

            for (a, b) in row.as_chunks::<8>().0.iter().zip(key.as_chunks::<8>().0) {
                for i in 0..8 {
                    sums[i] += a[i] * b[i];
                }
            }

            *score = sums.iter().sum::<f32>() * scale;
            max = max.max(*score);
        }

        let mut total = 0.;

        for score in &mut scores {
            *score = (*score - max).exp();
            total += *score;
        }
        for (score, value) in scores.iter().zip(values[v_start..].chunks_exact(dim)) {
            let probability = score / total;

            for (out, x) in output.iter_mut().zip(value) {
                *out += probability * x;
            }
        }
    }

    Tensor::from_vec(context, (1, heads * dim), query.device()).map(Some)
}

struct Layer {
    attention: Attention,
    input_norm: RmsNorm,
    post_norm: RmsNorm,
    gate: Projection,
    up: Projection,
    down: Projection,
    attention_scale: Option<Tensor>,
    mlp_scale: Option<Tensor>,
}

impl Layer {
    fn load(config: &Config, vb: VarBuilder, compute: DType) -> Result<Self> {
        let width = config.hidden_size;
        let inner = config.intermediate_size;
        let norm = |name| rms_norm(width, config.rms_norm_eps, vb.pp(name).to_dtype(compute));
        let scale = |name| {
            config
                .sliding_window
                .map(|_| vb.pp(name).get(width, "scale"))
                .transpose()
        };

        Ok(Self {
            attention: Attention::load(config, vb.pp("self_attn"), compute)?,
            input_norm: norm("input_layernorm")?,
            post_norm: norm("post_attention_layernorm")?,
            gate: Projection::load(width, inner, vb.pp("mlp.gate_proj"))?,
            up: Projection::load(width, inner, vb.pp("mlp.up_proj"))?,
            down: Projection::load(inner, width, vb.pp("mlp.down_proj"))?,
            attention_scale: scale("self_attn_layer_scale")?,
            mlp_scale: scale("mlp_layer_scale")?,
        })
    }

    fn forward(&self, x: &Tensor, pos: &Positions, cache: Option<&mut KvCache>) -> Result<Tensor> {
        let scaled = |x: Tensor, factor: &Option<Tensor>| match factor {
            Some(scale) => x.broadcast_mul(scale),
            None => Ok(x),
        };
        let attention = self
            .attention
            .forward(&x.apply(&self.input_norm)?, pos, cache)?;

        let residual = (x + scaled(attention, &self.attention_scale)?)?;
        let normalized = residual.apply(&self.post_norm)?;
        let mlp = (normalized.apply(&self.gate)?.silu()? * normalized.apply(&self.up)?)?
            .apply(&self.down)?;

        residual + scaled(mlp, &self.mlp_scale)?
    }
}

pub(super) struct Transformer {
    layers: Vec<Layer>,
    norm: RmsNorm,
    sin: Tensor,
    cos: Tensor,
    window: Option<usize>,
}

pub(super) struct Sequence<'a> {
    model: &'a Transformer,
    cache: Vec<KvCache>,
    offset: usize,
}

impl Transformer {
    pub fn load(config: &Config, vb: VarBuilder, positions: usize) -> Result<Self> {
        let compute = if vb.device().is_cpu() {
            DType::F32
        } else {
            vb.dtype()
        };
        let dim = config.head_dim;
        let frequencies: Vec<_> = (0..dim)
            .step_by(2)
            .map(|i| 1.0 / config.rope_theta.powf(i as f64 / dim as f64) as f32)
            .collect();
        let angles: Vec<_> = (0..positions)
            .flat_map(|i| frequencies.iter().map(move |f| i as f32 * f))
            .collect();

        let angles = Tensor::from_vec(angles, (positions, dim / 2), vb.device())?;
        let layers = (0..config.num_hidden_layers)
            .map(|i| Layer::load(config, vb.pp("layers").pp(i), compute))
            .collect::<Result<_>>()?;

        Ok(Self {
            layers,
            norm: rms_norm(
                config.hidden_size,
                config.rms_norm_eps,
                vb.pp("norm").to_dtype(compute),
            )?,
            sin: angles.sin()?.to_dtype(compute)?,
            cos: angles.cos()?.to_dtype(compute)?,
            window: config.sliding_window,
        })
    }

    pub fn sequence(&self, capacity: usize) -> Sequence<'_> {
        let cache = if capacity == 0 {
            Vec::new()
        } else {
            vec![KvCache::new(2, capacity); self.layers.len()]
        };

        Sequence {
            model: self,
            cache,
            offset: 0,
        }
    }
}

impl Sequence<'_> {
    pub fn forward(&mut self, mut x: Tensor) -> Result<Tensor> {
        let length = x.dim(0)?;
        let mask = if length > 1 {
            let history = self.model.window.map(|n| n.saturating_sub(1));

            Some(build_additive_causal_mask(
                length,
                self.offset,
                history,
                x.device(),
                x.dtype(),
            )?)
        } else {
            None
        };

        let positions = Positions {
            sin: self.model.sin.narrow(0, self.offset, length)?,
            cos: self.model.cos.narrow(0, self.offset, length)?,
            mask,
        };

        for (i, layer) in self.model.layers.iter().enumerate() {
            x = layer.forward(&x, &positions, self.cache.get_mut(i))?;
        }

        self.offset += length;
        x.apply(&self.model.norm)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use candle_core::{DType, Device, Tensor};
    use candle_nn::VarBuilder;
    use rayon::ThreadPoolBuilder;

    use super::{Config, Transformer};

    fn test_weights() -> VarBuilder<'static> {
        let device = Device::Cpu;
        let mut tensors = HashMap::new();

        for (name, size) in [
            ("norm", 16),
            ("layers.0.input_layernorm", 16),
            ("layers.0.post_attention_layernorm", 16),
            ("layers.0.self_attn.q_norm", 8),
            ("layers.0.self_attn.k_norm", 8),
        ] {
            tensors.insert(
                format!("talker.model.{name}.weight"),
                Tensor::ones(size, DType::F32, &device).unwrap(),
            );
        }

        for (name, rows, columns) in [
            ("self_attn.q_proj", 16, 16),
            ("self_attn.k_proj", 8, 16),
            ("self_attn.v_proj", 8, 16),
            ("self_attn.o_proj", 16, 16),
            ("mlp.gate_proj", 32, 16),
            ("mlp.up_proj", 32, 16),
            ("mlp.down_proj", 16, 32),
        ] {
            let weights = (0..rows * columns)
                .map(|i| (i as f32).sin() / 4.0)
                .collect::<Vec<_>>();
            let tensor = Tensor::from_vec(weights, (rows, columns), &device).unwrap();

            tensors.insert(format!("talker.model.layers.0.{name}.weight"), tensor);
        }

        VarBuilder::from_tensors(tensors, DType::BF16, &device)
    }

    #[test]
    fn talker_weight_names_and_incremental_attention_match_full_prompt() {
        let config = Config {
            hidden_size: 16,
            intermediate_size: 32,
            num_hidden_layers: 1,
            num_attention_heads: 2,
            num_key_value_heads: 1,
            head_dim: 8,
            rms_norm_eps: 1e-6,
            rope_theta: 1_000_000.0,
            sliding_window: None,
        };
        let weights = test_weights().pp("talker.model");

        let transformer = Transformer::load(&config, weights, 8).unwrap();
        let data = (0..64).map(|i| (i as f32 * 0.1).cos()).collect::<Vec<_>>();
        let input = Tensor::from_vec(data, (4, 16), &Device::Cpu).unwrap();

        let full = transformer.sequence(0).forward(input.clone()).unwrap();
        let expected = full.get(3).unwrap().to_vec1::<f32>().unwrap();

        for threads in [1, 3] {
            let pool = ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let actual = pool.install(|| {
                let mut sequence = transformer.sequence(2);

                sequence.forward(input.narrow(0, 0, 2).unwrap()).unwrap();
                sequence.forward(input.narrow(0, 2, 1).unwrap()).unwrap();
                sequence
                    .forward(input.narrow(0, 3, 1).unwrap())
                    .unwrap()
                    .get(0)
                    .unwrap()
                    .to_vec1::<f32>()
                    .unwrap()
            });

            assert!(
                actual
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| (a - b).abs() < 1e-5)
            );
        }
    }
}
