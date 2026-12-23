use super::{
    Error,
    checkpoint::Checkpoint,
    crew::{Board, Member},
    packed::{BLOCK, Block, Packed, attend, gate, normalize, quantize, rotate},
    transformer::Config,
};

pub(super) const PART: usize = 32;
const ROWS: usize = 64;

struct Layer {
    input_norm: Vec<f32>,
    post_norm: Vec<f32>,
    query_norm: Vec<f32>,
    key_norm: Vec<f32>,
    heads: Packed,
    out: Packed,
    gate: Packed,
    up: Packed,
    down: Packed,
}

pub(super) struct Stack {
    layers: Vec<Layer>,
    norm: Vec<f32>,
    rotation: Vec<f32>,
    width: usize,
    inner: usize,
    heads: usize,
    pairs: usize,
    eps: f32,
}

pub(super) struct Memory {
    keys: Board<f32>,
    values: Board<f32>,
    capacity: usize,
}

pub(super) struct Desk {
    pub state: Board<f32>,
    pub hidden: Board<f32>,
    pub hidden_blocks: Board<Block>,
    input: Board<Block>,
    queries: Board<f32>,
    context: Board<Block>,
    inner: Board<Block>,
}

impl Stack {
    pub fn load(
        checkpoint: &Checkpoint,
        prefix: &str,
        config: &Config,
        positions: usize,
    ) -> Result<Self, Error> {
        let (width, inner) = (config.hidden_size, config.intermediate_size);
        let (heads, pairs) = (config.num_attention_heads, config.num_key_value_heads);
        let norm = |name: &str, width: usize| {
            checkpoint.values(&format!("{prefix}.{name}.weight"), &[width])
        };
        let half = |name: &str, rows: usize, columns: usize| {
            checkpoint.half(&format!("{prefix}.{name}.weight"), &[rows, columns])
        };

        let layers = (0..config.num_hidden_layers)
            .map(|index| {
                let name = |part: &str| format!("layers.{index}.{part}");
                let query = half(&name("self_attn.q_proj"), heads * BLOCK, width)?;
                let key = half(&name("self_attn.k_proj"), pairs * BLOCK, width)?;
                let value = half(&name("self_attn.v_proj"), pairs * BLOCK, width)?;
                let out = half(&name("self_attn.o_proj"), width, heads * BLOCK)?;
                let gate = half(&name("mlp.gate_proj"), inner, width)?;
                let up = half(&name("mlp.up_proj"), inner, width)?;
                let down = half(&name("mlp.down_proj"), width, inner)?;

                Ok(Layer {
                    input_norm: norm(&name("input_layernorm"), width)?,
                    post_norm: norm(&name("post_attention_layernorm"), width)?,
                    query_norm: norm(&name("self_attn.q_norm"), BLOCK)?,
                    key_norm: norm(&name("self_attn.k_norm"), BLOCK)?,
                    heads: Packed::new(&[&query, &key, &value], width),
                    out: Packed::new(&[&out], heads * BLOCK),
                    gate: Packed::new(&[&gate], width),
                    up: Packed::new(&[&up], width),
                    down: Packed::new(&[&down], inner),
                })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Self {
            layers,
            norm: norm("norm", width)?,
            rotation: config.rotation(positions),
            width,
            inner,
            heads,
            pairs,
            eps: config.rms_norm_eps as f32,
        })
    }

    pub fn fits(config: &Config) -> bool {
        config.head_dim == BLOCK
            && config.sliding_window.is_none()
            && config.hidden_size.is_multiple_of(BLOCK)
            && config.intermediate_size.is_multiple_of(BLOCK)
    }

    pub fn memory(&self, capacity: usize) -> Memory {
        let count = self.layers.len() * self.pairs * capacity * BLOCK;

        Memory {
            keys: Board::new(0.0, count),
            values: Board::new(0.0, count),
            capacity,
        }
    }

    pub fn desk(&self, tokens: usize) -> Desk {
        Desk {
            state: Board::new(0.0, tokens * self.width),
            hidden: Board::new(0.0, self.width),
            hidden_blocks: Board::new(Block::EMPTY, self.width / BLOCK),
            input: Board::new(Block::EMPTY, tokens * self.width / BLOCK),
            queries: Board::new(0.0, tokens * self.heads * BLOCK),
            context: Board::new(Block::EMPTY, tokens * self.heads),
            inner: Board::new(Block::EMPTY, tokens * self.inner / BLOCK),
        }
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    unsafe fn level(
        &self,
        member: &Member<'_>,
        desk: &Desk,
        scale: &[f32],
        tokens: usize,
        normal: &mut [f32],
    ) {
        let width = self.width;
        let blocks = width / BLOCK;

        member.each(tokens, |token| unsafe {
            normalize(
                desk.state.read(token * width..(token + 1) * width),
                scale,
                self.eps,
                normal,
            );
            quantize(
                normal,
                desk.input.write(token * blocks..(token + 1) * blocks),
            );
        });
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    unsafe fn add(
        &self,
        member: &Member<'_>,
        desk: &Desk,
        weights: &Packed,
        input: &Board<Block>,
        (tokens, blocks): (usize, usize),
    ) {
        member.each(self.width / ROWS, |group| {
            for token in 0..tokens {
                let start = token * self.width + group * ROWS;
                let input = unsafe { input.read(token * blocks..(token + 1) * blocks) };
                let target = unsafe { desk.state.write(start..start + ROWS) };

                for (i, value) in target.iter_mut().enumerate() {
                    *value += weights.row(group * ROWS + i, input);
                }
            }
        });
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    pub unsafe fn forward(
        &self,
        member: &Member<'_>,
        desk: &Desk,
        memory: &Memory,
        position: usize,
        tokens: usize,
    ) {
        let blocks = self.width / BLOCK;
        let mut normal = vec![0.0; self.width];
        let mut scores = Vec::with_capacity(memory.capacity + 16);
        let length = |token: usize| position + token + 1;

        for (index, layer) in self.layers.iter().enumerate() {
            let bank = |pair: usize| (index * self.pairs + pair) * memory.capacity * BLOCK;

            unsafe { self.level(member, desk, &layer.input_norm, tokens, &mut normal) };

            member.each(self.heads + 2 * self.pairs, |part| {
                for token in 0..tokens {
                    let input = unsafe { desk.input.read(token * blocks..(token + 1) * blocks) };
                    let place = position + token;
                    let rotation = &self.rotation[place * BLOCK..(place + 1) * BLOCK];
                    let mut raw = [0.0; BLOCK];

                    for (i, value) in raw.iter_mut().enumerate() {
                        *value = layer.heads.row(part * BLOCK + i, input);
                    }

                    if part >= self.heads + self.pairs {
                        let at = bank(part - self.heads - self.pairs) + place * BLOCK;

                        unsafe { memory.values.write(at..at + BLOCK) }.copy_from_slice(&raw);
                        continue;
                    }

                    let is_query = part < self.heads;
                    let scale = if is_query {
                        &layer.query_norm
                    } else {
                        &layer.key_norm
                    };
                    let mut turned = [0.0; BLOCK];

                    normalize(&raw, scale, self.eps, &mut turned);
                    rotate(&mut turned, rotation);

                    let target = if is_query {
                        let at = (token * self.heads + part) * BLOCK;

                        unsafe { desk.queries.write(at..at + BLOCK) }
                    } else {
                        let at = bank(part - self.heads) + place * BLOCK;

                        unsafe { memory.keys.write(at..at + BLOCK) }
                    };

                    target.copy_from_slice(&turned);
                }
            });

            member.each(self.heads, |head| {
                let start = bank(head * self.pairs / self.heads);

                for token in 0..tokens {
                    let span = start..start + length(token) * BLOCK;
                    let at = token * self.heads + head;
                    let mut context = [0.0; BLOCK];

                    unsafe {
                        attend(
                            desk.queries.read(at * BLOCK..(at + 1) * BLOCK),
                            memory.keys.read(span.clone()),
                            memory.values.read(span),
                            &mut scores,
                            &mut context,
                        );
                        quantize(&context, desk.context.write(at..at + 1));
                    }
                }
            });

            unsafe {
                self.add(
                    member,
                    desk,
                    &layer.out,
                    &desk.context,
                    (tokens, self.heads),
                );
                self.level(member, desk, &layer.post_norm, tokens, &mut normal);
            }

            member.each(self.inner / BLOCK, |part| {
                for token in 0..tokens {
                    let input = unsafe { desk.input.read(token * blocks..(token + 1) * blocks) };
                    let at = token * (self.inner / BLOCK) + part;
                    let mut open = [0.0; BLOCK];
                    let mut value = [0.0; BLOCK];

                    for i in 0..BLOCK {
                        open[i] = layer.gate.row(part * BLOCK + i, input);
                        value[i] = layer.up.row(part * BLOCK + i, input);
                    }
                    gate(&open, &mut value);
                    quantize(&value, unsafe { desk.inner.write(at..at + 1) });
                }
            });
            unsafe {
                self.add(
                    member,
                    desk,
                    &layer.down,
                    &desk.inner,
                    (tokens, self.inner / BLOCK),
                );
            }
        }
        member.once(|| {
            let last = (tokens - 1) * self.width;

            unsafe {
                let hidden = desk.hidden.write(0..self.width);

                normalize(
                    desk.state.read(last..last + self.width),
                    &self.norm,
                    self.eps,
                    hidden,
                );
                quantize(hidden, desk.hidden_blocks.write(0..blocks));
            }
        });
    }

    pub fn width(&self) -> usize {
        self.width
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use candle_core::{DType, Device, Tensor, safetensors};
    use candle_nn::VarBuilder;

    use super::Stack;
    use crate::qwen::{
        checkpoint::Checkpoint,
        crew::together,
        packed::supported,
        transformer::{Config, Transformer},
    };

    #[test]
    fn a_team_of_any_size_gives_the_same_hidden_state_as_the_plain_layers() {
        if !supported() {
            return;
        }

        let config: Config = serde_json::from_value(serde_json::json!({
            "hidden_size": 256,
            "intermediate_size": 384,
            "num_hidden_layers": 2,
            "num_attention_heads": 2,
            "num_key_value_heads": 1,
            "head_dim": 128,
            "rms_norm_eps": 1e-6,
            "rope_theta": 1_000_000.0,
            "sliding_window": null
        }))
        .unwrap();
        let mut weights = HashMap::new();

        let mut add = |name: String, shape: &[usize], step: f32| {
            let values = (0..shape.iter().product())
                .map(|i: usize| (i as f32 * step + 0.3).sin() / 16.0)
                .collect::<Vec<_>>();
            let values = Tensor::from_vec(values, shape, &Device::Cpu).unwrap();
            let values = if shape.len() == 1 {
                (values + 1.0).unwrap()
            } else {
                values
            };

            weights.insert(
                format!("model.{name}.weight"),
                values.to_dtype(DType::BF16).unwrap(),
            );
        };

        add("norm".into(), &[256], 0.1);
        for layer in 0..2 {
            for (name, shape, step) in [
                ("input_layernorm", &[256][..], 0.7),
                ("post_attention_layernorm", &[256], 0.2),
                ("self_attn.q_norm", &[128], 0.5),
                ("self_attn.k_norm", &[128], 0.4),
                ("self_attn.q_proj", &[256, 256], 0.77),
                ("self_attn.k_proj", &[128, 256], 0.31),
                ("self_attn.v_proj", &[128, 256], 0.53),
                ("self_attn.o_proj", &[256, 256], 0.91),
                ("mlp.gate_proj", &[384, 256], 0.37),
                ("mlp.up_proj", &[384, 256], 0.63),
                ("mlp.down_proj", &[256, 384], 0.47),
            ] {
                add(format!("layers.{layer}.{name}"), shape, step + layer as f32);
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("model.safetensors");

        safetensors::save(&weights, &path).unwrap();

        let checkpoint = Checkpoint::open(&path).unwrap();
        let stack = Stack::load(&checkpoint, "model", &config, 16).unwrap();
        let input = (0..5 * 256)
            .map(|i| (i as f32 * 0.21).cos())
            .collect::<Vec<_>>();
        let plain = Transformer::load(
            &config,
            VarBuilder::from_tensors(weights, DType::BF16, &Device::Cpu).pp("model"),
            16,
        )
        .unwrap();

        let expected = plain
            .sequence(0)
            .forward(Tensor::from_slice(&input, (5, 256), &Device::Cpu).unwrap())
            .unwrap()
            .get(4)
            .unwrap()
            .to_vec1::<f32>()
            .unwrap();

        for size in [1, 3, 8] {
            let desk = stack.desk(4);
            let memory = stack.memory(8);

            together(size, |member| {
                for (start, tokens) in [(0, 4), (4, 1)] {
                    member.once(|| {
                        let part = &input[start * 256..(start + tokens) * 256];

                        unsafe { desk.state.write(0..part.len()) }.copy_from_slice(part);
                    });
                    unsafe { stack.forward(member, &desk, &memory, start, tokens) };
                }
            });

            for (actual, expected) in unsafe { desk.hidden.read(0..256) }.iter().zip(&expected) {
                assert!((actual - expected).abs() < 0.05, "{actual} {expected}");
            }
        }
    }
}
