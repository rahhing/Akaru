use std::sync::mpsc;

use wgpu::{BindGroup, BindGroupLayout, Buffer, BufferUsages, ErrorFilter, MapMode, PollType};

use super::{Card, GpuError, Program, STEP_BYTES, STEP_STRIDE, Slot, Turns, WAIT, float_bytes};
use crate::qwen::{
    Error,
    checkpoint::Checkpoint,
    decoder::{CONTEXT, DILATIONS, Outline},
};

pub(in crate::qwen) const PIECE: usize = 32;
const LONGEST: usize = PIECE + CONTEXT;
const HEADS: usize = 16;
const ATTENTION: usize = 1024;
const EFFORT_PER_TURN: u64 = 400_000_000;

#[derive(Clone, Copy)]
enum Kind {
    Convolve,
    Depthwise,
    Snake,
    Accumulate,
    SmoothGate,
    PairedGate,
    Center,
    Level,
    Listen,
}

const KINDS: [(Kind, &str); 9] = [
    (Kind::Convolve, "convolve"),
    (Kind::Depthwise, "depthwise"),
    (Kind::Snake, "snake"),
    (Kind::Accumulate, "accumulate"),
    (Kind::SmoothGate, "smooth_gate"),
    (Kind::PairedGate, "paired_gate"),
    (Kind::Center, "center"),
    (Kind::Level, "level"),
    (Kind::Listen, "listen"),
];

#[derive(Clone, Copy)]
struct Settings {
    channels: usize,
    inputs: usize,
    taps: usize,
    dilation: usize,
    stride: usize,
    eps: f32,
}

impl Settings {
    fn new(channels: usize) -> Self {
        Self {
            channels: channels.div_ceil(4),
            inputs: 1,
            taps: 1,
            dilation: 1,
            stride: 1,
            eps: 0.0,
        }
    }
}

struct Stage {
    kind: Kind,
    groups: BindGroup,
    settings: Settings,
    crops: bool,
}

pub(in crate::qwen) struct Codec {
    programs: Vec<Program>,
    stages: Vec<Stage>,
    params: Buffer,
    params_group: BindGroup,
    entry: Buffer,
    exit: Buffer,
    download: Buffer,
    outline: Outline,
}

struct Assembly<'a> {
    card: &'a Card,
    checkpoint: &'a Checkpoint,
    programs: &'a [Program],
    boards: [Buffer; 3],
    stages: Vec<Stage>,
}

fn blocks(
    weights: &[f32],
    (outputs, inputs, taps): (usize, usize, usize),
    swapped: bool,
) -> Vec<f32> {
    let groups = outputs.div_ceil(4);
    let mut packed = Vec::with_capacity(groups * 4 * inputs * taps);

    for group in 0..groups {
        for tap in 0..taps {
            for input in 0..inputs {
                for lane in 0..4 {
                    let output = group * 4 + lane;
                    let at = if swapped {
                        (input * outputs + output) * taps + tap
                    } else {
                        (output * inputs + input) * taps + tap
                    };

                    packed.push(if output < outputs { weights[at] } else { 0.0 });
                }
            }
        }
    }
    packed
}

