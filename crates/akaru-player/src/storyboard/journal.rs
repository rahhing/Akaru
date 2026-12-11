use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

const MAGIC: &[u8; 8] = b"AKARUSB1";
const HEADER: usize = 12;
const LARGEST_FRAME: usize = 4 * 1024 * 1024;
pub(super) const EXTENSION: &str = "storyboard";
pub(super) const INDEX_MARK: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub target_ms: u32,
    pub at_ms: u32,
    pub jpeg: Option<Arc<[u8]>>,
}

impl Record {
    fn encode(&self) -> Vec<u8> {
        let jpeg = self.jpeg.as_deref().unwrap_or_default();
        let mut bytes = Vec::with_capacity(HEADER + jpeg.len());

        bytes.extend_from_slice(&self.target_ms.to_le_bytes());
        bytes.extend_from_slice(&self.at_ms.to_le_bytes());
        bytes.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        bytes.extend_from_slice(jpeg);
        bytes
    }
}

pub(super) fn word(bytes: &[u8], offset: usize) -> u32 {
    let mut word = [0; 4];

    word.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(word)
}

fn parse(bytes: &[u8]) -> (Vec<Record>, usize) {
    let mut records = Vec::new();
    let mut offset = MAGIC.len();

    while bytes.len() - offset >= HEADER {
        let length = word(bytes, offset + 8) as usize;
        let body = offset + HEADER;

        if length > LARGEST_FRAME || bytes.len() - body < length {
            break;
        }

        records.push(Record {
            target_ms: word(bytes, offset),
            at_ms: word(bytes, offset + 4),
            jpeg: (length > 0).then(|| Arc::from(&bytes[body..body + length])),
        });
        offset = body + length;
    }

    (records, offset)
}

pub(super) struct Journal {
    file: File,
}

impl Journal {
    pub(super) fn open(path: &Path) -> io::Result<(Self, Vec<Record>)> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }

        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)?;
        let mut bytes = Vec::new();

        file.read_to_end(&mut bytes)?;

        let records = if bytes.starts_with(MAGIC) {
            let (records, valid) = parse(&bytes);

            if valid < bytes.len() {
                file.set_len(valid as u64)?;
            }
            records
        } else {
            file.set_len(0)?;
            file.write_all(MAGIC)?;
            Vec::new()
        };

        file.set_modified(SystemTime::now())?;

        Ok((Self { file }, records))
    }

    pub(super) fn append(&mut self, record: &Record) -> io::Result<()> {
        self.file.write_all(&record.encode())
    }
}

pub(super) fn evict(directory: &Path, budget: u64, keep: &Path) -> io::Result<()> {
    let mut journals: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == EXTENSION)
        })
        .filter_map(|path| {
            let metadata = fs::metadata(&path).ok()?;

            Some((metadata.modified().ok()?, metadata.len(), path))
        })
        .collect();

    let mut total: u64 = journals.iter().map(|(_, length, _)| length).sum();

    journals.sort();

    for (_, length, path) in journals {
        if total <= budget {
            break;
        }
        if path != keep && fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(length);
        }
    }

    Ok(())
}
