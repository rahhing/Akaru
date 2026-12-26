use std::{
    cell::Cell,
    path::{Path, PathBuf},
    thread,
};

use akaru_tts::{Accelerator, ModelFamily, ModelId, ModelSpec, SpeechChunk, Synthesizer, TtsError};
use rayon::{ThreadPool, ThreadPoolBuilder};

use super::{TtsServiceError, haste::Haste};

const BUILT_FOR_PHONES: bool = cfg!(any(target_os = "android", target_os = "ios"));

pub(crate) struct Engine {
    synthesizer: Box<dyn Synthesizer>,
    threads: Option<u32>,
    accelerator: Accelerator,
    pool: ThreadPool,
    haste: Cell<Haste>,
}

pub(super) struct Wanted {
    pub spec: &'static ModelSpec,
    pub directory: PathBuf,
    pub threads: Option<u32>,
    pub accelerator: Accelerator,
    pub haste: Haste,
}

pub(super) type Load<'a> = dyn Fn(&'static ModelSpec, &Path, Accelerator) -> Result<Box<dyn Synthesizer>, TtsError>
    + Sync
    + 'a;

impl Engine {
    #[cfg(any(test, feature = "stand-in"))]
    pub(crate) fn around(synthesizer: Box<dyn Synthesizer>) -> Result<Self, TtsServiceError> {
        Ok(Self {
            synthesizer,
            threads: None,
            accelerator: Accelerator::Automatic,
            pool: ThreadPoolBuilder::new().num_threads(1).build()?,
            haste: Cell::new(Haste::SomebodyWaits),
        })
    }

    pub(super) fn id(&self) -> ModelId {
        self.synthesizer.model().id
    }

    pub(super) fn graphics_card(&self) -> Option<String> {
        self.synthesizer.graphics_card().map(str::to_owned)
    }

    fn render(
        &self,
        haste: Haste,
        work: impl FnOnce(&dyn Synthesizer) -> Result<SpeechChunk, TtsError> + Send,
    ) -> Result<SpeechChunk, TtsError> {
        if self.haste.replace(haste) != haste {
            self.pool.broadcast(|_| haste.take_up());
        }

        let synthesizer = self.synthesizer.as_ref();

        self.pool.install(|| work(synthesizer))
    }

    fn is(&self, wanted: &Wanted) -> bool {
        self.id() == wanted.spec.id
            && self.threads == wanted.threads
            && self.accelerator == wanted.accelerator
    }
}

pub(super) fn thread_count(spec: &ModelSpec, requested: Option<u32>) -> usize {
    let available = thread::available_parallelism().map_or(1, usize::from);

    match (requested.filter(|n| *n > 0), spec.family) {
        (_, ModelFamily::Device) => 1,
        (limit, ModelFamily::Kokoro) if BUILT_FOR_PHONES => half_of(available, limit),
        (Some(limit), _) => limit as usize,
        (None, ModelFamily::Qwen3Tts) => (available / 2).max(available.min(4)).min(8),
        (None, ModelFamily::Kokoro) => 0,
    }
}

fn half_of(available: usize, requested: Option<u32>) -> usize {
    let half = (available / 2).max(1);

    requested.map_or(half, |limit| half.min(limit as usize))
}

fn open(
    wanted: &Wanted,
    accelerator: Accelerator,
    load: &impl Loader,
) -> Result<Engine, TtsServiceError> {
    let pool = ThreadPoolBuilder::new()
        .num_threads(thread_count(wanted.spec, wanted.threads))
        .build()?;
    let synthesizer = pool.install(|| load(wanted.spec, &wanted.directory, accelerator))?;

    Ok(Engine {
        synthesizer,
        threads: wanted.threads,
        accelerator: wanted.accelerator,
        pool,
        haste: Cell::new(Haste::SomebodyWaits),
    })
}

