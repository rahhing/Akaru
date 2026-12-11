#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    num::{NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
};

pub(super) struct RollingFile {
    directory: PathBuf,
    file: Option<File>,
    bytes: u64,
    limit: NonZeroU64,
    files: NonZeroUsize,
}

impl RollingFile {
    pub fn open(directory: PathBuf, limit: NonZeroU64, files: NonZeroUsize) -> io::Result<Self> {
        let mut directories = DirBuilder::new();

        #[cfg(unix)]
        directories.mode(0o700);

        directories.recursive(true).create(&directory)?;

        let (file, bytes) = open_file(&directory.join("akaru.log"))?;

        Ok(Self {
            directory,
            file: Some(file),
            bytes,
            limit,
            files,
        })
    }

    pub fn append(&mut self, line: &[u8]) -> io::Result<()> {
        if self.file.is_none() {
            let (file, bytes) = open_file(&self.path(0))?;

            self.file = Some(file);
            self.bytes = bytes;
        }

        let bytes = (line.len() as u64).saturating_add(1);

        if self.bytes > 0 && self.bytes.saturating_add(bytes) > self.limit.get() {
            self.rotate()?;
        }

        let file = self.file.as_mut().expect("active log file");
        let write = file.write_all(line).and_then(|()| file.write_all(b"\n"));

        if write.is_ok() {
            self.bytes += bytes;
        } else {
            self.file = None;
        }

        write
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;

        if self.files.get() == 1 {
            fs::remove_file(self.path(0))?;
        } else {
            for index in (1..self.files.get()).rev() {
                let from = self.path(index - 1);
                let to = self.path(index);

                match fs::rename(from, to) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }

        let (file, bytes) = open_file(&self.path(0))?;

        self.file = Some(file);
        self.bytes = bytes;

        Ok(())
    }

    fn path(&self, index: usize) -> PathBuf {
        if index == 0 {
            self.directory.join("akaru.log")
        } else {
            self.directory.join(format!("akaru.{index}.log"))
        }
    }
}

fn open_file(path: &Path) -> io::Result<(File, u64)> {
    let mut options = OpenOptions::new();

    #[cfg(unix)]
    options.mode(0o600);

    let file = options.create(true).append(true).open(path)?;
    let bytes = file.metadata()?.len();

    Ok((file, bytes))
}
