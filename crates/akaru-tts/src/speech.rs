use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    Correction,
    catalog::{ModelId, ModelSpec},
};

pub const SPEECH_RATE: u32 = 24_000;
pub(crate) const SILENT_LINE: Duration = Duration::from_millis(450);

#[derive(Clone, Debug, PartialEq)]
pub struct SpeechRequest {
    pub text: String,
    pub voice: String,
    pub speed: f32,
    pub stand_ins: Arc<[String]>,
    pub corrections: Arc<[Correction]>,
    pub early: bool,
    pub unhurried: bool,
}

impl SpeechRequest {
    pub fn new(text: impl Into<String>, voice: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            voice: voice.into(),
            speed: 1.0,
            stand_ins: Arc::default(),
            corrections: Arc::default(),
            early: false,
            unhurried: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accelerator {
    #[default]
    Automatic,
    Processor,
    GraphicsCard,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordTiming {
    pub text: Range<usize>,
    pub start: Duration,
    pub end: Duration,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeechChunk {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub words: Vec<WordTiming>,
}

#[derive(Debug, thiserror::Error)]
pub enum TtsError {
    #[error("speech synthesis cancelled")]
    Cancelled,
    #[error("{0:?} has no synthesis engine in this build")]
    Unavailable(ModelId),
    #[error("{0:?} is not installed")]
    NotInstalled(ModelId),
    #[error("{model:?} has no voice named {voice}")]
    UnknownVoice { model: ModelId, voice: String },
    #[error("{file} failed its checksum")]
    Checksum { file: String },
    #[error("model files could not be read")]
    Io(#[from] std::io::Error),
    #[error("Kokoro could not speak")]
    Kokoro(#[from] crate::kokoro::Error),
    #[error("Qwen3-TTS could not speak")]
    Qwen(#[from] crate::qwen::Error),
    #[error("the voices of this device could not speak")]
    Device(#[from] crate::device::DeviceError),
}

impl TtsError {
    pub fn lost_graphics_card(&self) -> bool {
        matches!(self, Self::Qwen(crate::qwen::Error::Gpu(_)))
    }

    #[doc(hidden)]
    pub fn graphics_card_lost() -> Self {
        Self::Qwen(crate::qwen::Error::Gpu(crate::qwen::GpuError::Lost))
    }
}

impl SpeechChunk {
    pub(crate) fn silence(sample_rate: u32, duration: Duration) -> Self {
        Self {
            samples: vec![0.0; (duration.as_secs_f64() * f64::from(sample_rate)) as usize],
            sample_rate,
            words: Vec::new(),
        }
    }
}

pub trait Synthesizer: Send + Sync {
    fn model(&self) -> &'static ModelSpec;

    fn graphics_card(&self) -> Option<&str> {
        None
    }

    fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError>;

    fn synthesize_with_progress(
        &self,
        request: &SpeechRequest,
        cancelled: &AtomicBool,
        _prefix: &mut dyn FnMut(&SpeechChunk),
    ) -> Result<SpeechChunk, TtsError> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(TtsError::Cancelled);
        }
        self.synthesize(request)
    }
}
