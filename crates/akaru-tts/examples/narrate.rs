use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::PathBuf,
    sync::atomic::AtomicBool,
    time::Instant,
};

use akaru_tts::{Accelerator, SpeechRequest, catalog, load_synthesizer, model};
use hound::{SampleFormat, WavSpec, WavWriter};
use rayon::ThreadPoolBuilder;
use serde::Deserialize;

#[derive(Deserialize)]
struct Passage {
    id: String,
    lines: Vec<String>,
}

fn write_wav(path: PathBuf, rate: u32, samples: &[f32]) {
    let spec = WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut wav = WavWriter::create(path, spec).unwrap();

    for sample in samples {
        wav.write_sample((sample * f32::from(i16::MAX)).round() as i16)
            .unwrap();
    }
    wav.finalize().unwrap();
}

fn main() {
    let options: HashMap<String, String> = env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| (pair[0].trim_start_matches("--").to_owned(), pair[1].clone()))
        .collect();
    let option = |name: &str, fallback: &str| {
        options
            .get(name)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    };
    let slug = option("model", "qwen3-tts-0.6b");
    let id = catalog()
        .iter()
        .map(|spec| spec.id)
        .find(|id| id.slug() == slug)
        .unwrap();
    let directory = PathBuf::from(&options["directory"]);
    let out = PathBuf::from(&options["out"]);
    let voice = option("voice", "ryan");
    let only = option("only", "");
    let accelerator = match option("device", "automatic").as_str() {
        "processor" => Accelerator::Processor,
        "card" => Accelerator::GraphicsCard,
        _ => Accelerator::Automatic,
    };
    let threads = option("threads", "6").parse().unwrap();
    let corpus: Vec<Passage> =
        serde_json::from_slice(&fs::read(option("corpus", "corpus.json")).unwrap()).unwrap();
    let pool = ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap();

    fs::create_dir_all(&out).unwrap();

    let begin = Instant::now();
    let synth = pool
        .install(|| load_synthesizer(model(id), &directory, accelerator))
        .unwrap();

    eprintln!(
        "load {:.3} on {}",
        begin.elapsed().as_secs_f64(),
        synth.graphics_card().unwrap_or("processor")
    );

    let mut report = BufWriter::new(File::create(out.join("times.jsonl")).unwrap());

    for passage in corpus
        .iter()
        .filter(|passage| only.is_empty() || only.split(',').any(|key| passage.id.starts_with(key)))
    {
        for (index, line) in passage.lines.iter().enumerate() {
            let request = SpeechRequest {
                early: option("early", "no") == "yes",
                ..SpeechRequest::new(line.clone(), voice.clone())
            };
            let begin = Instant::now();
            let mut first = None;

            let result = pool.install(|| {
                synth.synthesize_with_progress(&request, &AtomicBool::new(false), &mut |_| {
                    first.get_or_insert_with(|| begin.elapsed().as_secs_f64());
                })
            });
            let elapsed = begin.elapsed().as_secs_f64();
            let (seconds, failure) = match &result {
                Ok(chunk) => (chunk.samples.len() as f64 / 24000.0, None),
                Err(error) => (0.0, Some(error.to_string())),
            };

            if let Ok(chunk) = result {
                write_wav(
                    out.join(format!("{}_{index}.wav", passage.id)),
                    chunk.sample_rate,
                    &chunk.samples,
                );
            }

            let record = serde_json::json!({
                "id": passage.id,
                "line": index,
                "text": line,
                "synthesis": elapsed,
                "first": first.unwrap_or(elapsed),
                "audio": seconds,
                "failure": failure,
            });

            writeln!(report, "{record}").unwrap();
            report.flush().unwrap();
            eprintln!(
                "{}_{index} synth {elapsed:.2} audio {seconds:.2} {}",
                passage.id,
                failure.unwrap_or_default()
            );
        }
    }
}
