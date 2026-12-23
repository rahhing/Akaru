use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use candle_core::{Device, Tensor};
use parking_lot::Mutex;
use serde::Deserialize;

use super::Error;

#[derive(Deserialize)]
struct Entry {
    dtype: String,
    shape: Vec<usize>,
    data_offsets: (u64, u64),
}

pub(super) struct Checkpoint {
    file: Mutex<File>,
    data: u64,
    entries: HashMap<String, Entry>,
}

impl Checkpoint {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut file = File::open(path)?;
        let mut length = [0; 8];

        file.read_exact(&mut length)?;

        let length = u64::from_le_bytes(length);

        if length > file.metadata()?.len() {
            return Err(Error::CheckpointHeader);
        }

        let mut header = vec![0; length as usize];

        file.read_exact(&mut header)?;

        let mut fields: HashMap<String, serde_json::Value> =
            serde_json::from_slice(&header).map_err(|_| Error::CheckpointHeader)?;

        fields.remove("__metadata__");

        let entries = fields
            .into_iter()
            .map(|(name, value)| {
                serde_json::from_value(value)
                    .map(|entry| (name, entry))
                    .map_err(|_| Error::CheckpointHeader)
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            file: Mutex::new(file),
            data: 8 + length,
            entries,
        })
    }

    fn entry(&self, name: &str, dtype: &str, shape: &[usize]) -> Result<&Entry, Error> {
        self.entries
            .get(name)
            .filter(|entry| entry.dtype == dtype && entry.shape == shape)
            .ok_or_else(|| Error::Parameter(name.to_owned()))
    }

    fn read(&self, offset: u64, bytes: &mut [u8]) -> Result<(), Error> {
        let mut file = self.file.lock();

        file.seek(SeekFrom::Start(self.data + offset))?;
        file.read_exact(bytes)?;
        Ok(())
    }

    pub fn half(&self, name: &str, shape: &[usize]) -> Result<Vec<u8>, Error> {
        let entry = self.entry(name, "BF16", shape)?;
        let mut bytes = vec![0; (entry.data_offsets.1 - entry.data_offsets.0) as usize];

        self.read(entry.data_offsets.0, &mut bytes)?;
        Ok(bytes)
    }

    pub fn values(&self, name: &str, shape: &[usize]) -> Result<Vec<f32>, Error> {
        let Ok(entry) = self.entry(name, "F32", shape) else {
            return Ok(widen(&self.half(name, shape)?));
        };
        let mut bytes = vec![0; (entry.data_offsets.1 - entry.data_offsets.0) as usize];

        self.read(entry.data_offsets.0, &mut bytes)?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|value| f32::from_le_bytes(*value))
            .collect())
    }

    pub fn row(&self, name: &str, shape: &[usize; 2], row: usize) -> Result<Vec<f32>, Error> {
        let entry = self.entry(name, "BF16", shape)?;
        let width = shape[1] * 2;

        if row >= shape[0] {
            return Err(Error::Parameter(name.to_owned()));
        }

        let mut bytes = vec![0; width];

        self.read(entry.data_offsets.0 + (row * width) as u64, &mut bytes)?;
        Ok(widen(&bytes))
    }

    pub fn tensor(&self, name: &str, shape: &[usize]) -> Result<Tensor, Error> {
        Ok(Tensor::from_vec(
            self.values(name, shape)?,
            shape,
            &Device::Cpu,
        )?)
    }
}

pub(super) fn widen(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from_bits(u32::from(u16::from_le_bytes(*pair)) << 16))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use tempfile::tempdir;

    use super::Checkpoint;
    use crate::qwen::Error;

    fn fixture(root: &std::path::Path) -> PathBuf {
        let header = br#"{"__metadata__":{"format":"pt"},"table":{"dtype":"BF16","shape":[2,2],"data_offsets":[2,10]}}"#;
        let path = root.join("model.safetensors");
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();

        bytes.extend_from_slice(header);
        bytes.extend_from_slice(&[9, 9]);
        for value in [1.0f32, -2.0, 0.5, 4.0] {
            bytes.extend_from_slice(&((value.to_bits() >> 16) as u16).to_le_bytes());
        }
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn single_rows_come_from_the_file_without_loading_the_table() {
        let root = tempdir().unwrap();

        let checkpoint = Checkpoint::open(&fixture(root.path())).unwrap();

        assert_eq!(checkpoint.row("table", &[2, 2], 1).unwrap(), [0.5, 4.0]);
        assert_eq!(
            checkpoint.values("table", &[2, 2]).unwrap(),
            [1.0, -2.0, 0.5, 4.0]
        );
    }

    #[test]
    fn unknown_names_wrong_shapes_and_rows_name_the_parameter() {
        let root = tempdir().unwrap();

        let checkpoint = Checkpoint::open(&fixture(root.path())).unwrap();

        assert!(matches!(
            checkpoint.values("other", &[2, 2]),
            Err(Error::Parameter(name)) if name == "other"
        ));
        assert!(matches!(
            checkpoint.values("table", &[4]),
            Err(Error::Parameter(_))
        ));
        assert!(matches!(
            checkpoint.row("table", &[2, 2], 2),
            Err(Error::Parameter(_))
        ));
    }
}
