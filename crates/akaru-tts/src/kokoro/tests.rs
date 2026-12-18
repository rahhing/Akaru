use std::{
    env,
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use akaru_net::{ClientProfile, FetchRequest, ScopedClient};
use sha2::{Digest, Sha256};

use super::{DICTIONARIES, MISAKI_REVISION, SAMPLE_RATE, load};
use crate::{ModelId, ModelSpec, SpeechChunk, SpeechRequest, TtsError, model};

const SENTENCE: &str = "The sun set over a quiet lake.";
const PARAGRAPH: &str =
    "The sun set over a quiet lake. Beyond the trees, a small bird began to sing.";

#[test]
fn catalog_lists_all_english_voices_and_only_pinned_downloads() {
    let spec = model(ModelId::Kokoro82m);

    assert_eq!(spec.voices.len(), 28);
    assert_eq!(spec.files.len(), 34);
    assert!(spec.download_bytes() <= spec.requirements.disk);
    assert_eq!(MISAKI_REVISION.len(), 40);
    assert!(MISAKI_REVISION.bytes().all(|byte| byte.is_ascii_hexdigit()));

    for voice in spec.voices {
        assert_eq!(voice.language, "English");
        assert_eq!(
            voice.accent,
            if voice.id.starts_with('a') {
                "American"
            } else {
                "British"
            }
        );
        assert_eq!(
            voice.gender,
            if voice.id.as_bytes()[1] == b'f' {
                "Female"
            } else {
                "Male"
            }
        );
        assert!(spec.files.iter().any(|file| Some(file.path) == voice.file));
    }
    for file in spec.files {
        let root = if DICTIONARIES.contains(file) {
            format!("https://raw.githubusercontent.com/hexgrad/misaki/{MISAKI_REVISION}")
        } else {
            format!(
                "https://huggingface.co/hexgrad/Kokoro-82M/resolve/{}",
                spec.revision
            )
        };

        assert_eq!(spec.file_url(file), format!("{root}/{}", file.path));
    }
}

async fn download(spec: &ModelSpec, directory: &Path) {
    let client = ScopedClient::public_uncredentialed(ClientProfile {
        request_timeout: Duration::from_secs(600),
        ..Default::default()
    })
    .unwrap();
    for file in spec.files {
        let path = directory.join(file.path);
        let mut digest = Sha256::new();

        if path.is_file() {
            let input = fs::File::open(&path).unwrap();
            let mut reader = BufReader::new(input);

            loop {
                let bytes = reader.fill_buf().unwrap();

                if bytes.is_empty() {
                    break;
                }

                let length = bytes.len();

                digest.update(bytes);
                reader.consume(length);
            }
        } else {
            let mut response = client
                .fetch_stream(FetchRequest::get(spec.file_url(file)))
                .await
                .unwrap();

            assert!(
                response.is_success(),
                "{} HTTP {}",
                file.path,
                response.status
            );

            fs::create_dir_all(path.parent().unwrap()).unwrap();

            let mut output = fs::File::create(&path).unwrap();
            while let Some(bytes) = response.chunk().await.unwrap() {
                digest.update(&bytes);
                output.write_all(&bytes).unwrap();
            }
        }

        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            file.bytes,
            "{}",
            file.path
        );

        let mut hex = String::with_capacity(64);

        for byte in digest.finalize() {
            write!(hex, "{byte:02x}").unwrap();
        }

        assert_eq!(hex, file.sha256, "{}", file.path);

        println!("verified {}", file.path);
    }
}

fn save_wav(path: &Path, chunk: &SpeechChunk) {
    let data_size = (chunk.samples.len() * 2) as u32;
    let mut wav = b"RIFF".to_vec();

    wav.extend((36 + data_size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(chunk.sample_rate.to_le_bytes());
    wav.extend((chunk.sample_rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data_size.to_le_bytes());
    for sample in &chunk.samples {
        wav.extend(((sample.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    fs::write(path, wav).unwrap();
}

#[tokio::test]
#[ignore]
async fn synthesize_pinned_english_voices() {
    let target = PathBuf::from(
        env::var_os("CARGO_TARGET_DIR")
            .expect("set CARGO_TARGET_DIR for Kokoro downloads and WAV output"),
    );
    let directory = target.join("kokoro-82m");
    let spec = model(ModelId::Kokoro82m);

    download(spec, &directory).await;

    for voice in spec.voices {
        let embedding = super::weights::voice(&directory, voice.file.unwrap()).unwrap();

        assert_eq!(embedding.dims(), [510, 256]);
    }

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();
    let engine = pool.install(|| load(spec, &directory)).unwrap();

    assert_eq!(engine.model().id, spec.id);

    let synthesize = |text: &str, voice: &str, speed: f32| {
        let request = SpeechRequest {
            text: text.to_owned(),
            voice: voice.to_owned(),
            speed,
        };
        pool.install(|| engine.synthesize(&request))
    };

    assert!(matches!(
        synthesize(SENTENCE, "missing", 1.0),
        Err(TtsError::UnknownVoice { .. })
    ));
    assert!(synthesize(SENTENCE, "af_heart", 0.0).is_err());
    assert!(
        synthesize("...", "af_heart", 1.0)
            .unwrap()
            .samples
            .is_empty()
    );

    for voice in ["af_heart", "bm_george"] {
        let start = Instant::now();
        let chunk = synthesize(PARAGRAPH, voice, 1.0).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        let seconds = chunk.samples.len() as f64 / f64::from(chunk.sample_rate);
        let rms = (chunk
            .samples
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
            / chunk.samples.len() as f64)
            .sqrt();

        let rate = chunk.words.len() as f64 * 60.0 / seconds;

        println!(
            "{voice} {seconds:.3}s audio in {elapsed:.3}s RTF {:.3}, RMS {rms:.5}, {rate:.1} words/minute",
            elapsed / seconds
        );

        assert_eq!(chunk.sample_rate, SAMPLE_RATE);
        assert_eq!(chunk.words.len(), PARAGRAPH.split_whitespace().count());
        assert!((0.005..0.3).contains(&rms));
        assert!((80.0..280.0).contains(&rate));
        assert!(
            chunk
                .words
                .windows(2)
                .all(|pair| pair[0].end <= pair[1].start)
        );
        assert!(
            chunk
                .words
                .iter()
                .all(|word| word.start < word.end && word.end.as_secs_f64() <= seconds)
        );
        assert_eq!(&PARAGRAPH[chunk.words.last().unwrap().text.clone()], "sing");

        save_wav(&target.join(format!("{voice}.wav")), &chunk);
    }

    let sentence = synthesize(SENTENCE, "af_heart", 1.0).unwrap();
    let fast = synthesize(SENTENCE, "af_heart", 1.5).unwrap();

    let bounds: Vec<_> = sentence
        .words
        .iter()
        .map(|word| (word.start.as_micros(), word.end.as_micros()))
        .collect();

    assert_eq!(sentence.samples.len(), 57_600);
    assert_eq!(
        bounds,
        [
            (275_000, 387_500),
            (387_500, 787_500),
            (787_500, 962_500),
            (962_500, 1_137_500),
            (1_137_500, 1_200_000),
            (1_200_000, 1_575_000),
            (1_575_000, 2_150_000),
        ]
    );
    assert!(fast.samples.len() < sentence.samples.len());

    println!(
        "sentence {} samples, at 1.5x {} samples",
        sentence.samples.len(),
        fast.samples.len()
    );
    save_wav(&target.join("sentence.wav"), &sentence);
}
