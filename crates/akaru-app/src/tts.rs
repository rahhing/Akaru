mod download;
mod engine;
mod playback;
mod pronunciation;

use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use akaru_downloads::{DiskSpaceProbe, StatvfsProbe, StorageError};
use akaru_net::FetchError;
use akaru_player::PlayerError;
use akaru_store::{Record, TableSpec};
use akaru_tts::{
    Accelerator, Fit, HardwareProfile, InstallState, ModelId, ModelSpec, ModelStore,
    RequirementCheck, SpeechChunk, SpeechRequest, TtsError,
};
#[cfg(feature = "stand-in")]
pub(crate) use engine::Engine;
use parking_lot::Mutex;
pub use playback::{SpeechPlayback, SpeechStream, SpeechWav};
pub use pronunciation::TtsPronunciations;
use serde::{Deserialize, Serialize};

use crate::{
    App, DataDirectoryError, ProfileId, ProfilePreferenceError, context::ProfilePreference,
    data_directory,
};

#[derive(Default)]
pub(crate) struct ReadAloud {
    downloads: download::Downloads,
    pub(crate) engine: Arc<Mutex<Option<engine::Engine>>>,
}

pub(crate) fn models_folder() -> Result<PathBuf, DataDirectoryError> {
    Ok(data_directory()?.join("tts").join("models"))
}

