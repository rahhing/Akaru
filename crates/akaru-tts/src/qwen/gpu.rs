mod codec;

use std::{
    borrow::Cow,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use parking_lot::Mutex;
use wgpu::{
    Adapter, Backends, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, Buffer,
    BufferBinding, BufferBindingType, BufferDescriptor, BufferUsages, CommandEncoder,
    CommandEncoderDescriptor, ComputePass, ComputePassDescriptor, ComputePipeline,
    ComputePipelineDescriptor, Device, DeviceDescriptor, DeviceType, ErrorFilter, Instance,
    InstanceDescriptor, Limits, MapMode, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PollType, Queue, ShaderModuleDescriptor, ShaderSource, ShaderStages, SubmissionIndex,
};

use self::codec::Codec;
pub(super) use self::codec::PIECE;
use super::{
    checkpoint::Checkpoint,
    decoder::Outline,
    sampling::Sampling,
    talker::{Frame, GROUPS},
};

pub(super) const WIDTH: usize = 1024;
const INNER: usize = 3072;
const HEAD_WIDTH: usize = 128;
const PROJECTED: usize = 4096;
const CONTEXT: usize = 2048;
const VOCABULARY: usize = 3072;
const CODEBOOK: usize = 2048;
pub(super) const CAPACITY: usize = 1024;
const PROMPT_PART: usize = 32;
pub(super) const BATCH: usize = 8;
const STEP_BYTES: usize = 48;
const STEP_STRIDE: usize = 256;
const WAIT: Duration = Duration::from_secs(5);
const BOOKS_PER_TURN: usize = 2;
const TALKER_TURNS: usize = 2;
const PROMPT_TURNS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no graphics card with enough memory for speech was found")]
    NoAdapter,
    #[error("the graphics card refused a speech device")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the graphics card rejected the speech programs")]
    Program(#[from] wgpu::Error),
    #[error("the graphics card did not answer in time")]
    Poll(#[from] wgpu::PollError),
    #[error("speech data on the graphics card could not be read")]
    Map(#[from] wgpu::BufferAsyncError),
    #[error("speech data on the graphics card is out of range")]
    Range(#[from] wgpu::MapRangeError),
    #[error("the graphics card stopped working on speech")]
    Lost,
}

#[derive(Clone, Copy)]
enum Slot {
    Read,
    Write,
    Uniform,
}

struct Program {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
}

struct Programs {
    project: Program,
    gate: Program,
    begin: Program,
    combine: Program,
    remember: Program,
    attend: Program,
    weigh: Program,
    rank: Program,
    choose: Program,
    resume: Program,
}

struct Pass {
    groups: BindGroup,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    Project { rows: u32, last_only: bool },
    Gate,
    Begin,
    Combine,
    Remember,
    Attend,
    Weigh,
    Rank,
    Choose,
    Resume,
}

struct Stack {
    passes: Vec<Pass>,
}

struct Card {
    device: Device,
    queue: Queue,
    lost: Arc<AtomicBool>,
    running: Mutex<Option<SubmissionIndex>>,
}

pub(super) struct Gpu {
    card: Card,
    programs: Programs,
    steps: Buffer,
    step_group: BindGroup,
    residual: Buffer,
    seen: Buffer,
    codes: Buffer,
    download: Buffer,
    talker: Stack,
    predictor: Stack,
    books: Vec<Vec<Pass>>,
    resume: Pass,
    codec: Codec,
    pub name: String,
}

#[derive(Clone, Copy)]
struct Step {
    position: u32,
    tokens: u32,
    frame: u32,
    book: u32,
    sampling: Sampling,
    seed: u32,
}

impl Step {
    fn bytes(&self) -> [u8; STEP_BYTES] {
        let words = [
            self.position,
            self.tokens,
            self.frame,
            self.book,
            self.seed,
            self.sampling.top_k,
            self.sampling.temperature.to_bits(),
            self.sampling.top_p.to_bits(),
            self.sampling.penalty.to_bits(),
            0,
            0,
            0,
        ];
        let mut bytes = [0; STEP_BYTES];

        for (target, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *target = word.to_le_bytes();
        }
        bytes
    }
}

fn float_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn capable(adapter: &Adapter, limits: &Limits) -> bool {
    let info = adapter.get_info();

    info.device_type == DeviceType::DiscreteGpu
        && limits.max_storage_buffers_per_shader_stage >= 8
        && limits.max_storage_buffer_binding_size >= CACHE_BYTES
        && limits.max_buffer_size >= CACHE_BYTES
        && limits.max_compute_workgroup_storage_size >= 8192
}

const CACHE_BYTES: u64 = (2 * 8 * CAPACITY * HEAD_WIDTH * 4) as u64;

impl Card {
    fn open(allow_software: bool) -> Result<(Self, String), GpuError> {
        let instance = Instance::new(InstanceDescriptor {
            backends: Backends::VULKAN | Backends::METAL,
            ..InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.enumerate_adapters(Backends::all()))
            .into_iter()
            .find(|adapter| {
                if allow_software {
                    adapter.get_info().device_type == DeviceType::Cpu
                } else {
                    capable(adapter, &adapter.limits())
                }
            })
            .ok_or(GpuError::NoAdapter)?;
        let name = adapter.get_info().name;

        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("akaru speech"),
            required_limits: adapter.limits(),
            ..DeviceDescriptor::default()
        }))?;
        let lost = Arc::new(AtomicBool::new(false));
        let on_lost = lost.clone();
        let on_error = lost.clone();

        device.set_device_lost_callback(move |_, _| on_lost.store(true, Ordering::Release));
        device.on_uncaptured_error(Arc::new(move |_| on_error.store(true, Ordering::Release)));

        Ok((
            Self {
                device,
                queue,
                lost,
                running: Mutex::new(None),
            },
            name,
        ))
    }

    fn compute(&self, work: impl FnOnce(&mut ComputePass<'_>)) -> Result<(), GpuError> {
        self.submit(|encoder| {
            work(&mut encoder.begin_compute_pass(&ComputePassDescriptor::default()));
        })
    }

    fn submit(&self, work: impl FnOnce(&mut CommandEncoder)) -> Result<(), GpuError> {
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());

        work(&mut encoder);

        let turn = self.queue.submit([encoder.finish()]);
        let before = self.running.lock().replace(turn);

        if let Some(before) = before {
            self.device.poll(PollType::Wait {
                submission_index: Some(before),
                timeout: Some(WAIT),
            })?;
        }
        self.check()
    }

    fn check(&self) -> Result<(), GpuError> {
        if self.lost.load(Ordering::Acquire) {
            return Err(GpuError::Lost);
        }
        Ok(())
    }

    fn buffer(&self, size: usize, usage: BufferUsages) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: size as u64,
            usage,
            mapped_at_creation: false,
        })
    }

    fn scratch(&self, floats: usize) -> Buffer {
        self.buffer(
            floats * 4,
            BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        )
    }

    fn upload(&self, parts: &[&[u8]], usage: BufferUsages) -> Result<Buffer, GpuError> {
        let size = parts.iter().map(|part| part.len()).sum::<usize>();
        let buffer = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: size as u64,
            usage: usage | BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });

        {
            let mut view = buffer.get_mapped_range_mut(..)?;
            let mut start = 0;

            for part in parts {
                view.slice(start..start + part.len()).copy_from_slice(part);
                start += part.len();
            }
        }
        buffer.unmap();
        self.check()?;
        Ok(buffer)
    }

    fn weights(&self, parts: &[&[u8]]) -> Result<Buffer, GpuError> {
        self.upload(parts, BufferUsages::STORAGE)
    }

    fn layout(&self, slots: &[Slot], dynamic: bool) -> BindGroupLayout {
        let entries = slots
            .iter()
            .enumerate()
            .map(|(binding, slot)| BindGroupLayoutEntry {
                binding: binding as u32,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: match slot {
                        Slot::Read => BufferBindingType::Storage { read_only: true },
                        Slot::Write => BufferBindingType::Storage { read_only: false },
                        Slot::Uniform => BufferBindingType::Uniform,
                    },
                    has_dynamic_offset: dynamic,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect::<Vec<_>>();

        self.device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: None,
                entries: &entries,
            })
    }

    fn bind(&self, program: &Program, buffers: &[&Buffer]) -> BindGroup {
        let entries = buffers
            .iter()
            .enumerate()
            .map(|(binding, buffer)| BindGroupEntry {
                binding: binding as u32,
                resource: buffer.as_entire_binding(),
            })
            .collect::<Vec<_>>();

        self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &program.layout,
            entries: &entries,
        })
    }

    fn program(
        &self,
        source: &'static str,
        entry: &str,
        slots: &[Slot],
        step: &BindGroupLayout,
    ) -> Program {
        let module = self.device.create_shader_module(ShaderModuleDescriptor {
            label: Some(entry),
            source: ShaderSource::Wgsl(Cow::Borrowed(source)),
        });
        let layout = self.layout(slots, false);
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&layout), Some(step)],
                immediate_size: 0,
            });

        let pipeline = self
            .device
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: PipelineCompilationOptions {
                    zero_initialize_workgroup_memory: false,
                    ..PipelineCompilationOptions::default()
                },
                cache: None,
            });

        Program { pipeline, layout }
    }

    fn steps(&self, layout: &BindGroupLayout, buffer: &Buffer) -> BindGroup {
        self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: NonZeroU64::new(STEP_BYTES as u64),
                }),
            }],
        })
    }

    fn programs(&self, step: &BindGroupLayout) -> Programs {
        let program = |source: &'static str, entry: &str, slots: &[Slot]| {
            self.program(source, entry, slots, step)
        };
        let linear = concat!(
            include_str!("gpu/step.wgsl"),
            include_str!("gpu/linear.wgsl")
        );
        let norm = concat!(include_str!("gpu/step.wgsl"), include_str!("gpu/norm.wgsl"));
        let attention = concat!(
            include_str!("gpu/step.wgsl"),
            include_str!("gpu/attention.wgsl")
        );
        let sample = concat!(
            include_str!("gpu/step.wgsl"),
            include_str!("gpu/sample.wgsl")
        );
        let linear_slots = [Slot::Read, Slot::Read, Slot::Write, Slot::Uniform];
        let norm_slots = [Slot::Read, Slot::Read, Slot::Write, Slot::Write];
        let attention_slots = [
            Slot::Read,
            Slot::Read,
            Slot::Write,
            Slot::Write,
            Slot::Write,
        ];
        let sample_slots = [
            Slot::Read,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Read,
        ];

        Programs {
            project: program(linear, "project", &linear_slots),
            gate: program(linear, "gate", &linear_slots),
            begin: program(norm, "begin", &norm_slots),
            combine: program(norm, "combine", &norm_slots),
            remember: program(attention, "remember", &attention_slots),
            attend: program(attention, "attend", &attention_slots),
            weigh: program(sample, "weigh", &sample_slots),
            rank: program(sample, "rank", &sample_slots),
            choose: program(sample, "choose", &sample_slots),
            resume: program(sample, "resume", &sample_slots),
        }
    }
}

