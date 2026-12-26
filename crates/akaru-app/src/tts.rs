mod download;
mod engine;
mod haste;
mod host;
mod playback;
mod pronunciation;

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use akaru_downloads::{DiskSpaceProbe, StatvfsProbe, StorageError};
use akaru_link::EndpointId;
use akaru_net::FetchError;
use akaru_player::PlayerError;
use akaru_store::{Record, RecordError, TableSpec};
use akaru_tts::{
    Accelerator, Cast, DeviceError, DeviceVoices, Fit, HardwareProfile, InstallState, Language,
    ModelFamily, ModelId, ModelSpec, ModelStore, RequirementCheck, Speaker, SpeechChunk,
    SpeechRequest, TriedVoices, TtsError, Voice,
};
#[cfg(feature = "stand-in")]
pub(crate) use engine::Engine;
pub use host::TtsHost;
pub(crate) use host::offer;
use parking_lot::Mutex;
pub use playback::{SpeechPlayback, SpeechStream, SpeechWav};
pub use pronunciation::TtsPronunciations;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{
    App, DataDirectoryError, ProfileId, ProfilePreferenceError, context::ProfilePreference,
    data_directory, link::LinkAppError,
};

#[derive(Default)]
pub(crate) struct ReadAloud {
    downloads: download::Downloads,
    pub(crate) engine: Arc<Mutex<Option<engine::Engine>>>,
    device: OnceLock<Arc<dyn DeviceVoices>>,
    tried: Arc<TriedVoices>,
    own: watch::Sender<usize>,
    own_model: Mutex<Option<(ModelId, Instant)>>,
    used: Mutex<Option<Instant>>,
    asked: Mutex<Option<Instant>>,
    is_watched: AtomicBool,
    trouble: Mutex<Option<host::Trouble>>,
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
    pub host: Option<EndpointId>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct TtsSettingsV1 {
    model: Option<ModelId>,
    voice: String,
    speed: f32,
    highlight: bool,
    highlight_color: Option<u32>,
    follow_text: bool,
    advanced: TtsAdvanced,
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
            host: None,
        }
    }
}

impl Record for TtsSettings {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        if version != 1 {
            return Err(RecordError::UnsupportedVersion {
                found: version,
                current: Self::VERSION,
            });
        }

        let old = RecordError::decode::<TtsSettingsV1>(payload)?;

        Ok(Self {
            model: old.model,
            voice: old.voice,
            speed: old.speed,
            highlight: old.highlight,
            highlight_color: old.highlight_color,
            follow_text: old.follow_text,
            advanced: old.advanced,
            host: None,
        })
    }
}

impl ProfilePreference for TtsSettings {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("tts_settings");
}

#[derive(Clone, Debug)]
pub struct TtsModelView {
    pub spec: &'static ModelSpec,
    pub state: InstallState,
    pub fit: Fit,
    pub checks: Vec<RequirementCheck>,
    pub voices: Vec<Voice>,
    pub familiar: usize,
    pub trouble: Option<DeviceError>,
    pub more_voices: &'static str,
    pub host: Option<TtsHost>,
}

impl TtsModelView {
    pub fn downloadable(
        spec: &'static ModelSpec,
        state: InstallState,
        hardware: &HardwareProfile,
    ) -> Self {
        let (fit, checks) = akaru_tts::assess(spec, hardware);

        Self {
            spec,
            state,
            fit,
            checks,
            voices: spec.voices.iter().map(Voice::from).collect(),
            familiar: spec.voices.len(),
            trouble: None,
            more_voices: "",
            host: None,
        }
    }

    pub fn of_device(device: &dyn DeviceVoices, language: Option<&str>) -> Self {
        let languages = language
            .into_iter()
            .chain([Language::English.code()])
            .map(str::to_owned)
            .chain(device.languages())
            .collect::<Vec<_>>();
        let (cast, trouble) = match device.voices() {
            Ok(voices) => (Cast::of(voices, &languages), None),
            Err(trouble) => (Cast::default(), Some(trouble)),
        };

        Self {
            spec: akaru_tts::model(ModelId::Device),
            state: if cast.voices.is_empty() {
                InstallState::Missing
            } else {
                InstallState::Installed
            },
            fit: Fit::Comfortable,
            checks: Vec::new(),
            familiar: cast.familiar,
            voices: cast.voices,
            trouble,
            more_voices: device.more_voices(),
            host: None,
        }
    }

