use std::{
    env,
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use sha2::{Digest, Sha256};

use crate::ShaderPreset;

struct ShaderAsset {
    path: &'static str,
    bytes: &'static [u8],
}

macro_rules! shader_assets {
    ($($name:ident = $path:literal),+ $(,)?) => {
        $(const $name: ShaderAsset = ShaderAsset {
            path: $path,
            bytes: include_bytes!(concat!("../../../assets/shaders/", $path)),
        };)+

        const ASSETS: &[ShaderAsset] = &[$($name),+];
    };
}

shader_assets! {
    NVSCALER = "nvscaler/NVScaler.glsl",
    C4F16 = "artcnn/ArtCNN_C4F16.glsl",
    C4F16_DN = "artcnn/ArtCNN_C4F16_DN.glsl",
    C4F16_DS = "artcnn/ArtCNN_C4F16_DS.glsl",
    C4F32 = "artcnn/ArtCNN_C4F32.glsl",
    C4F32_DN = "artcnn/ArtCNN_C4F32_DN.glsl",
    C4F32_DS = "artcnn/ArtCNN_C4F32_DS.glsl",
    CLAMP = "anime4k/Anime4K_Clamp_Highlights.glsl",
    RESTORE_M = "anime4k/Anime4K_Restore_CNN_M.glsl",
    RESTORE_VL = "anime4k/Anime4K_Restore_CNN_VL.glsl",
    UPSCALE_M = "anime4k/Anime4K_Upscale_CNN_x2_M.glsl",
    UPSCALE_VL = "anime4k/Anime4K_Upscale_CNN_x2_VL.glsl",
    DOWNSCALE = "anime4k/Anime4K_AutoDownscalePre_x2.glsl",
}

pub struct BuiltinShaderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub skip_on_hdr: bool,
    assets: &'static [ShaderAsset],
}

impl BuiltinShaderPreset {
    const fn new(id: &'static str, name: &'static str, assets: &'static [ShaderAsset]) -> Self {
        Self {
            id,
            name,
            skip_on_hdr: false,
            assets,
        }
    }

    pub fn from_id(id: &str) -> Option<&'static Self> {
        SHADER_PRESETS.iter().find(|preset| preset.id == id)
    }

    pub fn is_off(&self) -> bool {
        self.assets.is_empty()
    }

    pub fn shader_files(&self) -> impl ExactSizeIterator<Item = &'static str> {
        self.assets.iter().map(|asset| asset.path)
    }

    pub fn materialize(&self) -> Result<Option<ShaderPreset>, ShaderCacheError> {
        if self.is_off() {
            return Ok(None);
        }

        let cache = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
            })
            .or_else(|| env::home_dir().map(|path| path.join(".cache")))
            .ok_or(ShaderCacheError::CacheDirectory)?;

        self.materialize_in(&cache.join("satra").join("shaders"))
    }

    pub fn materialize_in(&self, cache: &Path) -> Result<Option<ShaderPreset>, ShaderCacheError> {
        if self.is_off() {
            return Ok(None);
        }

        let directory = cache.join(bundle_hash());
        let shaders = self
            .assets
            .iter()
            .map(|asset| asset.extract(&directory))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Some(ShaderPreset {
            name: self.name.to_owned(),
            shaders,
        }))
    }
}

pub const OFF: BuiltinShaderPreset = BuiltinShaderPreset::new("none", "Off", &[]);

