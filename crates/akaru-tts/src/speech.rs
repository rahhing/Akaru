use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use crate::catalog::{ModelId, ModelSpec};

#[derive(Clone, Debug, PartialEq)]
pub struct SpeechRequest {
    pub text: String,
    pub voice: String,
    pub speed: f32,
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
}

pub trait Synthesizer: Send + Sync {
    fn model(&self) -> &'static ModelSpec;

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
