use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::catalog::{ModelFile, ModelId, ModelSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallState {
    Missing,
    Partial { downloaded: u64, total: u64 },
    Installed,
}

#[derive(Clone, Debug)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn directory(&self, id: ModelId) -> PathBuf {
        self.root.join(id.slug())
    }

    pub fn partial(&self, id: ModelId, file: &ModelFile) -> PathBuf {
        self.directory(id).join(format!("{}.part", file.path))
    }

    pub fn state(&self, spec: &ModelSpec) -> InstallState {
        let directory = self.directory(spec.id);
        let mut downloaded = 0;
        let mut complete = true;

        for file in spec.files {
            if size(directory.join(file.path)) == Some(file.bytes) {
                downloaded += file.bytes;
            } else {
                complete = false;
                downloaded += size(self.partial(spec.id, file))
                    .filter(|bytes| *bytes <= file.bytes)
                    .unwrap_or_default();
            }
        }

        if downloaded == 0 {
            InstallState::Missing
        } else if complete
            && fs::read_to_string(directory.join(".verified"))
                .is_ok_and(|revision| revision == spec.revision)
        {
            InstallState::Installed
        } else {
            InstallState::Partial {
                downloaded,
                total: spec.download_bytes(),
            }
        }
    }

    pub fn delete(&self, id: ModelId) -> io::Result<()> {
        match fs::remove_dir_all(self.directory(id)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

fn size(path: PathBuf) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use crate::{InstallState, ModelFile, ModelStore, catalog};

    #[test]
    fn only_a_complete_set_with_the_current_revision_is_installed() {
        let root = tempdir().unwrap();
        let store = ModelStore::new(root.path());
        let mut spec = catalog()[0];

        let directory = store.directory(spec.id);

        spec.revision = "current";
        spec.files = &[
            ModelFile {
                path: "model",
                bytes: 3,
                sha256: "",
            },
            ModelFile {
                path: "voice",
                bytes: 2,
                sha256: "",
            },
        ];

        assert_eq!(store.state(&spec), InstallState::Missing);

        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("model"), b"abc").unwrap();
        fs::write(directory.join("voice.part"), b"d").unwrap();
        fs::write(directory.join(".verified"), "current").unwrap();

        assert_eq!(
            store.state(&spec),
            InstallState::Partial {
                downloaded: 4,
                total: 5
            }
        );

        fs::write(directory.join("voice"), b"de").unwrap();

        assert_eq!(store.state(&spec), InstallState::Installed);

        spec.revision = "next";

        assert_eq!(
            store.state(&spec),
            InstallState::Partial {
                downloaded: 5,
                total: 5
            }
        );

        store.delete(spec.id).unwrap();
        store.delete(spec.id).unwrap();

        assert_eq!(store.state(&spec), InstallState::Missing);
        assert!(!directory.exists());
    }
}