struct Scratch<'a> {
    residual: &'a Buffer,
    normal: Buffer,
    projected: Buffer,
    context: Buffer,
    change: Buffer,
    gated: Buffer,
    rotation: Buffer,
}

struct Builder<'a> {
    card: &'a Card,
    programs: &'a Programs,
    checkpoint: &'a Checkpoint,
}

impl Builder<'_> {
    fn shape(&self, rows: usize, columns: usize, last_only: bool) -> Result<Buffer, GpuError> {
        let words = [rows as u32, (columns / 8) as u32, u32::from(last_only), 0];
        let bytes = words
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<_>>();

        self.card.upload(&[&bytes], BufferUsages::UNIFORM)
    }

    fn project(
        &self,
        weights: &Buffer,
        input: &Buffer,
        output: &Buffer,
        (rows, columns): (usize, usize),
        last_only: bool,
    ) -> Result<Pass, GpuError> {
        let shape = self.shape(rows, columns, last_only)?;

        Ok(Pass {
            groups: self
                .card
                .bind(&self.programs.project, &[weights, input, output, &shape]),
            kind: Kind::Project {
                rows: rows as u32,
                last_only,
            },
        })
    }

    fn stack(
        &self,
        prefix: &str,
        layers: usize,
        scratch: &Scratch<'_>,
    ) -> Result<Stack, super::Error> {
        let (card, programs, checkpoint) = (self.card, self.programs, self.checkpoint);
        let norm = |name: &str, width: usize| {
            checkpoint
                .values(&format!("{prefix}.{name}.weight"), &[width])
                .map(|values| float_bytes(&values))
        };
        let matrix = |name: &str, rows: usize, columns: usize| {
            checkpoint.half(&format!("{prefix}.{name}.weight"), &[rows, columns])
        };
        let mut passes = Vec::with_capacity(layers * 8 + 1);

        for layer in 0..layers {
            let name = |part: &str| format!("layers.{layer}.{part}");
            let input_norm = card.weights(&[&norm(&name("input_layernorm"), WIDTH)?])?;
            let post_norm = card.weights(&[&norm(&name("post_attention_layernorm"), WIDTH)?])?;
            let head_norm = card.weights(&[
                &norm(&name("self_attn.q_norm"), HEAD_WIDTH)?,
                &norm(&name("self_attn.k_norm"), HEAD_WIDTH)?,
            ])?;
            let attention = card.weights(&[
                &matrix(&name("self_attn.q_proj"), CONTEXT, WIDTH)?,
                &matrix(&name("self_attn.k_proj"), WIDTH, WIDTH)?,
                &matrix(&name("self_attn.v_proj"), WIDTH, WIDTH)?,
            ])?;
            let out = card.weights(&[&matrix(&name("self_attn.o_proj"), WIDTH, CONTEXT)?])?;
            let gate = card.weights(&[
                &matrix(&name("mlp.gate_proj"), INNER, WIDTH)?,
                &matrix(&name("mlp.up_proj"), INNER, WIDTH)?,
            ])?;
            let down = card.weights(&[&matrix(&name("mlp.down_proj"), WIDTH, INNER)?])?;
            let cache = card.scratch(CACHE_BYTES as usize / 4);
            let (program, kind) = if layer == 0 {
                (&programs.begin, Kind::Begin)
            } else {
                (&programs.combine, Kind::Combine)
            };

            passes.push(Pass {
                groups: card.bind(
                    program,
                    &[
                        &input_norm,
                        &scratch.change,
                        scratch.residual,
                        &scratch.normal,
                    ],
                ),
                kind,
            });
            passes.push(self.project(
                &attention,
                &scratch.normal,
                &scratch.projected,
                (PROJECTED, WIDTH),
                false,
            )?);
            for (program, kind) in [
                (&programs.remember, Kind::Remember),
                (&programs.attend, Kind::Attend),
            ] {
                passes.push(Pass {
                    groups: card.bind(
                        program,
                        &[
                            &head_norm,
                            &scratch.rotation,
                            &scratch.projected,
                            &cache,
                            &scratch.context,
                        ],
                    ),
                    kind,
                });
            }
            passes.push(self.project(
                &out,
                &scratch.context,
                &scratch.change,
                (WIDTH, CONTEXT),
                false,
            )?);
            passes.push(Pass {
                groups: card.bind(
                    &programs.combine,
                    &[
                        &post_norm,
                        &scratch.change,
                        scratch.residual,
                        &scratch.normal,
                    ],
                ),
                kind: Kind::Combine,
            });

            let shape = self.shape(INNER, WIDTH, false)?;

            passes.push(Pass {
                groups: card.bind(
                    &programs.gate,
                    &[&gate, &scratch.normal, &scratch.gated, &shape],
                ),
                kind: Kind::Gate,
            });
            passes.push(self.project(
                &down,
                &scratch.gated,
                &scratch.change,
                (WIDTH, INNER),
                false,
            )?);
        }

        let last = card.weights(&[&norm("norm", WIDTH)?])?;

        passes.push(Pass {
            groups: card.bind(
                &programs.combine,
                &[&last, &scratch.change, scratch.residual, &scratch.normal],
            ),
            kind: Kind::Combine,
        });

        Ok(Stack { passes })
    }
}

