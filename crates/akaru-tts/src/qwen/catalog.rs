use crate::{ModelFile, VoiceSpec};

pub(crate) const VOICES: &[VoiceSpec] = &[
    VoiceSpec {
        id: "ryan",
        name: "Ryan",
        language: "English",
        accent: "",
        gender: "Male",
        file: None,
    },
    VoiceSpec {
        id: "aiden",
        name: "Aiden",
        language: "English",
        accent: "American",
        gender: "Male",
        file: None,
    },
    VoiceSpec {
        id: "vivian",
        name: "Vivian",
        language: "Chinese",
        accent: "Mandarin",
        gender: "Female",
        file: None,
    },
    VoiceSpec {
        id: "serena",
        name: "Serena",
        language: "Chinese",
        accent: "Mandarin",
        gender: "Female",
        file: None,
    },
    VoiceSpec {
        id: "uncle_fu",
        name: "Uncle Fu",
        language: "Chinese",
        accent: "Mandarin",
        gender: "Male",
        file: None,
    },
    VoiceSpec {
        id: "dylan",
        name: "Dylan",
        language: "Chinese",
        accent: "Beijing",
        gender: "Male",
        file: None,
    },
    VoiceSpec {
        id: "eric",
        name: "Eric",
        language: "Chinese",
        accent: "Sichuan",
        gender: "Male",
        file: None,
    },
    VoiceSpec {
        id: "ono_anna",
        name: "Ono Anna",
        language: "Japanese",
        accent: "",
        gender: "Female",
        file: None,
    },
    VoiceSpec {
        id: "sohee",
        name: "Sohee",
        language: "Korean",
        accent: "",
        gender: "Female",
        file: None,
    },
];

const GENERATION_CONFIG: ModelFile = ModelFile {
    path: "generation_config.json",
    bytes: 245,
    sha256: "f1b90b4513f3b34c62851049e2492d7b4c5940daf1276f89c82b8ef04127f3aa",
};
const SPEECH_TOKENIZER_CONFIG: ModelFile = ModelFile {
    path: "speech_tokenizer/config.json",
    bytes: 2_336,
    sha256: "ee65bb901c876664ab8707c487157aa1a6ee57c65969b28fb5ec9dc211e68167",
};
const TOKENIZER_CONFIG: ModelFile = ModelFile {
    path: "tokenizer_config.json",
    bytes: 7_344,
    sha256: "dc3c31c3bdaedd5016382bb3cbe07323026775ad51f5a4fb564505992ae4a670",
};
const MERGES: ModelFile = ModelFile {
    path: "merges.txt",
    bytes: 1_671_839,
    sha256: "599bab54075088774b1733fde865d5bd747cbcc7a547c5bc12610e874e26f5e3",
};
const VOCAB: ModelFile = ModelFile {
    path: "vocab.json",
    bytes: 2_776_833,
    sha256: "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910",
};
const SPEECH_TOKENIZER_MODEL: ModelFile = ModelFile {
    path: "speech_tokenizer/model.safetensors",
    bytes: 682_293_092,
    sha256: "836b7b357f5ea43e889936a3709af68dfe3751881acefe4ecf0dbd30ba571258",
};

pub(crate) const SMALL: &[ModelFile] = &[
    ModelFile {
        path: "config.json",
        bytes: 4_908,
        sha256: "81aca2b6fac304944d8acf345272d8a9a727d5fc2e2e66b222ab4729340c7455",
    },
    GENERATION_CONFIG,
    MERGES,
    ModelFile {
        path: "model.safetensors",
        bytes: 1_811_626_576,
        sha256: "bc3c7e785eb961179c25450d1acff03f839e0002f2f3a5aeb67b5735c0fa2adb",
    },
    SPEECH_TOKENIZER_CONFIG,
    SPEECH_TOKENIZER_MODEL,
    TOKENIZER_CONFIG,
    VOCAB,
];

pub(crate) const LARGE: &[ModelFile] = &[
    ModelFile {
        path: "config.json",
        bytes: 4_908,
        sha256: "17a07f527a1c25ea30b4e023a184482a23d3e279d697b1dc81b1bde498d29cf9",
    },
    GENERATION_CONFIG,
    MERGES,
    ModelFile {
        path: "model.safetensors",
        bytes: 3_833_402_552,
        sha256: "38b1d5971bdbd982b561cccec982669a53b0537c3cf5e9bd4778ed07bb2f5137",
    },
    SPEECH_TOKENIZER_CONFIG,
    SPEECH_TOKENIZER_MODEL,
    TOKENIZER_CONFIG,
    VOCAB,
];

pub(crate) const fn bytes(files: &[ModelFile]) -> u64 {
    let mut total = 0;
    let mut index = 0;

    while index < files.len() {
        total += files[index].bytes;
        index += 1;
    }
    total
}
