mod catalog;
mod hardware;
pub mod kokoro;
mod speech;
mod store;
mod validation;

use std::path::Path;

pub use catalog::{
    ModelFamily, ModelFile, ModelId, ModelSpec, Requirements, VoiceSpec, catalog, model,
};
pub use hardware::{Fit, Gpu, HardwareProfile, RequirementCheck, RequirementKind, assess};
pub use speech::{SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming};
pub use store::{InstallState, ModelStore};

mod kokoro {
    pub(super) use super::unavailable as load;
}

mod qwen {
    pub(super) use super::unavailable as load;
}

fn unavailable(spec: &'static ModelSpec, _: &Path) -> Result<Box<dyn Synthesizer>, TtsError> {
    Err(TtsError::Unavailable(spec.id))
}

pub fn load_synthesizer(
    spec: &'static ModelSpec,
    directory: &Path,
) -> Result<Box<dyn Synthesizer>, TtsError> {
    match spec.family {
        ModelFamily::Kokoro => kokoro::load(spec, directory),
        ModelFamily::Qwen3Tts => qwen::load(spec, directory),
    }
}
