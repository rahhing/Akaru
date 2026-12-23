use std::{
    collections::VecDeque,
    env, fs,
    path::PathBuf,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

use akaru_player::{PlaybackPhase, profile::AudioOutput};
use akaru_tts::{Accelerator, ModelId, SpeechRequest, load_synthesizer, model};
use rayon::ThreadPoolBuilder;
use tokio::{sync::mpsc, time::sleep};

use super::{SpeechStream, SpeechWav, audio_profile};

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
    let label = env::var("AKARU_TTS_LABEL").unwrap_or_else(|_| "after".into());
    let speed = env::var("AKARU_TTS_SPEED").map_or(1.0, |s| s.parse().unwrap());
    let (sender, mut ready) = mpsc::channel(2);
    let start = Instant::now();

    let producer = tokio::task::spawn_blocking(move || {
        let spec = model(ModelId::Qwen3Tts06b);
        let pool = ThreadPoolBuilder::new()
            .num_threads(crate::tts::engine::thread_count(spec, None))
            .build()
            .unwrap();

        let synth = pool
            .install(|| load_synthesizer(spec, &directory, Accelerator::Automatic))
            .unwrap();

        eprintln!(
            "threads={} load={:.3}s",
            pool.current_num_threads(),
            start.elapsed().as_secs_f64()
        );
        for (name, text) in LINES {
            let request = SpeechRequest {
                speed,
                early: name == LINES[0].0,
                ..SpeechRequest::new(text, "ryan")
            };
            let begin = Instant::now();
            let chunk = pool
                .install(|| {
                    synth.synthesize_with_progress(
                        &request,
                        &AtomicBool::new(false),
                        &mut |prefix| {
                            sender.blocking_send((name, prefix.clone(), false)).unwrap();
                        },
                    )
                })
                .unwrap();
            let elapsed = begin.elapsed().as_secs_f64();
            let duration = chunk.samples.len() as f64 / f64::from(chunk.sample_rate);

            eprintln!(
                "{name} synth={elapsed:.3}s audio={duration:.3}s RTF={:.3}",
                elapsed / duration
            );
            sender.blocking_send((name, chunk, true)).unwrap();
        }
    });
    let mut profile = audio_profile();

    profile.audio_output = AudioOutput::Null;

    let mut audio = SpeechStream::open(24000, profile).await.unwrap();
    let mut accepted = Vec::new();
    let mut boundaries = VecDeque::new();
    let mut done = false;
    let mut previous = None;
    let mut deadline = None::<Duration>;
    let mut underrun = Duration::ZERO;

    loop {
        tokio::select! {
            result = ready.recv(), if !done => {
                let Some((name, chunk, finished)) = result else {
                    audio.finish();
                    done = true;
                    continue;
                };
                let now = start.elapsed();
                let new = &chunk.samples[accepted.len()..];
                let delay = deadline.map_or(Duration::ZERO, |end| now.saturating_sub(end));

                assert!(chunk.samples.starts_with(&accepted));
                if accepted.is_empty() {
                    boundaries.push_back((name, audio.duration()));
                    eprintln!("{name} first PCM={now:.3?} queue gap={delay:.3?}");
                }
                underrun += delay;
                deadline = Some(deadline.unwrap_or(now).max(now) + Duration::from_secs_f64(new.len() as f64 / f64::from(chunk.sample_rate)));
                audio.append(new, 0);
                if finished {
                    let wav = SpeechWav::write(&samples, &chunk).unwrap();

                    fs::copy(wav.path(), samples.join(format!("{label}-{name}.wav"))).unwrap();
                    accepted.clear();
                } else {
                    accepted = chunk.samples;
                }
            },
            _ = sleep(Duration::from_millis(10)) => {}
        }

        let snapshot = audio.session().snapshot();
        let now = start.elapsed().as_secs_f64();

        while let Some(&(name, boundary)) = boundaries.front()
            && snapshot.position > boundary
        {
            let onset = now - (snapshot.position - boundary).as_secs_f64();
            let gap = previous.map_or(0.0, |(wall, position): (f64, Duration)| {
                onset - wall - boundary.saturating_sub(position).as_secs_f64()
            });

            eprintln!("{name} onset={onset:.3}s clock gap={gap:.3}s");
            previous = Some((onset, boundary));
            boundaries.pop_front();
        }
        if done && audio.drained() {
            break;
        }

        assert!(start.elapsed() < Duration::from_secs(180));
        assert!(matches!(
            snapshot.phase,
            PlaybackPhase::Ready
                | PlaybackPhase::Loading
                | PlaybackPhase::Idle
                | PlaybackPhase::Ended
        ));
    }
    eprintln!("total queue starvation={underrun:.3?}");

    producer.await.unwrap();

    assert!(boundaries.is_empty());
}
