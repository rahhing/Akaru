use std::{error::Error, fs::File, io, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::Refusal;

pub const MAX_RANGE: u32 = 1024 * 1024;
pub const LIBRARY_PAGE_SIZE: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SharedFile {
    pub id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LibraryPage {
    pub name: Option<String>,
    pub files: Vec<SharedFile>,
    pub next: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ByteRange {
    pub offset: u64,
    pub length: u32,
}

impl ByteRange {
    pub(crate) fn validate(self, size: u64) -> Result<u32, Refusal> {
        if self.length == 0 || self.length > MAX_RANGE || self.offset >= size {
            return Err(Refusal::Range);
        }

        Ok(self
            .length
            .min((size - self.offset).min(u64::from(u32::MAX)) as u32))
    }
}

pub type LibraryError = Box<dyn Error + Send + Sync>;

pub trait SharedLibrary: Send + Sync {
    fn list(&self, start: u32) -> Result<LibraryPage, LibraryError>;
    fn open(&self, id: &str) -> Result<Option<File>, LibraryError>;
}

pub fn open_shared_file(root: PathBuf, path: PathBuf) -> io::Result<Option<File>> {
    let root = root.canonicalize()?;
    let path = root.join(path).canonicalize()?;

    if !path.starts_with(&root) || !path.metadata()?.is_file() {
        return Ok(None);
    }

    Ok(Some(File::open(path)?))
}
