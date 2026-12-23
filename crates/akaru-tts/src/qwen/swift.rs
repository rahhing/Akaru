use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use super::{
    Error,
    checkpoint::{Checkpoint, widen},
    crew::{Board, Member, together},
    packed::{BLOCK, Block, Packed, quantize, supported},
    sampling::{Place, Sampling, pick},
    stack::{Desk, Memory, PART, Stack},
    talker::{CODEBOOK, CODEC_END, END, Frame, GROUPS, candidates},
    transformer::Config,
};

const SCORES: usize = CODEC_END + 1;
const ROWS: usize = 128;

struct Embedding {
    halves: Vec<u8>,
    width: usize,
}

struct Book {
    head: Packed,
    embedding: Embedding,
}

struct Bridge {
    weights: Packed,
    bias: Vec<f32>,
}

pub(super) struct Swift {
    talker: Stack,
    head: Packed,
    codec: Embedding,
    predictor: Stack,
    bridge: Option<Bridge>,
    books: Vec<Book>,
}

struct Lead {
    input: Vec<f32>,
    sum: Vec<f32>,
    seen: [bool; CODEBOOK],
    frame: u32,
    codes: Frame,
    frames: Vec<Frame>,
}

pub(super) struct Recital<'a> {
    swift: &'a Swift,
    desk: Desk,
    memory: Memory,
    small_desk: Desk,
    small_memory: Memory,
    scores: Board<f32>,
    pad: Vec<f32>,
    position: usize,
    capacity: usize,
    lead: Mutex<Lead>,
}

impl Embedding {
    fn load(checkpoint: &Checkpoint, name: &str, rows: usize, width: usize) -> Result<Self, Error> {
        Ok(Self {
            halves: checkpoint.half(&format!("{name}.weight"), &[rows, width])?,
            width,
        })
    }

    fn row(&self, row: usize) -> Vec<f32> {
        widen(&self.halves[row * self.width * 2..(row + 1) * self.width * 2])
    }
}

impl Bridge {
    fn cross(&self, input: &[f32], output: &mut [f32]) {
        let mut blocks = vec![Block::EMPTY; input.len() / BLOCK];

        unsafe { quantize(input, &mut blocks) };
        for (row, (value, bias)) in output.iter_mut().zip(&self.bias).enumerate() {
            *value = unsafe { self.weights.row(row, &blocks) } + bias;
        }
    }
}

impl Swift {
    pub fn fits(talker: &Config, predictor: &Config) -> bool {
        supported() && Stack::fits(talker) && Stack::fits(predictor)
    }

    pub fn load(
        checkpoint: &Checkpoint,
        talker: &Config,
        predictor: &Config,
        vocabulary: usize,
        positions: usize,
    ) -> Result<Self, Error> {
        let (width, hidden) = (talker.hidden_size, predictor.hidden_size);
        let small = "talker.code_predictor";
        let packed = |name: &str, rows: usize, columns: usize| {
            checkpoint
                .half(&format!("{name}.weight"), &[rows, columns])
                .map(|half| Packed::new(&[&half], columns))
        };

        let bridge = (width != hidden)
            .then(|| {
                let name = format!("{small}.small_to_mtp_projection");

                Ok::<_, Error>(Bridge {
                    weights: packed(&name, hidden, width)?,
                    bias: checkpoint.values(&format!("{name}.bias"), &[hidden])?,
                })
            })
            .transpose()?;
        let books = (0..GROUPS - 1)
            .map(|book| {
                Ok(Book {
                    head: packed(&format!("{small}.lm_head.{book}"), CODEBOOK, hidden)?,
                    embedding: Embedding::load(
                        checkpoint,
                        &format!("{small}.model.codec_embedding.{book}"),
                        CODEBOOK,
                        width,
                    )?,
                })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Self {
            talker: Stack::load(checkpoint, "talker.model", talker, positions)?,
            head: packed("talker.codec_head", vocabulary, width)?,
            codec: Embedding::load(
                checkpoint,
                "talker.model.codec_embedding",
                vocabulary,
                width,
            )?,
            predictor: Stack::load(checkpoint, &format!("{small}.model"), predictor, GROUPS + 1)?,
            bridge,
            books,
        })
    }

    pub fn begin(&self, prompt: Vec<f32>, pad: Vec<f32>, frames: usize) -> Recital<'_> {
        let width = self.talker.width();
        let capacity = prompt.len() / width + frames + 1;

        Recital {
            swift: self,
            desk: self.talker.desk(PART),
            memory: self.talker.memory(capacity),
            small_desk: self.predictor.desk(2),
            small_memory: self.predictor.memory(GROUPS + 1),
            scores: Board::new(0.0, SCORES),
            pad,
            position: 0,
            capacity,
            lead: Mutex::new(Lead {
                input: prompt,
                sum: Vec::new(),
                seen: [false; CODEBOOK],
                frame: 0,
                codes: [0; GROUPS],
                frames: Vec::new(),
            }),
        }
    }