pub static SHADER_PRESETS: &[BuiltinShaderPreset] = &[
    OFF,
    BuiltinShaderPreset {
        skip_on_hdr: true,
        ..BuiltinShaderPreset::new("nvscaler", "NVScaler", &[NVSCALER])
    },
    BuiltinShaderPreset::new("artcnn_c4f16_neutral", "ArtCNN C4F16", &[C4F16]),
    BuiltinShaderPreset::new("artcnn_c4f16_dn", "ArtCNN C4F16 Denoise", &[C4F16_DN]),
    BuiltinShaderPreset::new(
        "artcnn_c4f16_ds",
        "ArtCNN C4F16 Denoise + Sharpen",
        &[C4F16_DS],
    ),
    BuiltinShaderPreset::new("artcnn_c4f32_neutral", "ArtCNN C4F32", &[C4F32]),
    BuiltinShaderPreset::new("artcnn_c4f32_dn", "ArtCNN C4F32 Denoise", &[C4F32_DN]),
    BuiltinShaderPreset::new(
        "artcnn_c4f32_ds",
        "ArtCNN C4F32 Denoise + Sharpen",
        &[C4F32_DS],
    ),
    BuiltinShaderPreset::new("anime4k_fast_modeA", "Anime4K Fast A", &[CLAMP, RESTORE_M]),
    BuiltinShaderPreset::new(
        "anime4k_fast_modeB",
        "Anime4K Fast B",
        &[CLAMP, RESTORE_M, UPSCALE_M, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_fast_modeC",
        "Anime4K Fast C",
        &[CLAMP, UPSCALE_M, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_fast_modeAA",
        "Anime4K Fast A+A",
        &[CLAMP, RESTORE_M, RESTORE_M],
    ),
    BuiltinShaderPreset::new(
        "anime4k_fast_modeBB",
        "Anime4K Fast B+B",
        &[CLAMP, RESTORE_M, RESTORE_M, UPSCALE_M, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_fast_modeCA",
        "Anime4K Fast C+A",
        &[CLAMP, UPSCALE_M, RESTORE_M, DOWNSCALE],
    ),
    BuiltinShaderPreset::new("anime4k_hq_modeA", "Anime4K HQ A", &[CLAMP, RESTORE_VL]),
    BuiltinShaderPreset::new(
        "anime4k_hq_modeB",
        "Anime4K HQ B",
        &[CLAMP, RESTORE_VL, UPSCALE_VL, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_hq_modeC",
        "Anime4K HQ C",
        &[CLAMP, UPSCALE_VL, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_hq_modeAA",
        "Anime4K HQ A+A",
        &[CLAMP, RESTORE_VL, RESTORE_VL],
    ),
    BuiltinShaderPreset::new(
        "anime4k_hq_modeBB",
        "Anime4K HQ B+B",
        &[CLAMP, RESTORE_VL, RESTORE_VL, UPSCALE_VL, DOWNSCALE],
    ),
    BuiltinShaderPreset::new(
        "anime4k_hq_modeCA",
        "Anime4K HQ C+A",
        &[CLAMP, UPSCALE_VL, RESTORE_VL, DOWNSCALE],
    ),
];

fn bundle_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();

    HASH.get_or_init(|| hash_assets(ASSETS))
}

fn hash_assets(assets: &[ShaderAsset]) -> String {
    let mut hash = Sha256::new();

    for asset in assets {
        hash.update(asset.path.as_bytes());
        hash.update([0]);
        hash.update((asset.bytes.len() as u64).to_le_bytes());
        hash.update(asset.bytes);
    }

    let digest = hash.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);

    for byte in digest {
        write!(hex, "{byte:02x}").expect("writing to a string succeeds");
    }

    hex
}

impl ShaderAsset {
    fn extract(&self, directory: &Path) -> Result<PathBuf, ShaderCacheError> {
        let path = directory.join(self.path);
        let parent = path.parent().expect("bundled asset has a parent directory");

        match fs::read(&path) {
            Ok(bytes) if bytes == self.bytes => return Ok(path),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(ShaderCacheError::Read { path, source }),
        }

        fs::create_dir_all(parent).map_err(|source| ShaderCacheError::CreateDirectory {
            path: parent.to_owned(),
            source,
        })?;

        let mut pending = tempfile::NamedTempFile::new_in(parent).map_err(|source| {
            ShaderCacheError::CreateTemp {
                directory: parent.to_owned(),
                source,
            }
        })?;

        pending
            .write_all(self.bytes)
            .and_then(|()| pending.as_file().sync_all())
            .map_err(|source| ShaderCacheError::Write {
                path: pending.path().to_owned(),
                source,
            })?;
        pending
            .persist(&path)
            .map_err(|error| ShaderCacheError::Publish {
                path: path.clone(),
                source: error.error,
            })?;

        Ok(path)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ShaderCacheError {
    #[error("the shader cache directory is unavailable")]
    CacheDirectory,
    #[error("could not create shader directory {path:?}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not create a temporary shader in {directory:?}")]
    CreateTemp {
        directory: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not read cached shader {path:?}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not write shader {path:?}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not publish shader {path:?}")]
    Publish {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, thread};

    use super::{
        ASSETS, BuiltinShaderPreset, OFF, SHADER_PRESETS, ShaderAsset, bundle_hash, hash_assets,
    };

    #[test]
    fn catalog_uses_legacy_ids_and_ordered_chains() {
        let ids = SHADER_PRESETS
            .iter()
            .map(|preset| preset.id)
            .collect::<Vec<_>>();
        let unique = ids.iter().copied().collect::<BTreeSet<_>>();

        assert_eq!(unique.len(), ids.len());
        assert_eq!(
            ids,
            [
                "none",
                "nvscaler",
                "artcnn_c4f16_neutral",
                "artcnn_c4f16_dn",
                "artcnn_c4f16_ds",
                "artcnn_c4f32_neutral",
                "artcnn_c4f32_dn",
                "artcnn_c4f32_ds",
                "anime4k_fast_modeA",
                "anime4k_fast_modeB",
                "anime4k_fast_modeC",
                "anime4k_fast_modeAA",
                "anime4k_fast_modeBB",
                "anime4k_fast_modeCA",
                "anime4k_hq_modeA",
                "anime4k_hq_modeB",
                "anime4k_hq_modeC",
                "anime4k_hq_modeAA",
                "anime4k_hq_modeBB",
                "anime4k_hq_modeCA",
            ]
        );
        assert_eq!(OFF.shader_files().len(), 0);
        assert!(BuiltinShaderPreset::from_id("removed").is_none());

        let chains = [
            vec![0, 1],
            vec![0, 1, 2, 3],
            vec![0, 2, 3],
            vec![0, 1, 1],
            vec![0, 1, 1, 2, 3],
            vec![0, 2, 1, 3],
        ];

        for (start, restore, upscale) in [(8, 8, 10), (14, 9, 11)] {
            let assets = [
                ASSETS[7].path,
                ASSETS[restore].path,
                ASSETS[upscale].path,
                ASSETS[12].path,
            ];

            for (preset, chain) in SHADER_PRESETS[start..start + 6].iter().zip(&chains) {
                assert!(
                    preset
                        .shader_files()
                        .eq(chain.iter().map(|index| assets[*index]))
                );
            }
        }

        for (preset, asset) in SHADER_PRESETS[1..8].iter().zip(ASSETS) {
            assert!(preset.shader_files().eq([asset.path]));
        }
    }

    #[test]
    fn extraction_is_idempotent_and_hash_addressed() {
        let cache = tempfile::tempdir().unwrap();
        let preset = BuiltinShaderPreset::from_id("anime4k_fast_modeAA").unwrap();

        let first = thread::scope(|scope| {
            let other = scope.spawn(|| preset.materialize_in(cache.path()).unwrap().unwrap());
            let first = preset.materialize_in(cache.path()).unwrap().unwrap();

            assert_eq!(first, other.join().unwrap());
            first
        });
        let content = fs::read(&first.shaders[0]).unwrap();
        let before = fs::metadata(&first.shaders[0]).unwrap().modified().unwrap();
        let second = preset.materialize_in(cache.path()).unwrap().unwrap();

        assert_eq!(first, second);
        assert_eq!(first.shaders[1], first.shaders[2]);
        assert_eq!(
            first.shaders[0],
            cache.path().join(bundle_hash()).join(preset.assets[0].path)
        );
        assert_eq!(content, preset.assets[0].bytes);
        assert_eq!(
            fs::metadata(&second.shaders[0])
                .unwrap()
                .modified()
                .unwrap(),
            before
        );
        assert_ne!(
            hash_assets(&[ShaderAsset {
                path: preset.assets[0].path,
                bytes: b"changed"
            }]),
            hash_assets(&preset.assets[..1])
        );

        fs::write(&first.shaders[0], b"partial").unwrap();
        preset.materialize_in(cache.path()).unwrap();

        assert_eq!(fs::read(&first.shaders[0]).unwrap(), content);
    }
}
