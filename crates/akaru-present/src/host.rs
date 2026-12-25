use std::time::Duration;

use akaru_player::{
    VideoMargins,
    display::{DisplayCapabilities, DisplayMode, RestoreStep},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationPath {
    AvFoundationLayer,
    Win32ChildWindow,
    WaylandSubsurface,
    OpenGlUnderlay,
    Software,
    AndroidSurfaceView,
}

impl PresentationPath {
    pub fn needs_window_id(self) -> bool {
        matches!(
            self,
            Self::AvFoundationLayer | Self::Win32ChildWindow | Self::AndroidSurfaceView
        )
    }

    pub fn lies_below_window(self) -> bool {
        matches!(
            self,
            Self::AvFoundationLayer | Self::WaylandSubsurface | Self::AndroidSurfaceView
        )
    }

    pub fn tells_of_frames(self) -> bool {
        !matches!(self, Self::AvFoundationLayer | Self::AndroidSurfaceView)
    }

    pub fn rounds_corners(self) -> bool {
        self != Self::AndroidSurfaceView
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OverlayInsets {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl OverlayInsets {
    pub fn margins_for(self, width: f32, height: f32) -> VideoMargins {
        let ratio = |inset: f32, extent: f32| {
            if extent > 0.0 {
                f64::from((inset / extent).clamp(0.0, 1.0))
            } else {
                0.0
            }
        };
        VideoMargins {
            left: ratio(self.left, width),
            right: ratio(self.right, width),
            top: ratio(self.top, height),
            bottom: ratio(self.bottom, height),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PresenterStatistics {
    pub ui_frames: u64,
    pub video_frames: u64,
    pub redraw_requests: u64,
    pub render_failures: u64,
    pub slowest_render: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum DisplayModeError {
    #[error("the display rejected mode {width}x{height}@{refresh_hz}")]
    ModeRejected {
        width: u32,
        height: u32,
        refresh_hz: f64,
    },
    #[error("the display does not support HDR output")]
    HdrUnsupported,
    #[error("the platform does not allow changing the display mode")]
    NotPermitted,
}

pub trait VideoHost: Send + Sync {
    fn path(&self) -> PresentationPath;

    fn native_window_id(&self) -> Option<i64>;

    fn set_visible(&self, visible: bool);

    fn set_hdr_output(&self, enabled: bool);
}

pub trait DisplayModeHost: Send + Sync {
    fn capabilities(&self) -> DisplayCapabilities;

    fn apply_mode(&self, mode: DisplayMode) -> Result<(), DisplayModeError>;

    fn set_hdr(&self, enabled: bool) -> Result<(), DisplayModeError>;
}

pub fn run_restore_plan(
    host: &dyn DisplayModeHost,
    plan: &[RestoreStep],
    wait: impl Fn(Duration),
) -> Result<(), DisplayModeError> {
    for step in plan {
        match step {
            RestoreStep::LeaveHdr => host.set_hdr(false)?,
            RestoreStep::Wait(duration) => wait(*duration),
            RestoreStep::RestoreMode(mode) => host.apply_mode(*mode)?,
        }
    }
    Ok(())
}

pub trait PictureInPictureHost: Send + Sync {
    fn is_supported(&self) -> bool;

    fn enter(&self) -> bool;

    fn exit(&self);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use akaru_player::display::HDR_EXIT_SETTLE;

    use super::*;

    #[derive(Default)]
    struct RecordingHost {
        calls: Mutex<Vec<String>>,
    }

    impl DisplayModeHost for RecordingHost {
        fn capabilities(&self) -> DisplayCapabilities {
            let mode = DisplayMode {
                width: 1920,
                height: 1080,
                refresh_hz: 60.0,
            };
            DisplayCapabilities {
                current: mode,
                modes: vec![mode],
                hdr_supported: true,
                dolby_vision_supported: false,
                peak_nits: None,
            }
        }

        fn apply_mode(&self, mode: DisplayMode) -> Result<(), DisplayModeError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("mode {}", mode.refresh_hz));
            Ok(())
        }

        fn set_hdr(&self, enabled: bool) -> Result<(), DisplayModeError> {
            self.calls.lock().unwrap().push(format!("hdr {enabled}"));
            Ok(())
        }
    }

    #[test]
    fn restore_plan_runs_in_order_with_the_settle_wait() {
        let host = RecordingHost::default();
        let waited = Mutex::new(Vec::new());
        let plan = [
            RestoreStep::LeaveHdr,
            RestoreStep::Wait(HDR_EXIT_SETTLE),
            RestoreStep::RestoreMode(DisplayMode {
                width: 1920,
                height: 1080,
                refresh_hz: 60.0,
            }),
        ];

        run_restore_plan(&host, &plan, |duration| {
            waited.lock().unwrap().push(duration)
        })
        .unwrap();

        assert_eq!(*host.calls.lock().unwrap(), ["hdr false", "mode 60"]);
        assert_eq!(*waited.lock().unwrap(), [HDR_EXIT_SETTLE]);
    }

    #[test]
    fn insets_become_margin_ratios() {
        let insets = OverlayInsets {
            bottom: 112.0,
            ..OverlayInsets::default()
        };

        let margins = insets.margins_for(1280.0, 720.0);

        assert!((margins.bottom - 112.0 / 720.0).abs() < 1e-6);
        assert_eq!(margins.left, 0.0);
    }

    #[test]
    fn only_surfaces_of_their_own_are_seen_through_the_window() {
        assert!(PresentationPath::AvFoundationLayer.lies_below_window());
        assert!(PresentationPath::WaylandSubsurface.lies_below_window());
        assert!(PresentationPath::AndroidSurfaceView.lies_below_window());
        assert!(!PresentationPath::OpenGlUnderlay.lies_below_window());
        assert!(!PresentationPath::Software.lies_below_window());
    }

    #[test]
    fn only_what_a_phone_shows_by_itself_tells_of_no_frames() {
        assert!(!PresentationPath::AvFoundationLayer.tells_of_frames());
        assert!(!PresentationPath::AndroidSurfaceView.tells_of_frames());
        assert!(PresentationPath::WaylandSubsurface.tells_of_frames());
        assert!(PresentationPath::OpenGlUnderlay.tells_of_frames());
        assert!(PresentationPath::Software.tells_of_frames());
    }

    #[test]
    fn only_the_view_of_android_keeps_square_corners() {
        assert!(!PresentationPath::AndroidSurfaceView.rounds_corners());
        assert!(PresentationPath::WaylandSubsurface.rounds_corners());
        assert!(PresentationPath::OpenGlUnderlay.rounds_corners());
        assert!(PresentationPath::Software.rounds_corners());
    }

    #[test]
    fn only_native_surface_paths_need_a_window_id() {
        assert!(PresentationPath::Win32ChildWindow.needs_window_id());
        assert!(!PresentationPath::OpenGlUnderlay.needs_window_id());
        assert!(!PresentationPath::WaylandSubsurface.needs_window_id());
    }
}
