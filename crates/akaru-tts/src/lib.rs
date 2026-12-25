mod catalog;
mod delivery;
mod device;
mod hardware;
pub mod kokoro;
pub mod qwen;
mod script;
mod speech;
mod store;
mod tempo;
mod validation;
mod waves;

use std::path::Path;

pub use catalog::{
    ModelFamily, ModelFile, ModelId, ModelSpec, Requirements, Voice, VoiceSpec, catalog, model,
};
pub use device::{
    Cast, DeviceError, DeviceMark, DeviceSpeech, DeviceVoice, DeviceVoices, Grade, Hearing,
    Speaker, TriedVoices, choose, marks_from_android, sound_from_android, stand_ins,
    voice_from_android, voices_once_loaded,
};
pub use hardware::{Fit, Gpu, HardwareProfile, RequirementCheck, RequirementKind, assess};
pub use script::{Correction, Language, Script};
pub use speech::{
    Accelerator, SPEECH_RATE, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming,
};
pub use store::{InstallState, ModelStore};

pub fn load_synthesizer(
    spec: &'static ModelSpec,
    directory: &Path,
    accelerator: Accelerator,
) -> Result<Box<dyn Synthesizer>, TtsError> {
    match spec.family {
        ModelFamily::Kokoro => kokoro::load(spec, directory),
        ModelFamily::Qwen3Tts => qwen::load(spec, directory, accelerator),
        ModelFamily::Device => Err(TtsError::Unavailable(spec.id)),
    }
}
