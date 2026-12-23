use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use candle_core::{Device, Tensor};
use serde::Deserialize;

use super::{
    super::{
        decoder::{Decoder, Parts},
        gpu::visitor,
        sampling::Sampling,
        text::Tokenizer,
    },
    Backend, Frame, GROUPS, Order, Processor, Talker, last,
};
use crate::{Accelerator, ModelId, model};

#[derive(Deserialize)]
struct Passage {
    text: String,
    prompt: Vec<f32>,
    first_hidden: Vec<f32>,
    codes: Vec<[u32; GROUPS]>,
    audio: Vec<f32>,
}

fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();

    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
}

fn farthest(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

const OPENING: usize = 3;

fn follow(accelerator: Accelerator, plain: bool) {
    let directory = PathBuf::from(env::var_os("AKARU_TTS_MODEL").unwrap());
    let reference = fs::read_to_string(env::var_os("AKARU_TTS_REFERENCE").unwrap()).unwrap();
    let passages: Vec<Passage> = serde_json::from_str(&reference).unwrap();

    let tokenizer = Tokenizer::load(&directory).unwrap();
    let parts = Parts::open(&directory).unwrap();
    let mut talker = Talker::load(&directory, &parts, accelerator, &Device::Cpu).unwrap();

    let decoder = Decoder::load(&parts, talker.card(), &Device::Cpu).unwrap();
    let greedy = Sampling::GREEDY;

    if plain {
        let config = &talker.prompts.config.talker_config;
        let processor = Processor::load(&directory, config, &Device::Cpu).unwrap();

        talker.backend = Backend::Processor(Box::new(processor));
    }

    let rounded = accelerator == Accelerator::Processor && !plain;

    assert_eq!(
        talker.card().is_some(),
        accelerator == Accelerator::GraphicsCard
    );

    for passage in passages {
        let ids = tokenizer.encode(&passage.text).unwrap();
        let order = Order {
            ids: &ids,
            language: "english",
            voice: model(ModelId::Qwen3Tts06b).voice("ryan").unwrap(),
            semantic: Sampling {
                penalty: 1.05,
                ..greedy
            },
            acoustic: greedy,
            seed: 1,
            limit: 100,
            early: true,
        };
        let prompt = talker.prompts.build(&order).unwrap();

        assert_eq!(prompt.len(), passage.prompt.len());
        assert!(farthest(&prompt, &passage.prompt) < 2e-3);

        if let Backend::Processor(processor) = &talker.backend {
            let rows = prompt.len() / talker.prompts.width;
            let input = Tensor::from_vec(prompt, (rows, talker.prompts.width), &Device::Cpu);
            let hidden = processor
                .model
                .sequence(128)
                .forward(input.unwrap())
                .unwrap();
            let hidden = last(&hidden).unwrap().flatten_all().unwrap();
            let same = likeness(&hidden.to_vec1::<f32>().unwrap(), &passage.first_hidden);

            eprintln!("first hidden state likeness {same:.6}");

            assert!(same > 0.999);
        }
        #[cfg(target_arch = "x86_64")]
        if let Backend::Swift(swift) = &talker.backend {
            let same = likeness(
                &swift.first_hidden(talker.prompts.build(&order).unwrap()),
                &passage.first_hidden,
            );

            eprintln!("first hidden state likeness {same:.6}");

            assert!(same > 0.99);
        }

        let mut spoken: Vec<Frame> = Vec::new();

        talker
            .generate(&order, &AtomicBool::new(false), |frames, _| {
                spoken = frames.to_vec();
                Ok(true)
            })
            .unwrap();

        let agreed = spoken
            .iter()
            .zip(&passage.codes)
            .take_while(|(ours, theirs)| ours == theirs)
            .count();
        let semantic = spoken
            .iter()
            .zip(&passage.codes)
            .take_while(|(ours, theirs)| ours[0] == theirs[0])
            .count();

        eprintln!(
            "{accelerator:?}: {agreed} whole frames and {semantic} first codes agree of {} and {}",
            spoken.len(),
            passage.codes.len()
        );

        let opening = spoken.iter().zip(&passage.codes).take(OPENING);
        let matching = opening
            .flat_map(|(ours, theirs)| ours.iter().zip(theirs))
            .filter(|(ours, theirs)| ours == theirs)
            .count();

        eprintln!("{matching} of {} opening codes agree", OPENING * GROUPS);

        let audio = decoder.decode(&passage.codes, 0).unwrap();
        let length = audio.len().min(passage.audio.len());

        let same = likeness(&audio[..length], &passage.audio[..length]);

        eprintln!("audio likeness {same:.6} over {length} samples");

        assert!(same > 0.99);
        assert!(matching * 10 >= OPENING * GROUPS * 9);
        assert!(semantic > OPENING);
        assert!(rounded || agreed == passage.codes.len());
    }
}

#[test]
#[ignore = "needs the installed model and a reference recording"]
fn the_processor_follows_the_original_model() {
    follow(Accelerator::Processor, false);
}

#[test]
#[ignore = "needs the installed model and a reference recording"]
fn the_plain_arithmetic_follows_the_original_model() {
    follow(Accelerator::Processor, true);
}

#[test]
#[ignore = "measures the installed model"]
fn where_the_time_goes() {
    let directory = PathBuf::from(env::var_os("AKARU_TTS_MODEL").unwrap());
    let tokenizer = Tokenizer::load(&directory).unwrap();
    let ids = tokenizer
        .encode("The river flowed quietly beneath the old stone bridge, and nobody came.")
        .unwrap();

    for accelerator in [Accelerator::GraphicsCard, Accelerator::Processor] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(8)
            .build()
            .unwrap();

        pool.install(|| {
            let start = Instant::now();
            let parts = Parts::open(&directory).unwrap();
            let talker = Talker::load(&directory, &parts, accelerator, &Device::Cpu).unwrap();

            let decoder = Decoder::load(&parts, talker.card(), &Device::Cpu).unwrap();

            eprintln!("{accelerator:?}: loaded in {:?}", start.elapsed());

            for round in 0..4 {
                let calm = Sampling {
                    temperature: 0.6,
                    top_k: 50,
                    top_p: 0.9,
                    penalty: 1.05,
                };
                let order = Order {
                    ids: &ids,
                    language: "english",
                    voice: model(ModelId::Qwen3Tts06b).voice("ryan").unwrap(),
                    semantic: calm,
                    acoustic: calm,
                    seed: round,
                    limit: 60,
                    early: true,
                };
                let start = Instant::now();
                let mut first = None;
                let mut spoken = Vec::new();

                talker
                    .generate(&order, &AtomicBool::new(false), |frames, _| {
                        first.get_or_insert_with(|| start.elapsed());
                        spoken = frames.to_vec();
                        Ok(true)
                    })
                    .unwrap();

                let codes = start.elapsed();
                let start = Instant::now();

                decoder.decode(&spoken, 0).unwrap();
                eprintln!(
                    "first six frames {:?}, {} frames in {codes:?} ({:.2} ms each), sound in {:?}",
                    first.unwrap(),
                    spoken.len(),
                    codes.as_secs_f64() * 1000.0 / spoken.len() as f64,
                    start.elapsed()
                );
            }
        });
    }
}

