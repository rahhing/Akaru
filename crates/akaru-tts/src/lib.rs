mod catalog;
mod delivery;
mod hardware;
pub mod kokoro;
pub mod qwen;
mod script;
mod speech;
mod store;
mod validation;
mod waves;

use std::path::Path;

pub use catalog::{
    ModelFamily, ModelFile, ModelId, ModelSpec, Requirements, VoiceSpec, catalog, model,
};
pub use hardware::{Fit, Gpu, HardwareProfile, RequirementCheck, RequirementKind, assess};
pub use script::{Correction, Language, Script};
pub use speech::{Accelerator, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming};
pub use store::{InstallState, ModelStore};

pub fn load_synthesizer(
    spec: &'static ModelSpec,
    directory: &Path,
    accelerator: Accelerator,
) -> Result<Box<dyn Synthesizer>, TtsError> {
    match spec.family {
        ModelFamily::Kokoro => kokoro::load(spec, directory),
        ModelFamily::Qwen3Tts => qwen::load(spec, directory, accelerator),
    }
}
