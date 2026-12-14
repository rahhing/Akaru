use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use akaru_app::TitleKey;
use parking_lot::Mutex;
use url::Url;

use crate::artwork::fnv1a;

pub const WATCHED_ENOUGH: Duration = Duration::from_secs(60);
const RESUME_DRIFT: Duration = Duration::from_secs(90);
const EXTENSION: &str = "jpg";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Frame {
    path: PathBuf,
    position: Duration,
    sequence: u64,
}

type FrameIndex = Arc<Mutex<HashMap<String, Frame>>>;

pub struct Frames {
    directory: PathBuf,
    index: FrameIndex,
}

pub struct PendingFrame {
    pub partial: PathBuf,
    stem: String,
    frame: Frame,
    index: FrameIndex,
}

impl PendingFrame {
    pub fn finish(self, written: bool) {
        // A failed screenshot must not evict the last usable frame. Serialize
        // publication so a late worker cannot replace a newer capture.
        let mut index = self.index.lock();
        if !written
            || index
                .get(&self.stem)
                .is_some_and(|current| current.sequence > self.frame.sequence)
            || std::fs::rename(&self.partial, &self.frame.path).is_err()
        {
            drop(index);
            let _ = std::fs::remove_file(self.partial);
            return;
        }
        if let Some(previous) = index.get(&self.stem)
            && previous.path != self.frame.path
        {
            let _ = std::fs::remove_file(&previous.path);
        }
        index.insert(self.stem, self.frame);
    }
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

                        Some((
                            stem,
                            Frame {
                                path,
                                position,
                                sequence: 0,
                            },
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self {
            directory,
            index: Arc::new(Mutex::new(index)),
        }
    }

    pub fn target(&self, key: &TitleKey, position: Duration) -> Option<PendingFrame> {
        static NEXT: AtomicU64 = AtomicU64::new(1);

        (position >= WATCHED_ENOUGH).then(|| {
            let stem = stem(key);
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = self
                .directory
                .join(format!("{stem}-{}.{EXTENSION}", position.as_millis()));
            // The final suffix excludes unfinished captures from parse() on restart.
            let partial =
                path.with_extension(format!("{}.{sequence}.part.jpg", std::process::id()));
            PendingFrame {
                partial,
                stem,
                frame: Frame {
                    path,
                    position,
                    sequence,
                },
                index: Arc::clone(&self.index),
            }
        })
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

        let frame = self.index.lock().get(&stem(key))?.clone();

        (frame.position.abs_diff(position) <= RESUME_DRIFT && frame.path.exists())
            .then_some(frame.path)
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

    fn capture(frames: &Frames, seconds: u64, bytes: &[u8]) -> PathBuf {
        let pending = frames
            .target(&key("1"), Duration::from_secs(seconds))
            .unwrap();
        let path = pending.frame.path.clone();
        std::fs::write(&pending.partial, bytes).unwrap();
        pending.finish(true);
        path
    }

    #[test]
    fn same_position_replacement_survives_failure_and_out_of_order_completion() {
        let directory = tempfile::tempdir().unwrap();
        let frames = Frames::open(directory.path().to_owned());
        let at = Duration::from_secs(120);
        let path = capture(&frames, 120, b"first");
        let late = frames.target(&key("1"), at).unwrap();
        std::fs::write(&late.partial, b"late").unwrap();
        assert_eq!(parse(&late.partial), None);
        let partial = late.partial.clone();
        assert_eq!(capture(&frames, 120, b"latest"), path);
        late.finish(true);
        assert!(!partial.exists());
        assert_eq!(std::fs::read(&path).unwrap(), b"latest");

        let failed = frames.target(&key("1"), Duration::from_secs(900)).unwrap();
        std::fs::write(&failed.partial, b"incomplete").unwrap();
        failed.finish(false);
        // Even a reported success can have a missing file at rename time.
        frames
            .target(&key("1"), Duration::from_secs(910))
            .unwrap()
            .finish(true);
        assert_eq!(frames.resume_path(&key("1"), at), Some(path.clone()));
        let reopened = Frames::open(directory.path().to_owned());
        assert_eq!(reopened.resume_path(&key("1"), at), Some(path));
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_frame_needs_a_minute_and_a_matching_resume_point() {
        let directory = tempfile::Builder::new()
            .prefix("Akaru frames #")
            .tempdir()
            .unwrap();
        let frames = Frames::open(directory.path().to_owned());

        assert!(frames.target(&key("1"), Duration::from_secs(59)).is_none());

        let path = capture(&frames, 600, b"frame");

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

        let first = capture(&frames, 120, b"first");
        let second = capture(&frames, 1200, b"second");

        assert!(!first.exists());
        assert!(second.exists());

        let reopened = Frames::open(directory.path().to_owned());

        assert_eq!(
            reopened.resume_frame(&key("1"), Duration::from_secs(1200)),
            Some(Url::from_file_path(second).unwrap().to_string())
        );
    }
}