impl Assembly<'_> {
    fn stage(
        &mut self,
        kind: Kind,
        weights: &[f32],
        (from, to): (usize, usize),
        settings: Settings,
    ) -> Result<(), Error> {
        let weights = self.card.weights(&[&float_bytes(weights)])?;
        let program = &self.programs[kind as usize];

        let groups = self
            .card
            .bind(program, &[&weights, &self.boards[from], &self.boards[to]]);

        self.stages.push(Stage {
            kind,
            groups,
            settings,
            crops: false,
        });
        Ok(())
    }

    fn values(&self, name: &str, shape: &[usize]) -> Result<Vec<f32>, Error> {
        self.checkpoint.values(name, shape)
    }

    fn convolution(
        &mut self,
        name: &str,
        (inputs, outputs, taps): (usize, usize, usize),
        dilation: usize,
        boards: (usize, usize),
    ) -> Result<(), Error> {
        let weights = self.values(&format!("{name}.weight"), &[outputs, inputs, taps])?;
        let bias = self.values(&format!("{name}.bias"), &[outputs])?;

        self.packed(
            &weights,
            &bias,
            (inputs, outputs, taps),
            boards,
            |mut settings| {
                settings.dilation = dilation;
                settings
            },
        )
    }

    fn packed(
        &mut self,
        weights: &[f32],
        bias: &[f32],
        (inputs, outputs, taps): (usize, usize, usize),
        boards: (usize, usize),
        adjust: impl FnOnce(Settings) -> Settings,
    ) -> Result<(), Error> {
        let mut data = blocks(weights, (outputs, inputs, taps), false);

        data.extend_from_slice(bias);
        data.resize(data.len().next_multiple_of(4), 0.0);

        let settings = adjust(Settings {
            inputs: inputs / 4,
            taps,
            ..Settings::new(outputs)
        });

        self.stage(Kind::Convolve, &data, boards, settings)
    }

    fn dense(
        &mut self,
        names: &[&str],
        (inputs, outputs): (usize, usize),
        biased: bool,
        boards: (usize, usize),
    ) -> Result<(), Error> {
        let mut weights = Vec::new();
        let mut bias = Vec::new();

        for name in names {
            weights.extend(self.values(&format!("{name}.weight"), &[outputs, inputs])?);
            if biased {
                bias.extend(self.values(&format!("{name}.bias"), &[outputs])?);
            }
        }

        let outputs = outputs * names.len();

        bias.resize(outputs, 0.0);
        self.packed(&weights, &bias, (inputs, outputs, 1), boards, |settings| {
            settings
        })
    }

    fn rising(
        &mut self,
        name: &str,
        (inputs, outputs, taps): (usize, usize, usize),
        stride: usize,
        boards: (usize, usize),
    ) -> Result<(), Error> {
        let weights = self.values(&format!("{name}.weight"), &[inputs, outputs, taps])?;
        let mut data = blocks(&weights, (outputs, inputs, taps), true);

        data.extend(self.values(&format!("{name}.bias"), &[outputs])?);

        let settings = Settings {
            inputs: inputs / 4,
            taps,
            stride,
            ..Settings::new(outputs)
        };

        self.stage(Kind::Convolve, &data, boards, settings)
    }

    fn snake(&mut self, name: &str, width: usize, boards: (usize, usize)) -> Result<(), Error> {
        let alpha = self.values(&format!("{name}.alpha"), &[width])?;
        let beta = self.values(&format!("{name}.beta"), &[width])?;

        let data = alpha
            .iter()
            .map(|x| x.exp())
            .chain(beta.iter().map(|x| (x.exp() + 1e-9).recip()))
            .collect::<Vec<_>>();

        self.stage(Kind::Snake, &data, boards, Settings::new(width))
    }

    fn add(&mut self, scale: &[f32], boards: (usize, usize)) -> Result<(), Error> {
        self.stage(Kind::Accumulate, scale, boards, Settings::new(scale.len()))
    }

    fn transformer(&mut self, outline: &Outline) -> Result<(), Error> {
        let width = outline.hidden;
        let inner = outline.inner;
        let prefix = "decoder.pre_transformer";
        let level = |assembly: &mut Self, name: &str, boards| {
            let weights = assembly.values(&format!("{name}.weight"), &[width])?;

            assembly.stage(
                Kind::Level,
                &weights,
                boards,
                Settings {
                    eps: outline.eps,
                    ..Settings::new(width)
                },
            )
        };

        for layer in 0..outline.layers {
            let layer = format!("{prefix}.layers.{layer}");
            let name = |part: &str| format!("{layer}.{part}");
            let heads =
                ["q_proj", "k_proj", "v_proj"].map(|part| name(&format!("self_attn.{part}")));
            let gates = ["gate_proj", "up_proj"].map(|part| name(&format!("mlp.{part}")));

            level(self, &name("input_layernorm"), (0, 1))?;
            self.dense(
                &heads.each_ref().map(String::as_str),
                (width, ATTENTION),
                false,
                (1, 2),
            )?;
            self.stage(
                Kind::Listen,
                &outline.rotation,
                (2, 1),
                Settings::new(ATTENTION),
            )?;
            self.dense(
                &[&name("self_attn.o_proj")],
                (ATTENTION, width),
                false,
                (1, 2),
            )?;

            let scale = self.values(&name("self_attn_layer_scale.scale"), &[width])?;

            self.add(&scale, (2, 0))?;
            level(self, &name("post_attention_layernorm"), (0, 1))?;
            self.dense(
                &gates.each_ref().map(String::as_str),
                (width, inner),
                false,
                (1, 2),
            )?;
            self.stage(Kind::PairedGate, &[0.0; 4], (2, 1), Settings::new(inner))?;
            self.dense(&[&name("mlp.down_proj")], (inner, width), false, (1, 2))?;

            let scale = self.values(&name("mlp_layer_scale.scale"), &[width])?;

            self.add(&scale, (2, 0))?;
        }
        level(self, &format!("{prefix}.norm"), (0, 1))
    }

    fn body(&mut self, outline: &Outline) -> Result<(), Error> {
        let latent = outline.latent;

        self.convolution(
            "decoder.pre_conv.conv",
            (outline.codebook, latent, 3),
            1,
            (0, 1),
        )?;
        self.dense(
            &["decoder.pre_transformer.input_proj"],
            (latent, outline.hidden),
            true,
            (1, 0),
        )?;
        self.transformer(outline)?;
        self.dense(
            &["decoder.pre_transformer.output_proj"],
            (outline.hidden, latent),
            true,
            (1, 0),
        )?;

        let mut here = 0;

        for (index, &factor) in outline.first_rates.iter().enumerate() {
            let name = |part: &str| format!("decoder.upsample.{index}.{part}");
            let there = 1 - here;

            self.rising(
                &name("0.conv"),
                (latent, latent, factor),
                factor,
                (here, there),
            )?;
            here = there;

            let spare = 1 - here;
            let taps = 7;
            let kernels = self.values(&name("1.dwconv.conv.weight"), &[latent, 1, taps])?;
            let mut data = Vec::with_capacity(latent * (taps + 1));

            for group in 0..latent / 4 {
                for tap in 0..taps {
                    data.extend((0..4).map(|lane| kernels[(group * 4 + lane) * taps + tap]));
                }
            }
            data.extend(self.values(&name("1.dwconv.conv.bias"), &[latent])?);
            self.stage(
                Kind::Depthwise,
                &data,
                (here, spare),
                Settings {
                    taps,
                    ..Settings::new(latent)
                },
            )?;

            let mut norm = self.values(&name("1.norm.weight"), &[latent])?;

            norm.extend(self.values(&name("1.norm.bias"), &[latent])?);
            self.stage(
                Kind::Center,
                &norm,
                (spare, 2),
                Settings {
                    eps: 1e-6,
                    ..Settings::new(latent)
                },
            )?;
            self.dense(
                &[&name("1.pwconv1")],
                (latent, latent * 4),
                true,
                (2, spare),
            )?;
            self.stage(
                Kind::SmoothGate,
                &[0.0; 4],
                (spare, 2),
                Settings::new(latent * 4),
            )?;
            self.dense(
                &[&name("1.pwconv2")],
                (latent * 4, latent),
                true,
                (2, spare),
            )?;

            let gamma = self.values(&name("1.gamma"), &[latent])?;

            self.add(&gamma, (spare, here))?;
        }

        let mut width = outline.widest;

        self.convolution(
            "decoder.decoder.0.conv",
            (latent, width, 7),
            1,
            (here, 1 - here),
        )?;
        here = 1 - here;

        let cropped = self.stages.len();

        for (index, &stride) in outline.rates.iter().enumerate() {
            let name = |part: &str| format!("decoder.decoder.{}.block.{part}", index + 1);
            let spare = 1 - here;

            self.snake(&name("0"), width, (here, spare))?;
            self.rising(
                &name("1.conv"),
                (width, width / 2, stride * 2),
                stride,
                (spare, here),
            )?;
            width /= 2;

            for (unit, dilation) in DILATIONS.into_iter().enumerate() {
                let part = |inner: &str| name(&format!("{}.{inner}", unit + 2));

                self.snake(&part("act1"), width, (here, spare))?;
                self.convolution(&part("conv1.conv"), (width, width, 7), dilation, (spare, 2))?;
                self.snake(&part("act2"), width, (2, spare))?;
                self.convolution(&part("conv2.conv"), (width, width, 1), 1, (spare, 2))?;
                self.add(&vec![1.0; width], (2, here))?;
            }
        }
        self.stages[cropped].crops = true;

        let tail = outline.rates.len() + 1;

        self.snake(&format!("decoder.decoder.{tail}"), width, (here, 2))?;
        self.convolution(
            &format!("decoder.decoder.{}.conv", tail + 1),
            (width, 1, 7),
            1,
            (2, 1),
        )
    }
}

