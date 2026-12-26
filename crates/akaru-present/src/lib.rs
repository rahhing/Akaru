#[cfg(target_os = "ios")]
pub mod avfoundation;
pub mod capture;
#[cfg(any(target_os = "android", test))]
mod errands;
#[cfg(any(target_os = "ios", test))]
mod fitting;
#[cfg(target_os = "ios")]
mod floating;
mod frost;
#[cfg(target_os = "ios")]
mod glass;
pub mod host;
#[cfg(any(target_os = "android", test))]
mod lending;
mod presenter;
pub mod software;
#[cfg(target_os = "linux")]
pub mod subsurface;
#[cfg(target_os = "android")]
mod surface_view;
pub mod underlay;
mod wake;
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
