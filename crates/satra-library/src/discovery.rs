use std::{
    collections::HashMap,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use ignore::{DirEntry, WalkBuilder, WalkState};

use crate::{
    engine::LibraryError,
    model::{FileFingerprint, NativePath, RelativePath},
};

pub(crate) struct Discovered {
    pub relative: RelativePath,
    pub fingerprint: FileFingerprint,
}

pub(crate) struct Discovery {
    pub files: Vec<Discovered>,
    sidecars: HashMap<PathBuf, FileFingerprint>,
}

impl Discovery {
    pub(crate) fn walk(root: &Path) -> Result<Self, LibraryError> {
        let threads = thread::available_parallelism().map_or(2, |count| count.get().min(8));
        let walker = WalkBuilder::new(root)
            .standard_filters(false)
            .add_custom_ignore_filename(".seaignore")
            .add_custom_ignore_filename(".satraignore")
            .filter_entry(visible)
            .follow_links(false)
            .threads(threads)
            .build_parallel();
        let (sender, receiver) = mpsc::channel();

        walker.run(|| {
            let sender = sender.clone();

            Box::new(move |entry| {
                let found = entry
                    .map_err(|source| LibraryError::Walk(Box::new(source)))
                    .and_then(|entry| discover_file(root, entry));

                if !matches!(found, Ok(None)) && sender.send(found).is_err() {
                    return WalkState::Quit;
                }

                WalkState::Continue
            })
        });
        drop(sender);

        let mut discovery = Self {
            files: Vec::new(),
            sidecars: HashMap::new(),
        };

        for result in receiver {
            if let Some(file) = result? {
                if video(file.relative.as_path()) {
                    discovery.files.push(file);
                } else {
                    discovery
                        .sidecars
                        .insert(file.relative.as_path().to_owned(), file.fingerprint);
                }
            }
        }

        discovery
            .files
            .sort_unstable_by(|left, right| left.relative.cmp(&right.relative));

        Ok(discovery)
    }

    pub(crate) fn hints(&self, relative: &Path) -> Sidecars {
        if self.sidecars.is_empty() {
            return Sidecars::default();
        }

        let parents = relative.parent().into_iter().flat_map(Path::ancestors);
        let mut paths = Vec::new();

        paths.extend(
            parents
                .clone()
                .map(|directory| directory.join(".satra.toml"))
                .filter(|path| self.sidecars.contains_key(path)),
        );
        paths.push(relative.with_extension("nfo"));

        for directory in parents {
            paths
                .extend(["tvshow.nfo", "movie.nfo", ".plexmatch"].map(|name| directory.join(name)));
        }

        paths.retain(|path| self.sidecars.contains_key(path));

        if paths.is_empty() {
            return Sidecars::default();
        }

        let mut hash = blake3::Hasher::new();

        for path in &paths {
            let bytes = NativePath::new(path).0;

            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(&bytes);
            self.sidecars[path].update_hash(&mut hash);
        }

        Sidecars {
            stamp: *hash.finalize().as_bytes(),
            paths,
        }
    }
}

#[derive(Default)]
pub(crate) struct Sidecars {
    pub stamp: [u8; 32],
    pub paths: Vec<PathBuf>,
}

fn discover_file(root: &Path, entry: DirEntry) -> Result<Option<Discovered>, LibraryError> {
    if let Some(source) = entry.error() {
        return Err(LibraryError::Walk(Box::new(source.clone())));
    }

    if !entry.file_type().is_some_and(|kind| kind.is_file())
        || !(video(entry.path()) || sidecar(entry.path()))
    {
        return Ok(None);
    }

    let path = entry.path();
    let relative = path
        .strip_prefix(root)
        .map_err(|_| LibraryError::OutsideRoot(path.to_owned()))?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return Ok(None),
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LibraryError::Inspect {
                path: path.to_owned(),
                source,
            });
        }
    };

    let fingerprint =
        FileFingerprint::from_metadata(&metadata).map_err(|source| LibraryError::Inspect {
            path: path.to_owned(),
            source,
        })?;

    Ok(Some(Discovered {
        relative: RelativePath::new(relative)?,
        fingerprint,
    }))
}

fn visible(entry: &DirEntry) -> bool {
    entry.depth() == 0
        || !entry.file_name().as_encoded_bytes().starts_with(b".")
        || matches!(
            entry.file_name().to_str(),
            Some(".satra.toml" | ".plexmatch")
        ) && entry.file_type().is_some_and(|kind| kind.is_file())
}

fn sidecar(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(OsStr::to_str),
        Some(".satra.toml" | ".plexmatch")
    ) || path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("nfo"))
}

pub(crate) fn video(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "mkv"
                    | "mp4"
                    | "m4v"
                    | "avi"
                    | "mov"
                    | "webm"
                    | "wmv"
                    | "flv"
                    | "mpg"
                    | "mpeg"
                    | "ts"
                    | "m2ts"
                    | "mts"
                    | "ogm"
                    | "ogv"
                    | "asf"
                    | "vob"
                    | "rm"
                    | "rmvb"
                    | "3gp"
            )
        })
}