fn store() -> Result<ModelStore, DataDirectoryError> {
    Ok(ModelStore::new(models_folder()?))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TtsDevice {
    #[default]
    Automatic,
    Processor,
    GraphicsCard,
}

impl From<TtsDevice> for Accelerator {
    fn from(device: TtsDevice) -> Self {
        match device {
            TtsDevice::Automatic => Self::Automatic,
            TtsDevice::Processor => Self::Processor,
            TtsDevice::GraphicsCard => Self::GraphicsCard,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TtsSettings {
    pub model: Option<ModelId>,
    pub voice: String,
    pub speed: f32,
    pub highlight: bool,
    pub highlight_color: Option<u32>,
    pub follow_text: bool,
    pub advanced: TtsAdvanced,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct TtsAdvanced {
    pub device: TtsDevice,
    pub threads: Option<u32>,
    pub sentence_pause_ms: u16,
    pub paragraph_pause_ms: u16,
    pub lookahead_sentences: u8,
}

impl Default for TtsAdvanced {
    fn default() -> Self {
        Self {
            device: TtsDevice::Automatic,
            threads: None,
            sentence_pause_ms: 120,
            paragraph_pause_ms: 350,
            lookahead_sentences: 2,
        }
    }
}

impl Default for TtsSettings {
    fn default() -> Self {
        Self {
            model: None,
            voice: String::new(),
            speed: 1.0,
            highlight: true,
            highlight_color: None,
            follow_text: true,
            advanced: TtsAdvanced::default(),
        }
    }
}

impl Record for TtsSettings {}

impl ProfilePreference for TtsSettings {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("tts_settings");
}

#[derive(Clone, Debug)]
pub struct TtsModelView {
    pub spec: &'static ModelSpec,
    pub state: InstallState,
    pub fit: Fit,
    pub checks: Vec<RequirementCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsRuntime {
    pub graphics_card: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TtsServiceError {
    #[error(transparent)]
    Preference(#[from] ProfilePreferenceError),
    #[error(transparent)]
    Speech(#[from] TtsError),
    #[error("Read aloud doesn’t work in this version of Akaru")]
    Unavailable,
    #[error("choose a voice model first")]
    NoModel,
    #[error(transparent)]
    Directory(#[from] DataDirectoryError),
    #[error("Read aloud stopped. Try again")]
    Worker(#[from] tokio::task::JoinError),
    #[error("couldn’t start the voice. Try again")]
    ThreadPool(#[from] rayon::ThreadPoolBuildError),
    #[error("this model is in use. Stop Read aloud first")]
    Busy(ModelId),
    #[error("the download was cancelled")]
    Cancelled,
    #[error("the download failed. Check your connection and try again")]
    Network(#[from] FetchError),
    #[error("the download took too long. Try again")]
    Timeout,
    #[error("the download failed. Try again later")]
    Http(u16),
    #[error("model download redirected outside Hugging Face or exceeded the redirect limit")]
    Redirect,
    #[error("unexpected byte range for {file} at {offset}")]
    Range { file: &'static str, offset: u64 },
    #[error("expected {expected} bytes for {file}, received {received}")]
    Length {
        file: &'static str,
        expected: u64,
        received: u64,
    },
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("the model needs {needed} more bytes, only {available} are free")]
    InsufficientSpace { needed: u64, available: u64 },
    #[error("there is no free space left. Free some up and try again")]
    DiskFull(#[source] io::Error),
    #[error("couldn’t open the voice files. Download the model again")]
    File(#[source] io::Error),
    #[error("invalid speech sample rate {0}")]
    SampleRate(u32),
    #[error("speech audio exceeds the WAV size limit")]
    WaveLength,
    #[error("the speech audio path cannot be represented as UTF-8")]
    WavePath,
    #[error(transparent)]
    Player(#[from] PlayerError),
}

impl From<io::Error> for TtsServiceError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull => Self::DiskFull(error),
            _ => Self::File(error),
        }
    }
}

#[derive(Default)]
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl App {
    pub fn tts_settings(&self) -> Result<TtsSettings, TtsServiceError> {
        Ok(self.preference()?)
    }

    pub async fn set_tts_settings(
        &self,
        profile: ProfileId,
        settings: TtsSettings,
    ) -> Result<(), TtsServiceError> {
        Ok(self.set_preference(profile, settings).await?)
    }

    pub async fn tts_hardware(&self) -> HardwareProfile {
        tokio::task::spawn_blocking(|| {
            let disk_free = store()
                .ok()
                .and_then(|store| StatvfsProbe.available_bytes(store.root()).ok())
                .unwrap_or_default();

            HardwareProfile::detect(disk_free)
        })
        .await
        .unwrap_or_default()
    }

    pub fn tts_models(&self, hardware: &HardwareProfile) -> Vec<TtsModelView> {
        let store = store().ok();

        akaru_tts::catalog()
            .iter()
            .map(|spec| {
                let (fit, checks) = akaru_tts::assess(spec, hardware);

                TtsModelView {
                    spec,
                    state: store
                        .as_ref()
                        .map_or(InstallState::Missing, |store| store.state(spec)),
                    fit,
                    checks,
                }
            })
            .collect()
    }

    pub async fn download_tts_model(
        &self,
        id: ModelId,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<(), TtsServiceError> {
        self.tts
            .downloads
            .install(&store()?, akaru_tts::model(id), &progress)
            .await
    }

    pub fn cancel_tts_download(&self, id: ModelId) {
        self.tts.downloads.cancel(id);
    }

    pub fn delete_tts_model(&self, id: ModelId) -> Result<(), TtsServiceError> {
        let _lease = self.tts.downloads.reserve(id)?;
        let mut engine = self
            .tts
            .engine
            .try_lock()
            .ok_or(TtsServiceError::Busy(id))?;

        if engine.as_ref().is_some_and(|loaded| loaded.id() == id) {
            *engine = None;
        }

        Ok(store()?.delete(id)?)
    }

    pub async fn speak(&self, request: SpeechRequest) -> Result<SpeechChunk, TtsServiceError> {
        self.speak_with_progress(request, |_| {}).await
    }

    pub async fn speak_with_progress(
        &self,
        request: SpeechRequest,
        mut prefix: impl FnMut(&SpeechChunk) + Send + 'static,
    ) -> Result<SpeechChunk, TtsServiceError> {
        let guard = CancelOnDrop::default();
        let cancelled = guard.0.clone();

        self.with_engine(move |slot, wanted| {
            if cancelled.load(Ordering::Relaxed) {
                return Err(TtsError::Cancelled.into());
            }
            engine::synthesize(
                slot,
                wanted,
                |synth| synth.synthesize_with_progress(&request, &cancelled, &mut prefix),
                akaru_tts::load_synthesizer,
            )
        })
        .await
    }

    pub async fn prepare_tts(&self) -> Result<TtsRuntime, TtsServiceError> {
        self.with_engine(|slot, wanted| {
            let engine = engine::ready(slot, wanted, akaru_tts::load_synthesizer)?;

            Ok(TtsRuntime {
                graphics_card: engine.graphics_card(),
            })
        })
        .await
    }

    async fn with_engine<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Option<engine::Engine>, engine::Wanted) -> Result<T, TtsServiceError>
        + Send
        + 'static,
    ) -> Result<T, TtsServiceError> {
        let settings = self.tts_settings()?;
        let id = settings.model.ok_or(TtsServiceError::NoModel)?;
        let engine = Arc::clone(&self.tts.engine);
        let store = store()?;

        tokio::task::spawn_blocking(move || {
            let spec = akaru_tts::model(id);
            let mut slot = engine.lock();

            if store.state(spec) != InstallState::Installed {
                return Err(TtsError::NotInstalled(id).into());
            }

            work(
                &mut slot,
                engine::Wanted {
                    spec,
                    directory: store.directory(id),
                    threads: settings.advanced.threads.filter(|count| *count > 0),
                    accelerator: settings.advanced.device.into(),
                },
            )
        })
        .await?
    }
}