impl Codec {
    pub(super) fn load(
        card: &Card,
        step_layout: &BindGroupLayout,
        checkpoint: &Checkpoint,
        outline: Outline,
    ) -> Result<Self, Error> {
        let slots = [Slot::Read, Slot::Read, Slot::Write];
        let scope = card.device.push_error_scope(ErrorFilter::Validation);
        let programs = KINDS
            .iter()
            .map(|(_, entry)| card.program(include_str!("codec.wgsl"), entry, &slots, step_layout))
            .collect::<Vec<_>>();

        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(GpuError::Program(error).into());
        }

        let kept = PIECE * outline.inputs_per_frame() + outline.history;
        let mut largest = LONGEST * 4 * 4096;
        let mut length = kept;
        let mut width = outline.widest;

        for rate in &outline.rates {
            largest = largest.max(length * width);
            length *= rate;
            width /= 2;
            largest = largest.max(length * width);
        }

        let boards = std::array::from_fn(|_| card.scratch(largest));
        let entry = boards[0].clone();
        let exit = boards[1].clone();
        let mut assembly = Assembly {
            card,
            checkpoint,
            programs: &programs,
            boards,
            stages: Vec::new(),
        };

        assembly.body(&outline)?;

        let stages = assembly.stages;
        let params = card.buffer(
            stages.len() * STEP_STRIDE,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let params_group = card.steps(step_layout, &params);
        let download = card.buffer(
            PIECE * outline.samples_per_frame * 16,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        );

        Ok(Self {
            programs,
            stages,
            params,
            params_group,
            entry,
            exit,
            download,
            outline,
        })
    }