    pub fn is_of_device(&self) -> bool {
        self.spec.family == ModelFamily::Device
    }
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
    #[error(transparent)]
    Host(#[from] LinkAppError),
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

    pub fn offer_device_voices(&self, voices: Arc<dyn DeviceVoices>) {
        let _offered_before = self.tts.device.set(voices);
    }

    pub fn tried_device_voices(&self) -> Arc<TriedVoices> {
        Arc::clone(&self.tts.tried)
    }

    pub async fn tts_models(
        &self,
        hardware: &HardwareProfile,
        language: Option<String>,
    ) -> Vec<TtsModelView> {
        let store = store().ok();
        let state = |spec| {
            store
                .as_ref()
                .map_or(InstallState::Missing, |store| store.state(spec))
        };
        let downloadable = |spec| TtsModelView::downloadable(spec, state(spec), hardware);

        let host = self.chosen_host();

        let Some(device) = self.tts.device.get().cloned() else {
            return akaru_tts::catalog()
                .iter()
                .map(downloadable)
                .chain(host)
                .collect();
        };

        tokio::task::spawn_blocking(move || {
            TtsModelView::of_device(device.as_ref(), language.as_deref())
        })
        .await
        .into_iter()
        .chain([downloadable(akaru_tts::model(ModelId::Kokoro82m))])
        .chain(host)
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
        prefix: impl FnMut(&SpeechChunk) + Send + 'static,
    ) -> Result<SpeechChunk, TtsServiceError> {
        let settings = self.tts_settings()?;

        match settings.host {
            Some(host) => {
                self.speak_through_the_host(host, settings, request, prefix)
                    .await
            }

            None => {
                let model = settings.model.ok_or(TtsServiceError::NoModel)?;

                self.speak_here(model, settings.advanced, request, prefix)
                    .await
            }
        }
    }

    async fn speak_here(
        &self,
        model: ModelId,
        advanced: TtsAdvanced,
        request: SpeechRequest,
        mut prefix: impl FnMut(&SpeechChunk) + Send + 'static,
    ) -> Result<SpeechChunk, TtsServiceError> {
        let guard = CancelOnDrop::default();
        let cancelled = guard.0.clone();
        let _turn = self.tts.takes_the_first_turn(model);

        self.tts
            .with_engine(model, &advanced, move |slot, wanted, load| {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(TtsError::Cancelled.into());
                }
                engine::synthesize(
                    slot,
                    engine::Wanted {
                        haste: haste::Haste::of(request.unhurried),
                        ..wanted
                    },
                    |synth| synth.synthesize_with_progress(&request, &cancelled, &mut prefix),
                    load,
                )
            })
            .await
    }

    pub async fn prepare_tts(&self) -> Result<TtsRuntime, TtsServiceError> {
        let settings = self.tts_settings()?;

        if let Some(host) = settings.host {
            self.prepare_the_host(host, &settings).await;

            return Ok(TtsRuntime {
                graphics_card: None,
            });
        }

        let model = settings.model.ok_or(TtsServiceError::NoModel)?;
        let _turn = self.tts.takes_the_first_turn(model);

        self.tts
            .with_engine(model, &settings.advanced, |slot, wanted, load| {
                let engine = engine::ready(slot, wanted, load)?;

                Ok(TtsRuntime {
                    graphics_card: engine.graphics_card(),
                })
            })
            .await
    }

    pub async fn rest_tts(&self) -> Result<(), TtsServiceError> {
        let engine = self.tts.engine.clone();
        let device = self.tts.device.get().cloned();

        Ok(tokio::task::spawn_blocking(move || {
            *engine.lock() = None;

            if let Some(device) = device {
                device.rest();
            }
        })
        .await?)
    }
}

impl ReadAloud {
    async fn with_engine<T: Send + 'static>(
        &self,
        id: ModelId,
        advanced: &TtsAdvanced,
        work: impl FnOnce(
            &mut Option<engine::Engine>,
            engine::Wanted,
            &engine::Load<'_>,
        ) -> Result<T, TtsServiceError>
        + Send
        + 'static,
    ) -> Result<T, TtsServiceError> {
        let threads = advanced.threads;
        let accelerator = advanced.device.into();
        let engine = Arc::clone(&self.engine);
        let store = store()?;
        let device = self.device.get().cloned();
        let tried = Arc::clone(&self.tried);

        *self.used.lock() = Some(Instant::now());

        tokio::task::spawn_blocking(move || {
            let spec = akaru_tts::model(id);
            let mut slot = engine.lock();
            let by_device = spec.family == ModelFamily::Device;

            if !by_device && store.state(spec) != InstallState::Installed {
                return Err(TtsError::NotInstalled(id).into());
            }

            work(
                &mut slot,
                engine::Wanted {
                    spec,
                    directory: store.directory(id),
                    threads: threads.filter(|count| *count > 0 && !by_device),
                    accelerator: if by_device {
                        Accelerator::Automatic
                    } else {
                        accelerator
                    },
                    haste: haste::Haste::SomebodyWaits,
                },
                &|spec: &'static ModelSpec, directory: &Path, accelerator| match &device {
                    Some(device) if spec.family == ModelFamily::Device => {
                        Ok(Box::new(Speaker::new(device.clone(), tried.clone())?))
                    }

                    _ => akaru_tts::load_synthesizer(spec, directory, accelerator),
                },
            )
        })
        .await?
    }
}

#[cfg(test)]
mod tests {
    use akaru_store::Record;
    use akaru_tts::ModelId;

    use super::{TtsAdvanced, TtsSettings, TtsSettingsV1};

    #[test]
    fn listening_settings_from_before_akaru_host_are_kept() {
        let old = TtsSettingsV1 {
            model: Some(ModelId::Kokoro82m),
            voice: "af_heart".to_owned(),
            speed: 1.3,
            highlight: false,
            highlight_color: Some(0x00ff_aa00),
            follow_text: false,
            advanced: TtsAdvanced {
                threads: Some(4),
                ..TtsAdvanced::default()
            },
        };
        let settings = TtsSettings::upgrade(1, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(settings.model, old.model);
        assert_eq!(settings.voice, old.voice);
        assert_eq!(settings.speed, old.speed);
        assert_eq!(settings.highlight_color, old.highlight_color);
        assert_eq!(settings.advanced, old.advanced);
        assert!(!settings.highlight && !settings.follow_text);
        assert_eq!(settings.host, None);
        assert!(TtsSettings::upgrade(3, &[]).is_err());
    }
}