impl Gpu {
    pub fn load(
        checkpoint: &Checkpoint,
        layers: usize,
        predictor_layers: usize,
        rotation: &[f32],
        pad: &[f32],
        codec: (&Checkpoint, Outline),
        allow_software: bool,
    ) -> Result<Self, super::Error> {
        let (card, name) = Card::open(allow_software)?;
        let scope = card.device.push_error_scope(ErrorFilter::Validation);
        let step_layout = card.layout(&[Slot::Uniform], true);

        let programs = card.programs(&step_layout);

        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(GpuError::Program(error).into());
        }

        let residual = card.scratch(PROMPT_PART * WIDTH);
        let scratch = Scratch {
            residual: &residual,
            normal: card.scratch(PROMPT_PART * WIDTH),
            projected: card.scratch(PROMPT_PART * PROJECTED),
            context: card.scratch(PROMPT_PART * CONTEXT),
            change: card.scratch(PROMPT_PART * WIDTH),
            gated: card.scratch(PROMPT_PART * INNER),
            rotation: card.weights(&[&float_bytes(rotation)])?,
        };
        let builder = Builder {
            card: &card,
            programs: &programs,
            checkpoint,
        };

        let talker = builder.stack("talker.model", layers, &scratch)?;
        let predictor = builder.stack("talker.code_predictor.model", predictor_layers, &scratch)?;

