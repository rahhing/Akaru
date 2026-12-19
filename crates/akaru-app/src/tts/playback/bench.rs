use std::{
    env, fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use akaru_player::{PlaybackPhase, profile::AudioOutput};
use akaru_tts::{ModelId, SpeechRequest, load_synthesizer, model};
use rayon::ThreadPoolBuilder;
use tokio::{sync::mpsc, time::sleep};

use super::{SpeechPlayback, SpeechWav, audio_profile};

const LINES: [(&str, &str); 3] = [
    ("tense", "“Keep still, they’re right outside the door.”"),
    ("shout", "“Get down! Now!”"),
    ("calm", "The river flowed quietly beneath the bridge."),
];

#[tokio::test]
#[ignore]
async fn measure_read_aloud() {
    let directory = PathBuf::from(env::var_os("AKARU_TTS_MODEL").unwrap());
    let samples = PathBuf::from(env::var_os("CARGO_TARGET_DIR").unwrap()).join("samples");
    let label = env::var("AKARU_TTS_LABEL").unwrap_or_else(|_| "before".into());
    let speed = env::var("AKARU_TTS_SPEED").map_or(1.0, |s| s.parse().unwrap());
    let (sender, mut ready) = mpsc::channel(2);
    let start = Instant::now();

    let producer = tokio::task::spawn_blocking(move || {
        let spec = model(ModelId::Qwen3Tts06b);
        let pool = ThreadPoolBuilder::new()
            .num_threads(crate::tts::engine::thread_count(spec, None))
            .build()
            .unwrap();

        let synth = pool.install(|| load_synthesizer(spec, &directory)).unwrap();

        eprintln!(
            "threads={} load={:.3}s",
            pool.current_num_threads(),
            start.elapsed().as_secs_f64()
        );
        for (name, text) in LINES {
            let request = SpeechRequest {
                voice: "ryan".into(),
                text: text.into(),
                speed,
            };
            let begin = Instant::now();
            let chunk = pool.install(|| synth.synthesize(&request)).unwrap();
            let elapsed = begin.elapsed().as_secs_f64();
            let duration = chunk.samples.len() as f64 / f64::from(chunk.sample_rate);

            eprintln!(
                "{name} synth={elapsed:.3}s audio={duration:.3}s RTF={:.3}",
                elapsed / duration
            );
            sender.blocking_send((name, chunk, duration)).unwrap();
        }
    });
    let mut end = None;

    while let Some((name, chunk, duration)) = ready.recv().await {
        let wav = SpeechWav::write(&samples, &chunk).unwrap();
        let mut profile = audio_profile();

        fs::copy(wav.path(), samples.join(format!("{label}-{name}.wav"))).unwrap();
        profile.audio_output = AudioOutput::Null;

        let audio = SpeechPlayback::start(wav, profile).await.unwrap();
        let mut started = false;

        loop {
            let snapshot = audio.session().snapshot();

            if !started && !snapshot.position.is_zero() {
                let onset = start.elapsed().as_secs_f64() - snapshot.position.as_secs_f64();
                let gap = end.map_or(0.0, |last: f64| onset - last);

                eprintln!("{name} onset={onset:.3}s gap={gap:.3}s");
                end = Some(onset + duration);
                started = true;
            }

            match snapshot.phase {
                PlaybackPhase::Ended | PlaybackPhase::Idle => break,
                PlaybackPhase::Ready | PlaybackPhase::Loading => {
                    sleep(Duration::from_millis(25)).await
                }
                phase => panic!("{phase:?}"),
            }
        }

        assert!(started);
    }
    producer.await.unwrap();
}
