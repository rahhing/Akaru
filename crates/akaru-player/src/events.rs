use std::time::Duration;

use crate::{error::MpvErrorCode, mpv::EndFileReason, policy::AudioReloadReason};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogSeverity {
    Fatal,
    Error,
    Warn,
    Info,
    Verbose,
    Debug,
    Trace,
}

impl LogSeverity {
    pub(crate) fn from_mpv(level: &str) -> Self {
        match level {
            "fatal" => Self::Fatal,
            "error" => Self::Error,
            "warn" => Self::Warn,
            "info" => Self::Info,
            "v" => Self::Verbose,
            "debug" => Self::Debug,
            _ => Self::Trace,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    FileStarted {
        playlist_entry_id: i64,
    },
    FileLoaded,
    PlaybackRestarted,
    Seeked,
    VideoReconfigured,
    EndOfFile {
        reason: EndFileReason,
        error: Option<MpvErrorCode>,
        playlist_entry_id: i64,
    },
    Log {
        severity: LogSeverity,
        prefix: String,
        text: String,
    },
    AudioOutputFellBack,
    AudioOutputRecovered,
    AudioReloadIssued {
        reason: AudioReloadReason,
        attempt: u32,
    },
    AudioOutputFailed,
    EventQueueOverflowed,
    Condemned {
        waited: Duration,
    },
    Shutdown,
}

impl PlayerEvent {
    pub fn is_log(&self) -> bool {
        matches!(self, Self::Log { .. })
    }
}

pub trait PlayerListener: Send + Sync {
    fn on_event(&self, event: &PlayerEvent);
}

impl<F> PlayerListener for F
where
    F: Fn(&PlayerEvent) + Send + Sync,
{
    fn on_event(&self, event: &PlayerEvent) {
        self(event);
    }
}