        let steps = card.buffer(
            (BATCH * GROUPS + CAPACITY / PROMPT_PART) * STEP_STRIDE,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let step_group = card.steps(&step_layout, &steps);
        let logits = card.scratch(VOCABULARY);
        let keys = card.scratch(VOCABULARY);
        let seen = card.scratch(VOCABULARY);
        let total = card.scratch(WIDTH);
        let codes = card.scratch(CAPACITY * GROUPS);
        let download = card.buffer(
            CAPACITY * GROUPS * 4,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        );
        let pad = card.weights(&[&float_bytes(pad)])?;
        let mut books = Vec::with_capacity(GROUPS);

        for book in 0..GROUPS {
            let (head, table, rows) = if book == 0 {
                (
                    "talker.codec_head.weight".to_owned(),
                    "talker.model.codec_embedding.weight".to_owned(),
                    VOCABULARY,
                )
            } else {
                let index = book - 1;

                (
                    format!("talker.code_predictor.lm_head.{index}.weight"),
                    format!("talker.code_predictor.model.codec_embedding.{index}.weight"),
                    CODEBOOK,
                )
            };

            let head = card.weights(&[&checkpoint.half(&head, &[rows, WIDTH])?])?;
            let table = card.weights(&[&checkpoint.half(&table, &[rows, WIDTH])?])?;
            let mut passes =
                vec![builder.project(&head, &scratch.normal, &logits, (rows, WIDTH), true)?];

            for (program, kind) in [
                (&programs.weigh, Kind::Weigh),
                (&programs.rank, Kind::Rank),
                (&programs.choose, Kind::Choose),
            ] {
                passes.push(Pass {
                    groups: card.bind(
                        program,
                        &[
                            &table,
                            &logits,
                            &keys,
                            &codes,
                            &seen,
                            &residual,
                            &total,
                            &scratch.normal,
                        ],
                    ),
                    kind,
                });
            }
            books.push(passes);
        }

        let resume = Pass {
            groups: card.bind(
                &programs.resume,
                &[
                    &pad,
                    &logits,
                    &keys,
                    &codes,
                    &seen,
                    &residual,
                    &total,
                    &scratch.normal,
                ],
            ),
            kind: Kind::Resume,
        };

        let codec = Codec::load(&card, &step_layout, codec.0, codec.1)?;

        card.queue.submit([]);
        card.device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(WAIT),
            })
            .map_err(GpuError::from)?;
        card.check()?;

        Ok(Self {
            card,
            programs,
            steps,
            step_group,
            residual,
            seen,
            codes,
            download,
            talker,
            predictor,
            books,
            resume,
            codec,
            name,
        })
    }

    fn run(&self, pass: &mut ComputePass<'_>, stage: &Pass, tokens: u32) {
        let programs = &self.programs;
        let (program, x, y) = match stage.kind {
            Kind::Project { rows, last_only } => (
                &programs.project,
                rows.div_ceil(64),
                if last_only { 1 } else { tokens },
            ),
            Kind::Gate => (&programs.gate, INNER as u32 / 64, tokens),
            Kind::Begin => (&programs.begin, tokens, 1),
            Kind::Combine => (&programs.combine, tokens, 1),
            Kind::Remember => (&programs.remember, 32, tokens),
            Kind::Attend => (&programs.attend, 16, tokens),
            Kind::Weigh => (&programs.weigh, 33, 1),
            Kind::Rank => (&programs.rank, 33, 1),
            Kind::Choose => (&programs.choose, 1, 1),
            Kind::Resume => (&programs.resume, 4, 1),
        };

        pass.set_pipeline(&program.pipeline);
        pass.set_bind_group(0, &stage.groups, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }

    fn at(&self, pass: &mut ComputePass<'_>, step: usize) {
        pass.set_bind_group(1, &self.step_group, &[(step * STEP_STRIDE) as u32]);
    }

    fn predict(&self, pass: &mut ComputePass<'_>, index: usize, step: &Step) {
        let choice = &self.books[step.book as usize];

        self.at(pass, index);
        for stage in self.predictor.passes.iter().chain(choice) {
            self.run(pass, stage, step.tokens);
        }
        if step.book as usize == GROUPS - 1 {
            self.run(pass, &self.resume, 1);
        }
    }

    fn write_steps(&self, steps: &[Step]) {
        let mut bytes = vec![0; steps.len() * STEP_STRIDE];

        for (target, step) in bytes.as_chunks_mut::<STEP_STRIDE>().0.iter_mut().zip(steps) {
            target[..STEP_BYTES].copy_from_slice(&step.bytes());
        }
        self.card.queue.write_buffer(&self.steps, 0, &bytes);
    }

    pub fn begin(&self, prompt: &[f32]) -> Result<Session<'_>, GpuError> {
        let mut clear = self
            .card
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());

        clear.clear_buffer(&self.seen, 0, None);
        self.card.queue.submit([clear.finish()]);

        let tokens = prompt.len() / WIDTH;
        let held = tokens.saturating_sub(1) / PROMPT_PART * PROMPT_PART;

        for start in (0..held).step_by(PROMPT_PART) {
            let part = &prompt[start * WIDTH..(start + PROMPT_PART) * WIDTH];

            self.card
                .queue
                .write_buffer(&self.residual, 0, &float_bytes(part));
            self.write_steps(&[Step {
                position: start as u32,
                tokens: PROMPT_PART as u32,
                frame: 0,
                book: 0,
                sampling: Sampling::GREEDY,
                seed: 0,
            }]);

            let passes = &self.talker.passes;

            for part in passes.chunks(passes.len().div_ceil(PROMPT_TURNS)) {
                self.card.compute(|pass| {
                    self.at(pass, 0);
                    for stage in part {
                        self.run(pass, stage, PROMPT_PART as u32);
                    }
                })?;
            }
        }

        self.card
            .queue
            .write_buffer(&self.residual, 0, &float_bytes(&prompt[held * WIDTH..]));
        self.card.check()?;

        Ok(Session {
            gpu: self,
            position: held,
            waiting: tokens - held,
            frame: 0,
        })
    }

    fn read_codes(&self, first: usize, count: usize) -> Result<Vec<Frame>, GpuError> {
        let (sender, receiver) = mpsc::channel();
        let start = (first * GROUPS * 4) as u64;
        let end = start + (count * GROUPS * 4) as u64;

        self.download
            .map_async(MapMode::Read, start..end, move |result| {
                let _ = sender.send(result);
            });
        self.card.device.poll(PollType::Wait {
            submission_index: None,
            timeout: Some(WAIT),
        })?;
        self.card.check()?;
        receiver.recv().map_err(|_| GpuError::Lost)??;

        let frames = {
            let view = self.download.get_mapped_range(start..end)?;

            view.as_chunks::<4>()
                .0
                .iter()
                .map(|word| u32::from_le_bytes(*word))
                .collect::<Vec<_>>()
                .as_chunks::<GROUPS>()
                .0
                .to_vec()
        };

        self.download.unmap();
        Ok(frames)
    }

    pub fn decode(&self, latents: &[f32], count: usize) -> Result<Vec<f32>, GpuError> {
        self.codec.decode(&self.card, latents, count)
    }
}