    fn lay_out(&self, frames: usize, count: usize) -> (Vec<u8>, Vec<[u32; 2]>, usize) {
        let mut bytes = vec![0; self.stages.len() * STEP_STRIDE];
        let mut sizes = Vec::with_capacity(self.stages.len());
        let mut length = frames;

        for (stage, target) in self
            .stages
            .iter()
            .zip(bytes.as_chunks_mut::<STEP_STRIDE>().0)
        {
            let settings = stage.settings;
            let mut skip = 0;

            if stage.crops {
                let kept =
                    (count * self.outline.inputs_per_frame() + self.outline.history).min(length);

                skip = length - kept;
                length = kept;
            }
            length *= settings.stride;

            let words = [
                length as u32,
                settings.channels as u32,
                settings.inputs as u32,
                settings.taps as u32,
                settings.dilation as u32,
                settings.stride as u32,
                skip as u32,
                settings.eps.to_bits(),
            ];

            for (slot, word) in target[..STEP_BYTES]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(words)
            {
                *slot = word.to_le_bytes();
            }
            sizes.push(match stage.kind {
                Kind::Center | Kind::Level => [length as u32, 1],
                Kind::Listen => [HEADS as u32, length as u32],
                _ => [
                    length.div_ceil(8) as u32,
                    settings.channels.div_ceil(8) as u32,
                ],
            });
        }
        (bytes, sizes, length)
    }

    pub(super) fn decode(
        &self,
        card: &Card,
        latents: &[f32],
        count: usize,
    ) -> Result<Vec<f32>, GpuError> {
        let frames = latents.len() / self.outline.codebook;
        let (params, sizes, length) = self.lay_out(frames, count);

        card.queue
            .write_buffer(&self.entry, 0, &float_bytes(latents));
        card.queue.write_buffer(&self.params, 0, &params);

        let mut turns = Turns::new(card);
        let work = self
            .stages
            .iter()
            .zip(sizes)
            .enumerate()
            .collect::<Vec<_>>();
        let mut start = 0;

        while start < work.len() {
            let mut effort = 0;

            let count = work[start..]
                .iter()
                .take_while(|(_, (stage, [x, y]))| {
                    let settings = &stage.settings;
                    let first = effort == 0;

                    effort +=
                        u64::from(x * y) * 64 * (settings.inputs * settings.taps).max(1) as u64;
                    first || effort < EFFORT_PER_TURN
                })
                .count();

            turns.compute(|pass| {
                for (index, (stage, [x, y])) in &work[start..start + count] {
                    pass.set_pipeline(&self.programs[stage.kind as usize].pipeline);
                    pass.set_bind_group(0, &stage.groups, &[]);
                    pass.set_bind_group(1, &self.params_group, &[(index * STEP_STRIDE) as u32]);
                    pass.dispatch_workgroups(*x, *y, 1);
                }
            })?;
            start += count;
        }

        let samples = count * self.outline.samples_per_frame;
        let size = (samples * 16) as u64;

        turns.submit(|encoder| {
            encoder.copy_buffer_to_buffer(
                &self.exit,
                ((length - samples) * 16) as u64,
                &self.download,
                0,
                size,
            );
        })?;

        let (sender, receiver) = mpsc::channel();

        self.download
            .map_async(MapMode::Read, ..size, move |result| {
                let _ = sender.send(result);
            });
        card.device.poll(PollType::Wait {
            submission_index: None,
            timeout: Some(WAIT),
        })?;
        card.check()?;
        receiver.recv().map_err(|_| GpuError::Lost)??;

        let audio = {
            let view = self.download.get_mapped_range(..size)?;

            view.as_chunks::<16>()
                .0
                .iter()
                .map(|lane| {
                    f32::from_le_bytes([lane[0], lane[1], lane[2], lane[3]]).clamp(-1.0, 1.0)
                })
                .collect()
        };

        self.download.unmap();
        Ok(audio)
    }
}