#[test]
#[ignore = "needs the installed model, a reference recording and a graphics card"]
fn the_graphics_card_follows_the_original_model() {
    follow(Accelerator::GraphicsCard, false);
}

#[test]
#[ignore = "needs the installed model and a graphics card"]
fn other_programs_get_the_graphics_card_in_between() {
    let directory = PathBuf::from(env::var_os("AKARU_TTS_MODEL").unwrap());
    let parts = Parts::open(&directory).unwrap();

    let talker = Talker::load(&directory, &parts, Accelerator::GraphicsCard, &Device::Cpu).unwrap();
    let decoder = Decoder::load(&parts, talker.card(), &Device::Cpu).unwrap();
    let ids = Tokenizer::load(&directory)
        .unwrap()
        .encode("The river flowed quietly beneath the old stone bridge, and nobody came.")
        .unwrap();
    let mut visit = visitor().unwrap();

    let mut waits = |during: &dyn Fn() -> bool| {
        let mut waits = Vec::new();

        while during() {
            waits.push(visit());
            thread::sleep(Duration::from_millis(4));
        }
        waits.sort();
        (
            waits.len(),
            waits[waits.len() / 2],
            waits[waits.len() * 99 / 100],
        )
    };
    let start = Instant::now();

    let alone = waits(&|| start.elapsed() < Duration::from_secs(3));
    let speaking = AtomicBool::new(true);

    let shared = thread::scope(|scope| {
        scope.spawn(|| {
            for seed in 0..4 {
                let calm = Sampling {
                    temperature: 0.6,
                    top_k: 30,
                    top_p: 0.9,
                    penalty: 1.05,
                };
                let order = Order {
                    ids: &ids,
                    language: "english",
                    voice: model(ModelId::Qwen3Tts06b).voice("ryan").unwrap(),
                    semantic: calm,
                    acoustic: calm,
                    seed,
                    limit: 60,
                    early: true,
                };

                talker
                    .generate(&order, &AtomicBool::new(false), |frames, _| {
                        decoder.decode(frames, 0)?;
                        Ok(true)
                    })
                    .unwrap();
            }
            speaking.store(false, Ordering::Relaxed);
        });
        waits(&|| speaking.load(Ordering::Relaxed))
    });

    eprintln!(
        "small jobs, middle and 99th of 100 waits: alone {alone:?}, during speech {shared:?}"
    );

    assert!(shared.2 < Duration::from_millis(16));
}
