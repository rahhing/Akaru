use akaru_store::{Record, TableSpec};
use akaru_tts::{
    Fit, HardwareProfile, InstallState, ModelId, ModelSpec, RequirementCheck, SpeechChunk,
    SpeechRequest, TtsError,
};
use serde::{Deserialize, Serialize};

use crate::{App, ProfileId, ProfilePreferenceError};

const TTS_SETTINGS: TableSpec<&str, TtsSettings> = TableSpec::new("tts_settings");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TtsDevice {
    #[default]
    Automatic,
    Processor,
    GraphicsCard,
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

#[derive(Clone, Debug)]
pub struct TtsModelView {
    pub spec: &'static ModelSpec,
    pub state: InstallState,
    pub fit: Fit,
    pub checks: Vec<RequirementCheck>,
}

#[derive(Debug, thiserror::Error)]
pub enum TtsServiceError {
    #[error(transparent)]
    Preference(#[from] ProfilePreferenceError),
    #[error(transparent)]
    Speech(#[from] TtsError),
    #[error("read-aloud models are not available in this build yet")]
    Unavailable,
}

impl App {
    pub fn tts_settings(&self) -> Result<TtsSettings, TtsServiceError> {
        Ok(self.read_profile_preference(&TTS_SETTINGS)?)
    }

    pub async fn set_tts_settings(
        &self,
        profile: ProfileId,
        settings: TtsSettings,
    ) -> Result<(), TtsServiceError> {
        Ok(self
            .write_profile_preference(profile, TTS_SETTINGS, settings)
            .await?)
    }

    pub async fn tts_hardware(&self) -> HardwareProfile {
        HardwareProfile::default()
    }

    pub fn tts_models(&self, hardware: &HardwareProfile) -> Vec<TtsModelView> {
        akaru_tts::catalog()
            .iter()
            .map(|spec| {
                let (fit, checks) = akaru_tts::assess(spec, hardware);

                TtsModelView {
                    spec,
                    state: InstallState::Missing,
                    fit,
                    checks,
                }
            })
            .collect()
    }

    pub async fn download_tts_model(
        &self,
        _id: ModelId,
        _progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<(), TtsServiceError> {
        Err(TtsServiceError::Unavailable)
    }

    pub fn cancel_tts_download(&self, _id: ModelId) {}

    pub fn delete_tts_model(&self, _id: ModelId) -> Result<(), TtsServiceError> {
        Err(TtsServiceError::Unavailable)
    }

    pub async fn speak(&self, _request: SpeechRequest) -> Result<SpeechChunk, TtsServiceError> {
        Err(TtsServiceError::Unavailable)
    }
}