pub(super) trait Loader:
    Fn(&'static ModelSpec, &std::path::Path, Accelerator) -> Result<Box<dyn Synthesizer>, TtsError>
    + Sync
{
}

impl<T> Loader for T where
    T: Fn(
            &'static ModelSpec,
            &std::path::Path,
            Accelerator,
        ) -> Result<Box<dyn Synthesizer>, TtsError>
        + Sync
{
}

pub(super) fn ready(
    slot: &mut Option<Engine>,
    wanted: Wanted,
    load: impl Loader,
) -> Result<&Engine, TtsServiceError> {
    if !slot.as_ref().is_some_and(|engine| engine.is(&wanted)) {
        *slot = None;
        *slot = Some(open(&wanted, wanted.accelerator, &load)?);
    }
    slot.as_ref().ok_or(TtsServiceError::NoModel)
}

pub(super) fn synthesize(
    slot: &mut Option<Engine>,
    wanted: Wanted,
    mut render: impl FnMut(&dyn Synthesizer) -> Result<SpeechChunk, TtsError> + Send,
    load: impl Loader,
) -> Result<SpeechChunk, TtsServiceError> {
    if !slot.as_ref().is_some_and(|engine| engine.is(&wanted)) {
        *slot = None;
        *slot = Some(open(&wanted, wanted.accelerator, &load)?);
    }

    let engine = slot.as_ref().ok_or(TtsServiceError::NoModel)?;
    let result = engine.render(wanted.haste, &mut render);

    match result {
        Err(error) if error.lost_graphics_card() => {
            *slot = None;

            let engine = slot.insert(open(&wanted, Accelerator::Processor, &load)?);

            Ok(engine.render(wanted.haste, render)?)
        }

        result => Ok(result?),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use akaru_tts::{
        Accelerator, ModelSpec, SpeechChunk, SpeechRequest, Synthesizer, TtsError, catalog,
    };
    use parking_lot::Mutex;

    use super::{Haste, Wanted, synthesize};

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
        let loads = AtomicUsize::new(0);
        let mut slot = None;
        let request = SpeechRequest::new("", "");

        for (index, threads) in [(0, 1), (0, 1), (1, 1), (1, 2)] {
            let chunk = synthesize(
                &mut slot,
                Wanted {
                    spec: &catalog()[index],
                    directory: PathBuf::from("."),
                    threads: Some(threads),
                    accelerator: Accelerator::Automatic,
                    haste: Haste::EnoughIsReady,
                },
                |engine| engine.synthesize(&request),
                |spec: &'static ModelSpec, _: &std::path::Path, _| {
                    assert_eq!(rayon::current_num_threads(), threads as usize);
                    assert_eq!(live.fetch_add(1, Ordering::SeqCst), 0);

                    loads.fetch_add(1, Ordering::SeqCst);

                    Ok(Box::new(Fixture {
                        spec,
                        live: live.clone(),
                    }) as Box<dyn Synthesizer>)
                },
            )
            .unwrap();

            assert_eq!(chunk.sample_rate, threads);
        }

        assert_eq!(loads.load(Ordering::SeqCst), 3);

        drop(slot);

        assert_eq!(live.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_lost_graphics_card_is_replaced_by_the_processor_for_the_same_line() {
        let used = Mutex::new(Vec::new());
        let mut slot = None;
        let mut tries = 0;

        let chunk = synthesize(
            &mut slot,
            Wanted {
                spec: &catalog()[1],
                directory: PathBuf::from("."),
                threads: Some(1),
                accelerator: Accelerator::Automatic,
                haste: Haste::SomebodyWaits,
            },
            |engine| {
                tries += 1;

                if tries == 1 {
                    return Err(TtsError::graphics_card_lost());
                }
                engine.synthesize(&SpeechRequest::new("", ""))
            },
            |spec: &'static ModelSpec, _: &std::path::Path, accelerator| {
                used.lock().push(accelerator);

                Ok(Box::new(Fixture {
                    spec,
                    live: Arc::new(AtomicUsize::new(1)),
                }) as Box<dyn Synthesizer>)
            },
        );

        assert!(chunk.is_ok());
        assert_eq!(
            *used.lock(),
            [Accelerator::Automatic, Accelerator::Processor]
        );
    }
}

#[cfg(test)]
mod cancellation {
    use std::sync::atomic::Ordering;

    use akaru_tts::{ModelId, model};

    use super::{super::CancelOnDrop, half_of, thread_count};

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

        assert!((1..=8).contains(&thread_count(qwen, None)));
        assert_eq!(thread_count(qwen, Some(12)), 12);
        assert_eq!(thread_count(model(ModelId::Kokoro82m), None), 0);
        assert_eq!(thread_count(model(ModelId::Device), Some(4)), 1);
    }

    #[test]
    fn a_phone_lends_a_voice_model_no_more_than_half_of_its_processors() {
        assert_eq!(half_of(8, None), 4);
        assert_eq!(half_of(8, Some(2)), 2);
        assert_eq!(half_of(6, Some(6)), 3);
        assert_eq!(half_of(1, None), 1);
    }
}