    #[cfg(test)]
    pub fn first_hidden(&self, prompt: Vec<f32>) -> Vec<f32> {
        let width = self.talker.width();
        let mut recital = self.begin(prompt, vec![0.0; width], 1);

        recital.frames(1, Sampling::GREEDY, Sampling::GREEDY, 0);
        unsafe { recital.desk.hidden.read(0..width) }.to_vec()
    }

    fn enter(&self, input: &[f32], desk: &Desk, token: usize) {
        let width = self.predictor.width();
        let target = unsafe { desk.state.write(token * width..(token + 1) * width) };

        match &self.bridge {
            Some(bridge) => bridge.cross(input, target),
            None => target.copy_from_slice(input),
        }
    }
}

impl Recital<'_> {
    pub fn frames(
        &mut self,
        count: usize,
        semantic: Sampling,
        acoustic: Sampling,
        seed: u32,
    ) -> Vec<Frame> {
        let width = self.swift.talker.width();
        let waiting = self.lead.get_mut().input.len() / width;
        let count = count.min((self.capacity + 1).saturating_sub(self.position + waiting));
        let done = AtomicBool::new(false);
        let recital = &*self;

        if count == 0 {
            return Vec::new();
        }

        together(rayon::current_num_threads(), |member| unsafe {
            recital.work(member, &done, (count, waiting), (semantic, acoustic), seed);
        });

        let lead = self.lead.get_mut();

        self.position += waiting + lead.frames.len().saturating_sub(1);
        std::mem::take(&mut lead.frames)
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    unsafe fn score(&self, member: &Member<'_>, head: &Packed, desk: &Desk, count: usize) {
        let blocks = unsafe { desk.hidden_blocks.read(0..desk.hidden_blocks.len()) };

        member.each(count.div_ceil(ROWS), |part| {
            let rows = part * ROWS..((part + 1) * ROWS).min(count);
            let target = unsafe { self.scores.write(rows.clone()) };

            for (value, row) in target.iter_mut().zip(rows) {
                *value = head.row(row, blocks);
            }
        });
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
    unsafe fn work(
        &self,
        member: &Member<'_>,
        done: &AtomicBool,
        (count, waiting): (usize, usize),
        (semantic, acoustic): (Sampling, Sampling),
        seed: u32,
    ) {
        let swift = self.swift;
        let width = swift.talker.width();
        let mut position = self.position;
        let (mut total, mut left) = (waiting, waiting);

        for _ in 0..count {
            while left > 0 {
                let tokens = left.min(PART);

                member.once(|| {
                    let start = (total - left) * width;
                    let input = &self.lead.lock().input[start..start + tokens * width];

                    unsafe { self.desk.state.write(0..tokens * width) }.copy_from_slice(input);
                });
                unsafe {
                    swift
                        .talker
                        .forward(member, &self.desk, &self.memory, position, tokens);
                }
                position += tokens;
                left -= tokens;
            }
            unsafe { self.score(member, &swift.head, &self.desk, SCORES) };

            member.once(|| {
                let mut lead = self.lead.lock();

                let lead = &mut *lead;
                let scores = unsafe { self.scores.read(0..SCORES) };
                let place = Place {
                    seed,
                    frame: lead.frame,
                    book: 0,
                };

                let choices = candidates(scores, &lead.seen, lead.frame, semantic.penalty);
                let code = pick(&choices, semantic, place);

                lead.codes = [0; GROUPS];
                lead.codes[0] = code as u32;
                if lead.codes[0] == END {
                    lead.frames.push(lead.codes);
                    done.store(true, Ordering::Release);
                    return;
                }
                lead.seen[code] = true;
                lead.sum = swift.codec.row(code);
                swift.enter(
                    unsafe { self.desk.hidden.read(0..width) },
                    &self.small_desk,
                    0,
                );
                swift.enter(&lead.sum, &self.small_desk, 1);
            });
            if done.load(Ordering::Acquire) {
                return;
            }

            for (index, book) in swift.books.iter().enumerate() {
                let (start, tokens) = if index == 0 { (0, 2) } else { (index + 1, 1) };

                unsafe {
                    swift.predictor.forward(
                        member,
                        &self.small_desk,
                        &self.small_memory,
                        start,
                        tokens,
                    );
                    self.score(member, &book.head, &self.small_desk, CODEBOOK);
                }
                member.once(|| {
                    let mut lead = self.lead.lock();

                    let place = Place {
                        seed,
                        frame: lead.frame,
                        book: index as u32 + 1,
                    };
                    let code = pick(unsafe { self.scores.read(0..CODEBOOK) }, acoustic, place);
                    let row = book.embedding.row(code);

                    lead.codes[index + 1] = code as u32;
                    for (sum, value) in lead.sum.iter_mut().zip(&row) {
                        *sum += value;
                    }
                    swift.enter(&row, &self.small_desk, 0);
                });
            }
            member.once(|| {
                let mut lead = self.lead.lock();

                let lead = &mut *lead;
                let next = lead.sum.iter().zip(&self.pad).map(|(a, b)| a + b);

                lead.input = next.collect();
                lead.frame += 1;
                lead.frames.push(lead.codes);
            });
            (total, left) = (1, 1);
        }
    }
}
