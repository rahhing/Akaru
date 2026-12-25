#[cfg(target_os = "macos")]
use std::{rc::Rc, time::Duration};

use akaru_player::PlayerSnapshot;

#[cfg_attr(mobile, path = "pip/unavailable.rs")]
mod compact;
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(mobile))]
mod transition;

pub(super) use compact::Compact;

#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Event {
    Started,
    Stopped,
    Restore,
    Failed(String),
    SetPlaying(bool),
}

#[cfg(target_os = "macos")]
pub(super) type Handler = Rc<dyn Fn(Event)>;

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Playback {
    pub position: Duration,
    pub paused: bool,
    pub speed: f64,
}

#[cfg(target_os = "macos")]
impl Default for Playback {
    fn default() -> Self {
        Self {
            position: Duration::ZERO,
            paused: true,
            speed: 1.0,
        }
    }
}

#[cfg(target_os = "macos")]
impl Playback {
    pub(super) fn of(snapshot: &PlayerSnapshot) -> Self {
        Self {
            position: snapshot.position,
            paused: snapshot.paused,
            speed: if snapshot.speed.is_finite() && snapshot.speed > 0.0 {
                snapshot.speed
            } else {
                1.0
            },
        }
    }
}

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
    Compact(std::rc::Rc<Compact>),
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
