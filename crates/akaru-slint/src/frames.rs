use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use akaru_app::TitleKey;
use url::Url;

use crate::artwork::fnv1a;

pub const WATCHED_ENOUGH: Duration = Duration::from_secs(60);
const RESUME_DRIFT: Duration = Duration::from_secs(90);
const EXTENSION: &str = "jpg";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Frame {
    path: PathBuf,
    position: Duration,
}

pub struct Frames {
    directory: Option<PathBuf>,
    index: RefCell<HashMap<String, Frame>>,
}

impl Frames {
    pub fn open(directory: PathBuf) -> Self {
        let index = std::fs::read_dir(&directory)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| {
                        let path = entry.path();
                        let (stem, position) = parse(&path)?;

                        Some((stem, Frame { path, position }))
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self {
            directory: Some(directory),
            index: RefCell::new(index),
        }
    }

    pub fn target(&self, key: &TitleKey, position: Duration) -> Option<PathBuf> {
        let directory = self.directory.as_ref()?;

        (position >= WATCHED_ENOUGH).then(|| {
            directory.join(format!(
                "{}-{}.{EXTENSION}",
                stem(key),
                position.as_millis()
            ))
        })
    }

    pub fn captured(&self, key: &TitleKey, path: PathBuf) {
        let Some((_, position)) = parse(&path) else {
            return;
        };
        let previous = self
            .index
            .borrow_mut()
            .insert(stem(key), Frame { path, position });

        if let Some(previous) = previous {
            let _ = std::fs::remove_file(previous.path);
        }
    }

    pub fn resume_frame(&self, key: &TitleKey, position: Duration) -> Option<String> {
        self.resume_path(key, position)
            .and_then(|path| Url::from_file_path(path).ok())
            .map(|url| url.to_string())
    }

    pub fn resume_path(&self, key: &TitleKey, position: Duration) -> Option<PathBuf> {
        if position < WATCHED_ENOUGH {
            return None;
        }

        let index = self.index.borrow();
        let frame = index.get(&stem(key))?;

        (frame.position.abs_diff(position) <= RESUME_DRIFT && frame.path.exists())
            .then(|| frame.path.clone())
    }
}

fn stem(key: &TitleKey) -> String {
    let identity = serde_json::to_string(key).unwrap_or_else(|_| format!("{key:?}"));

    format!("{:016x}", fnv1a(&identity))
}

fn parse(path: &Path) -> Option<(String, Duration)> {
    if path.extension()? != EXTENSION {
        return None;
    }

    let name = path.file_stem()?.to_str()?;
    let (stem, millis) = name.rsplit_once('-')?;

    Some((stem.to_owned(), Duration::from_millis(millis.parse().ok()?)))
}

#[cfg(test)]
mod tests {
    use akaru_app::{ServerId, ServerItemId};

    use super::*;

    fn key(item: &str) -> TitleKey {
        TitleKey::Server {
            server: ServerId::new("plex"),
            item: ServerItemId::new(item),
        }
    }

    #[test]
    fn a_frame_needs_a_minute_and_a_matching_resume_point() {
        let directory = tempfile::Builder::new()
            .prefix("Akaru frames #")
            .tempdir()
            .unwrap();
        let frames = Frames::open(directory.path().to_owned());

        assert!(frames.target(&key("1"), Duration::from_secs(59)).is_none());

        let path = frames.target(&key("1"), Duration::from_secs(600)).unwrap();

        std::fs::write(&path, b"frame").unwrap();
        frames.captured(&key("1"), path.clone());

        let url = Url::from_file_path(path).unwrap().to_string();

        assert_eq!(
            frames.resume_frame(&key("1"), Duration::from_secs(640)),
            Some(url)
        );
        assert_eq!(
            frames.resume_frame(&key("1"), Duration::from_secs(900)),
            None
        );
        assert_eq!(
            frames.resume_frame(&key("1"), Duration::from_secs(30)),
            None
        );
        assert_eq!(
            frames.resume_frame(&key("2"), Duration::from_secs(600)),
            None
        );
    }

    #[test]
    fn a_new_capture_replaces_the_old_file_and_survives_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let frames = Frames::open(directory.path().to_owned());

        let first = frames.target(&key("1"), Duration::from_secs(120)).unwrap();
        let second = frames.target(&key("1"), Duration::from_secs(1200)).unwrap();

        std::fs::write(&first, b"first").unwrap();
        frames.captured(&key("1"), first.clone());
        std::fs::write(&second, b"second").unwrap();
        frames.captured(&key("1"), second.clone());

        assert!(!first.exists());
        assert!(second.exists());

        let reopened = Frames::open(directory.path().to_owned());

        assert_eq!(
            reopened.resume_frame(&key("1"), Duration::from_secs(1200)),
            Some(Url::from_file_path(second).unwrap().to_string())
        );
    }
}
