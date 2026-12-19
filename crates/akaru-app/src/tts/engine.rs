use std::{path::Path, thread};

use akaru_tts::{ModelFamily, ModelId, ModelSpec, SpeechChunk, Synthesizer, TtsError};
use rayon::{ThreadPool, ThreadPoolBuilder};

use super::TtsServiceError;

pub(super) struct Engine {
    synthesizer: Box<dyn Synthesizer>,
    threads: Option<u32>,
    pool: ThreadPool,
}

impl Engine {
    pub(super) fn id(&self) -> ModelId {
        self.synthesizer.model().id
    }
}

pub(super) fn thread_count(spec: &ModelSpec, requested: Option<u32>) -> usize {
    match (requested.filter(|n| *n > 0), spec.family) {
        (Some(limit), _) => limit as usize,
        (None, ModelFamily::Qwen3Tts) => thread::available_parallelism()
            .map_or(1, usize::from)
            .min(6),
        (None, ModelFamily::Kokoro) => 0,
    }
}

pub(super) fn synthesize(
    slot: &mut Option<Engine>,
    spec: &'static ModelSpec,
    directory: &Path,
    threads: Option<u32>,
    render: impl FnOnce(&dyn Synthesizer) -> Result<SpeechChunk, TtsError> + Send,
    load: impl FnOnce(&'static ModelSpec, &Path) -> Result<Box<dyn Synthesizer>, TtsError> + Send,
) -> Result<SpeechChunk, TtsServiceError> {
    let threads = threads.filter(|count| *count > 0);
    let engine = match slot {
        Some(loaded) if loaded.id() == spec.id && loaded.threads == threads => loaded,
        _ => {
            *slot = None;

            let pool = ThreadPoolBuilder::new()
                .num_threads(thread_count(spec, threads))
                .build()?;
            let synthesizer = pool.install(|| load(spec, directory))?;

            slot.insert(Engine {
                synthesizer,
                threads,
                pool,
            })
        }
    };

    Ok(engine
        .pool
        .install(|| render(engine.synthesizer.as_ref()))?)
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use akaru_tts::{ModelSpec, SpeechChunk, SpeechRequest, Synthesizer, TtsError, catalog};

    use super::synthesize;

    struct Fixture {
        spec: &'static ModelSpec,
        live: Arc<AtomicUsize>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Synthesizer for Fixture {
        fn model(&self) -> &'static ModelSpec {
            self.spec
        }

        fn synthesize(&self, _: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
            Ok(SpeechChunk {
                sample_rate: rayon::current_num_threads() as u32,
                ..SpeechChunk::default()
            })
        }
    }

    #[test]
    fn caches_one_engine_and_applies_the_thread_limit_to_loading_and_speech() {
        let live = Arc::new(AtomicUsize::new(0));
        let mut loads = 0;
        let mut slot = None;
        let request = SpeechRequest {
            voice: String::new(),
            text: String::new(),
            speed: 1.0,
        };

        for (index, threads) in [(0, 1), (0, 1), (1, 1), (1, 2)] {
            let chunk = synthesize(
                &mut slot,
                &catalog()[index],
                Path::new("."),
                Some(threads),
                |engine| engine.synthesize(&request),
                |spec, _| {
                    assert_eq!(rayon::current_num_threads(), threads as usize);
                    assert_eq!(live.fetch_add(1, Ordering::SeqCst), 0);

                    loads += 1;

                    Ok(Box::new(Fixture {
                        spec,
                        live: live.clone(),
                    }))
                },
            )
            .unwrap();

            assert_eq!(chunk.sample_rate, threads);
        }

        assert_eq!(loads, 3);

        drop(slot);

        assert_eq!(live.load(Ordering::SeqCst), 0);
    }
}

#[cfg(test)]
mod cancellation {
    use std::sync::atomic::Ordering;

    use akaru_tts::{ModelId, model};

    use super::{super::CancelOnDrop, thread_count};

    #[test]
    fn dropping_the_request_signals_the_worker_even_while_it_waits_for_the_engine() {
        let guard = CancelOnDrop::default();
        let worker = guard.0.clone();

        assert!(!worker.load(Ordering::Relaxed));

        drop(guard);

        assert!(worker.load(Ordering::Relaxed));
    }

    #[test]
    fn automatic_qwen_threads_leave_headroom_and_explicit_limits_take_priority() {
        let qwen = model(ModelId::Qwen3Tts06b);

        assert!((1..=6).contains(&thread_count(qwen, None)));
        assert_eq!(thread_count(qwen, Some(12)), 12);
        assert_eq!(thread_count(model(ModelId::Kokoro82m), None), 0);
    }
}
