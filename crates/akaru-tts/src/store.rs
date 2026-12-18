use std::path::{Path, PathBuf};

use crate::catalog::{ModelId, ModelSpec};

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

    pub fn state(&self, spec: &ModelSpec) -> InstallState {
        let directory = self.directory(spec.id);
        let total = spec.download_bytes();
        let downloaded: u64 = spec
            .files
            .iter()
            .filter_map(|file| std::fs::metadata(directory.join(file.path)).ok())
            .map(|metadata| metadata.len())
            .sum();

        if spec.files.is_empty() || downloaded == 0 {
            InstallState::Missing
        } else if downloaded >= total && directory.join(".verified").exists() {
            InstallState::Installed
        } else {
            InstallState::Partial { downloaded, total }
        }
    }

    pub fn delete(&self, id: ModelId) -> std::io::Result<()> {
        match std::fs::remove_dir_all(self.directory(id)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}
