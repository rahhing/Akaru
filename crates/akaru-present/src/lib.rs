pub mod capture;
#[cfg(any(target_os = "ios", test))]
mod fitting;
mod frost;
pub mod host;
#[cfg(target_os = "ios")]
pub mod metal;
mod presenter;
pub mod software;
#[cfg(target_os = "linux")]
pub mod subsurface;
pub mod underlay;
#[cfg(target_os = "linux")]
pub mod wayland;

pub use crate::{
    capture::{FrameCapture, fit_frame},
    frost::{FrostRegion, VideoFrame},
    host::{
        DisplayModeError, DisplayModeHost, OverlayInsets, PictureInPictureHost, PresentationPath,
        PresenterStatistics, VideoHost, run_restore_plan,
    },
    presenter::{DesktopPresenter, DesktopPresenterError, PresenterPreference, VideoRect},
    underlay::{GlUnderlayPresenter, UnderlayError},
};
