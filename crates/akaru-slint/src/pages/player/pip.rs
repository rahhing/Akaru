//! Picture in picture.
//!
//! On macOS the video moves into the system picture-in-picture window
//! (AVKit). Elsewhere, and on Macs where AVKit cannot start, the app window
//! becomes a small always-on-top mini player instead.

#[cfg(target_os = "macos")]
use std::{rc::Rc, time::Duration};

use akaru_player::PlayerSnapshot;

mod compact;
#[cfg(target_os = "macos")]
mod macos;

pub(super) use compact::Compact;

/// What the system picture-in-picture window asks of the player.
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Event {
    Started,
    Stopped,
    /// The user asked to return to the app before the window closes.
    Restore,
    Failed(String),
    SetPlaying(bool),
    Skip(f64),
    RenderSize(u32, u32),
}

#[cfg(target_os = "macos")]
pub(super) type Handler = Rc<dyn Fn(Event)>;

/// The playback state the system controls reflect.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Playback {
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub live: bool,
    pub speed: f64,
}

#[cfg(target_os = "macos")]
impl Default for Playback {
    fn default() -> Self {
        Self {
            position: Duration::ZERO,
            duration: None,
            paused: true,
            live: false,
            speed: 1.0,
        }
    }
}

#[cfg(target_os = "macos")]
impl Playback {
    pub(super) fn of(snapshot: &PlayerSnapshot, live: bool) -> Self {
        Self {
            position: snapshot.position,
            duration: snapshot.duration.filter(|duration| !duration.is_zero()),
            paused: snapshot.paused,
            live,
            speed: if snapshot.speed.is_finite() && snapshot.speed > 0.0 {
                snapshot.speed
            } else {
                1.0
            },
        }
    }
}

/// The video's display size, or 16:9 when it is not known yet.
pub(super) fn video_size(snapshot: &PlayerSnapshot) -> (u32, u32) {
    snapshot
        .video
        .as_ref()
        .map(|video| (video.display_width, video.display_height))
        .filter(|(width, height)| *width > 0 && *height > 0)
        .unwrap_or((1920, 1080))
}

pub(super) fn aspect((width, height): (u32, u32)) -> f64 {
    f64::from(width) / f64::from(height.max(1))
}

#[cfg(target_os = "macos")]
pub(super) use macos::{NativePip, restore_window, supported as native_supported};

pub(super) enum Pip {
    #[cfg(target_os = "macos")]
    Native(NativePip),
    Compact(Compact),
}

impl Pip {
    pub(super) fn is_compact(&self) -> bool {
        matches!(self, Self::Compact(_))
    }
}

#[cfg(test)]
mod tests {
    use super::aspect;

    #[test]
    fn aspect_ratios_never_divide_by_zero() {
        assert!((aspect((1920, 1080)) - 16.0 / 9.0).abs() < 1e-9);
        assert_eq!(aspect((1920, 0)), 1920.0);
    }
}
