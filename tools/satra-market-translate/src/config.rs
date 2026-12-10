use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not valid TOML for its schema")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{path} lists no sources")]
    NoSources { path: PathBuf },
}

#[derive(Clone, Debug, Deserialize)]
pub struct SourcesFile {
    pub name: String,
    #[serde(default)]
    pub source: Vec<SourceList>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SourceList {
    pub name: String,
    pub url: String,
}

impl SourcesFile {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let sources: Self = read_toml(path)?;

        if sources.source.is_empty() {
            return Err(ConfigError::NoSources {
                path: path.to_owned(),
            });
        }
        Ok(sources)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Curation {
    #[serde(default)]
    pub block: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Curation {
    pub fn load_all(directory: &Path) -> Result<BTreeMap<String, Self>, ConfigError> {
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeMap::new());
            }
            Err(source) => {
                return Err(ConfigError::Read {
                    path: directory.to_owned(),
                    source,
                });
            }
        };

        let mut curation = BTreeMap::new();

        for entry in entries {
            let path = entry
                .map_err(|source| ConfigError::Read {
                    path: directory.to_owned(),
                    source,
                })?
                .path();

            if path.extension().is_none_or(|extension| extension != "toml") {
                continue;
            }

            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };

            curation.insert(id.to_owned(), read_toml(&path)?);
        }
        Ok(curation)
    }
}

fn read_toml<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, ConfigError> {
    let text = fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })?;
    toml::from_str(&text).map_err(|source| ConfigError::Parse {
        path: path.to_owned(),
        source,
    })
}
