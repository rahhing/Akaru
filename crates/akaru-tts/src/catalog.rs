use serde::{Deserialize, Serialize};

use crate::{device, kokoro, qwen::catalog as qwen};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum ModelId {
    Kokoro82m,
    Qwen3Tts06b,
    Qwen3Tts17b,
    Device,
}

impl ModelId {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Kokoro82m => "kokoro-82m",
            Self::Qwen3Tts06b => "qwen3-tts-0.6b",
            Self::Qwen3Tts17b => "qwen3-tts-1.7b",
            Self::Device => "device",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFamily {
    Kokoro,
    Qwen3Tts,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    pub path: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

enum ModelFileUrl {
    HuggingFace,
    Misaki,
}

impl ModelFile {
    fn source(&self) -> ModelFileUrl {
        if kokoro::DICTIONARIES.contains(self) {
            ModelFileUrl::Misaki
        } else {
            ModelFileUrl::HuggingFace
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Requirements {
    pub memory_minimum: u64,
    pub memory_recommended: u64,
    pub threads_minimum: u32,
    pub threads_recommended: u32,
    pub gpu_memory_recommended: Option<u64>,
    pub disk: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub accent: &'static str,
    pub gender: &'static str,
    pub file: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub language: String,
    pub accent: String,
    pub gender: String,
    pub tag: String,
}

impl From<&VoiceSpec> for Voice {
    fn from(spec: &VoiceSpec) -> Self {
        Self {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            language: spec.language.to_owned(),
            accent: spec.accent.to_owned(),
            gender: spec.gender.to_owned(),
            tag: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelSpec {
    pub id: ModelId,
    pub family: ModelFamily,
    pub name: &'static str,
    pub summary: &'static str,
    pub parameters: u64,
    pub license: &'static str,
    pub repository: &'static str,
    pub revision: &'static str,
    pub files: &'static [ModelFile],
    pub voices: &'static [VoiceSpec],
    pub requirements: Requirements,
}

impl ModelSpec {
    pub fn download_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    pub fn file_url(&self, file: &ModelFile) -> String {
        match file.source() {
            ModelFileUrl::HuggingFace => format!(
                "https://huggingface.co/{}/resolve/{}/{}",
                self.repository, self.revision, file.path
            ),
            ModelFileUrl::Misaki => format!(
                "https://raw.githubusercontent.com/hexgrad/misaki/{}/{}",
                kokoro::MISAKI_REVISION,
                file.path
            ),
        }
    }

    pub fn voice(&self, id: &str) -> Option<&'static VoiceSpec> {
        self.voices.iter().find(|voice| voice.id == id)
    }
}

const GIB: u64 = 1024 * 1024 * 1024;

static CATALOG: [ModelSpec; 3] = [
    ModelSpec {
        id: ModelId::Kokoro82m,
        family: ModelFamily::Kokoro,
        name: "Kokoro 82M",
        summary: "A small download that needs little memory. It reads names and numbers just as reliably, in a steady voice with less life in it.",
        parameters: 82_000_000,
        license: "Apache-2.0",
        repository: "hexgrad/Kokoro-82M",
        revision: "f3ff3571791e39611d31c381e3a41a3af07b4987",
        files: kokoro::FILES,
        voices: kokoro::VOICES,
        requirements: Requirements {
            memory_minimum: 2 * GIB,
            memory_recommended: 4 * GIB,
            threads_minimum: 2,
            threads_recommended: 4,
            gpu_memory_recommended: None,
            disk: GIB / 2,
        },
    },
    ModelSpec {
        id: ModelId::Qwen3Tts06b,
        family: ModelFamily::Qwen3Tts,
        name: "Qwen3-TTS 0.6B",
        summary: "The best choice for novels: a calm, natural voice. Fast with a graphics card or a recent processor, slower on an old computer.",
        parameters: 600_000_000,
        license: "Apache-2.0",
        repository: "Qwen/Qwen3-TTS-12Hz-0.6B-CustomVoice",
        revision: "85e237c12c027371202489a0ec509ded67b5e4b5",
        files: qwen::SMALL,
        voices: qwen::VOICES,
        requirements: Requirements {
            memory_minimum: 6 * GIB,
            memory_recommended: 8 * GIB,
            threads_minimum: 1,
            threads_recommended: 8,
            gpu_memory_recommended: Some(4 * GIB),
            disk: qwen::bytes(qwen::SMALL),
        },
    },
    ModelSpec {
        id: ModelId::Qwen3Tts17b,
        family: ModelFamily::Qwen3Tts,
        name: "Qwen3-TTS 1.7B",
        summary: "The same nine voices from a larger model. It runs on the processor only and needs much more work for each sentence.",
        parameters: 1_700_000_000,
        license: "Apache-2.0",
        repository: "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice",
        revision: "0c0e3051f131929182e2c023b9537f8b1c68adfe",
        files: qwen::LARGE,
        voices: qwen::VOICES,
        requirements: Requirements {
            memory_minimum: 10 * GIB,
            memory_recommended: 16 * GIB,
            threads_minimum: 1,
            threads_recommended: 8,
            gpu_memory_recommended: Some(8 * GIB),
            disk: qwen::bytes(qwen::LARGE),
        },
    },
];

pub fn catalog() -> &'static [ModelSpec] {
    &CATALOG
}

pub fn model(id: ModelId) -> &'static ModelSpec {
    if id == ModelId::Device {
        return &device::SPEC;
    }

    CATALOG
        .iter()
        .find(|spec| spec.id == id)
        .unwrap_or(&CATALOG[0])
}