#[cfg(test)]
pub(super) fn visitor() -> Result<impl FnMut() -> Duration, GpuError> {
    let (card, _) = Card::open(false)?;
    let board = card.scratch(1 << 20);

    Ok(move || {
        let start = std::time::Instant::now();
        let mut encoder = card
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());

        encoder.clear_buffer(&board, 0, None);
        card.queue.submit([encoder.finish()]);
        card.device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(WAIT),
            })
            .unwrap();
        start.elapsed()
    })
}

pub(super) struct Session<'a> {
    gpu: &'a Gpu,
    position: usize,
    waiting: usize,
    frame: usize,
}

impl Session<'_> {
    pub fn room(&self) -> usize {
        CAPACITY - self.position - self.waiting
    }

    pub fn frames(
        &mut self,
        count: usize,
        semantic: Sampling,
        acoustic: Sampling,
        seed: u32,
    ) -> Result<Vec<Frame>, GpuError> {
        let gpu = self.gpu;
        let count = count.min(BATCH).min(self.room());
        let first = self.frame;
        let mut steps = Vec::with_capacity(count * GROUPS);

        for _ in 0..count {
            steps.push(Step {
                position: self.position as u32,
                tokens: self.waiting as u32,
                frame: self.frame as u32,
                book: 0,
                sampling: semantic,
                seed,
            });
            steps.extend((1..GROUPS as u32).map(|book| Step {
                position: if book == 1 { 0 } else { book },
                tokens: if book == 1 { 2 } else { 1 },
                frame: self.frame as u32,
                book,
                sampling: acoustic,
                seed,
            }));
            self.position += self.waiting;
            self.waiting = 1;
            self.frame += 1;
        }
        gpu.write_steps(&steps);

        for (index, frame) in steps.as_chunks::<GROUPS>().0.iter().enumerate() {
            let place = index * GROUPS;
            let (talk, books) = frame.split_at(1);
            let passes = &gpu.talker.passes;

            for part in passes.chunks(passes.len().div_ceil(TALKER_TURNS)) {
                gpu.card.compute(|pass| {
                    gpu.at(pass, place);
                    for stage in part {
                        gpu.run(pass, stage, talk[0].tokens);
                    }
                })?;
            }
            gpu.card.compute(|pass| {
                gpu.at(pass, place);
                for stage in &gpu.books[0] {
                    gpu.run(pass, stage, talk[0].tokens);
                }
            })?;
            for (turn, steps) in books.chunks(BOOKS_PER_TURN).enumerate() {
                gpu.card.compute(|pass| {
                    for (offset, step) in steps.iter().enumerate() {
                        gpu.predict(pass, place + 1 + turn * BOOKS_PER_TURN + offset, step);
                    }
                })?;
            }
        }

        let start = (first * GROUPS * 4) as u64;

        gpu.card.submit(|encoder| {
            encoder.copy_buffer_to_buffer(
                &gpu.codes,
                start,
                &gpu.download,
                start,
                (count * GROUPS * 4) as u64,
            );
        })?;
        gpu.read_codes(first, count)
    }
}
