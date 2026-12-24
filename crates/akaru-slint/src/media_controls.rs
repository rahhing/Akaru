#[cfg(any(target_os = "android", test))]
pub mod attention;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

#[cfg(target_os = "linux")]
pub use zbus::OwnedObjectPath as TrackId;

#[cfg(target_os = "linux")]
pub use crate::mpris::Service;
#[cfg(not(target_os = "linux"))]
pub use crate::native_media::Service;

static NEXT_TRACK: AtomicU64 = AtomicU64::new(1);

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackId(u64);

#[cfg(target_os = "linux")]
fn track_id(sequence: u64) -> TrackId {
    TrackId::try_from(format!("{}/Track/{sequence}", crate::mpris::PATH))
        .expect("a numeric track id is a valid object path")
}

#[cfg(not(target_os = "linux"))]
fn track_id(sequence: u64) -> TrackId {
    TrackId(sequence)
}

#[derive(Clone, Debug)]
pub enum Command {
    #[cfg(target_os = "linux")]
    Raise,
    Play,
    Pause,
    #[cfg(not(target_os = "windows"))]
    #[cfg_attr(target_os = "android", expect(dead_code))]
    PlayPause,
    Stop,
    Next,
    Previous,
    Seek(i64),
    SetPosition(TrackId, i64),
    #[cfg(target_os = "linux")]
    Volume(f64),
    #[cfg(target_os = "linux")]
    Rate(f64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub id: TrackId,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub length: Option<Duration>,
    pub artwork: Option<PathBuf>,
}

impl Metadata {
    pub fn new(title: String) -> Self {
        let id = track_id(NEXT_TRACK.fetch_add(1, Ordering::Relaxed));

        Self {
            id,
            title,
            artist: None,
            album: None,
            length: None,
            artwork: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Properties {
    pub metadata: Arc<Metadata>,
    pub status: Status,
    pub can_play: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub volume: f64,
    pub rate: f64,
    #[cfg(not(target_os = "linux"))]
    pub audio: bool,
    #[cfg(target_os = "android")]
    pub speech: bool,
}

pub fn micros(position: Duration) -> i64 {
    i64::try_from(position.as_micros()).unwrap_or(i64::MAX)
}
