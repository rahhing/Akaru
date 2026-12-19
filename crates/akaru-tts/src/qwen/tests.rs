use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

use akaru_net::{ClientProfile, FetchRequest, ScopedClient};
use hound::{SampleFormat, WavSpec, WavWriter};
use rayon::ThreadPoolBuilder;
use sha2::{Digest, Sha256};
use tokio::runtime::Builder;

use super::{
    append_estimated_timings, load, passage, tempo,
    text::{Tokenizer, check_reference},
};
use crate::{ModelFile, ModelId, ModelSpec, SpeechChunk, SpeechRequest, TtsError, model};

fn verified(path: &Path, file: &ModelFile) -> bool {
    if !fs::metadata(path).is_ok_and(|meta| meta.len() == file.bytes) {
        return false;
    }

    let mut input = File::open(path).unwrap();
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];

    loop {
        let n = input.read(&mut buffer).unwrap();

        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }

    hash.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        == file.sha256
}

async fn download(spec: &ModelSpec, directory: &Path) {
    let profile = ClientProfile {
        request_timeout: Duration::from_secs(1800),
        ..ClientProfile::default()
    };
    let client = ScopedClient::public_uncredentialed(profile).unwrap();

    for file in spec.files {
        let path = directory.join(file.path);

        if verified(&path, file) {
            continue;
        }

        fs::create_dir_all(path.parent().unwrap()).unwrap();

        let mut response = client
            .fetch_stream(FetchRequest::get(spec.file_url(file)))
            .await
            .unwrap();

        assert_eq!(response.status, 200);

        let part = path.with_extension("part");
        let mut out = File::create(&part).unwrap();
        let mut downloaded = 0;

        while let Some(bytes) = response.chunk().await.unwrap() {
            downloaded += bytes.len() as u64;

            assert!(downloaded <= file.bytes);

            out.write_all(&bytes).unwrap();
        }

        drop(out);

        assert!(verified(&part, file), "{}", file.path);

        fs::rename(part, path).unwrap();
    }
}

fn write_wav(path: &Path, rate: u32, samples: &[f32]) {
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

fn speak(id: ModelId) {
    let spec = model(id);
    let target = env::var_os("CARGO_TARGET_DIR").unwrap();
    let directory = Path::new(&target).join(id.slug());
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();

    runtime.block_on(download(spec, &directory));
    check_reference(&Tokenizer::load(&directory).unwrap());

    let request = SpeechRequest {
        voice: "ryan".to_owned(),
        text: "The sun rose over the quiet village. A little bird began to sing.".to_owned(),
        speed: 1.0,
    };
    let pool = ThreadPoolBuilder::new().num_threads(6).build().unwrap();
    let start = Instant::now();
    let synth = pool.install(|| load(spec, &directory)).unwrap();

    eprintln!(
        "{} loaded in {:.2}s",
        spec.name,
        start.elapsed().as_secs_f64()
    );

    let mut invalid = request.clone();

    invalid.voice.clear();

    assert!(matches!(
        synth.synthesize(&invalid),
        Err(TtsError::UnknownVoice { .. })
    ));
    assert_eq!(synth.model().id, id);

    let start = Instant::now();
    let chunk = pool.install(|| synth.synthesize(&request).unwrap());
    let elapsed = start.elapsed().as_secs_f64();
    let duration = chunk.samples.len() as f64 / f64::from(chunk.sample_rate);
    let rms =
        (chunk.samples.iter().map(|x| x * x).sum::<f32>() / chunk.samples.len() as f32).sqrt();

    write_wav(
        &Path::new(&target).join(format!("{}.wav", id.slug())),
        chunk.sample_rate,
        &chunk.samples,
    );
    eprintln!(
        "{elapsed:.3}s synthesis, {duration:.3}s audio, {:.3} real-time factor, RMS {rms:.5}",
        elapsed / duration
    );

    if let Ok(status) = fs::read_to_string("/proc/self/status")
        && let Some(line) = status.lines().find(|line| line.starts_with("VmHWM:"))
    {
        eprintln!("{line}");
    }

    assert_eq!(chunk.sample_rate, 24000);
    assert_eq!(chunk.words.len(), 13);
    assert!((2.0..13.0).contains(&duration));
    assert!((0.002..0.5).contains(&rms));
    assert!(chunk.samples.iter().all(|sample| sample.is_finite()));
}

#[test]
#[ignore]
fn custom_voice_06b() {
    speak(ModelId::Qwen3Tts06b);
}

#[test]
#[ignore]
fn custom_voice_17b() {
    speak(ModelId::Qwen3Tts17b);
}

#[test]
fn disk_matches_both_complete_model_downloads() {
    for (id, bytes) in [
        (ModelId::Qwen3Tts06b, 2_498_383_173),
        (ModelId::Qwen3Tts17b, 4_520_159_149),
    ] {
        let spec = model(id);

        assert_eq!(spec.download_bytes(), bytes);
        assert_eq!(spec.requirements.disk, bytes);
        assert_eq!(spec.voices.len(), 9);
        assert!(spec.voices.iter().all(|voice| voice.file.is_none()));
    }
}

#[test]
fn character_weights_preserve_utf8_offsets_across_passages() {
    let source = "A, café. 猫！";
    let mut chunk = SpeechChunk {
        sample_rate: 24000,
        ..SpeechChunk::default()
    };
    let second = source.find('猫').unwrap();

    append_estimated_timings(&mut chunk, &source[..second], 0, 24_000);
    chunk.samples.resize(24_000, 0.0);
    append_estimated_timings(&mut chunk, &source[second..], second, 12_000);

    let words = &chunk.words;

    assert_eq!(words.len(), 3);
    assert_eq!(&source[words[1].text.clone()], "café");
    assert_eq!(&source[words[2].text.clone()], "猫");
    assert_eq!(words[0].start, Duration::ZERO);
    assert_eq!(words[0].end, Duration::from_millis(200));
    assert_eq!(words[1].end, Duration::from_secs(1));
    assert_eq!(words[2].end, Duration::from_millis(1500));
    assert!(words.windows(2).all(|pair| pair[0].end == pair[1].start));
}

#[test]
fn playback_speed_changes_estimated_duration_at_native_rate() {
    for (speed, ms) in [(0.5, 2000), (1.0, 1000), (1.25, 800)] {
        let mut chunk = SpeechChunk {
            sample_rate: 24000,
            ..SpeechChunk::default()
        };

        let samples = tempo::stretch(vec![0.; 24000], 24000, speed);

        append_estimated_timings(&mut chunk, "Hello!", 0, samples.len());

        assert_eq!(chunk.sample_rate, 24000);
        assert_eq!(chunk.words[0].end, Duration::from_millis(ms));
    }

    for speed in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(tempo::validate(speed).is_err());
    }
}

#[test]
fn passage_breaks_prefer_whole_sentences_then_words() {
    let sentence = format!("読みます。{}", "猫".repeat(400));
    let words = format!("Two words {}", "猫".repeat(400));
    let unbroken = "猫".repeat(400);

    assert_eq!(passage(&sentence), "読みます。");
    assert_eq!(passage(&words), "Two words ");
    assert_eq!(passage(&unbroken).chars().count(), 160);
    assert_eq!(passage(""), "");
}

#[test]
fn trim_keeps_quiet_edges_and_never_removes_an_internal_pause() {
    let mut samples = vec![0.; 24000];

    samples[7200..9600].fill(0.1);
    samples[14400..16800].fill(0.1);

    assert_eq!(super::trim_padding(&samples, 24000), &samples[5760..18720]);
    assert!(super::trim_padding(&[0.; 24000], 24000).is_empty());
}
