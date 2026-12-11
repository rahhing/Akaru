use std::{ffi::CStr, fmt, io, path::PathBuf};

use libmpv2_sys as sys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpvErrorCode(pub i32);

impl MpvErrorCode {
    pub const UNINITIALIZED: Self = Self(sys::mpv_error_MPV_ERROR_UNINITIALIZED);
    pub const PROPERTY_UNAVAILABLE: Self = Self(sys::mpv_error_MPV_ERROR_PROPERTY_UNAVAILABLE);
    pub const NOTHING_TO_PLAY: Self = Self(sys::mpv_error_MPV_ERROR_NOTHING_TO_PLAY);

    pub fn description(self) -> String {
        let raw = unsafe { sys::mpv_error_string(self.0) };

        if raw.is_null() {
            return format!("mpv error {}", self.0);
        }
        unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned()
    }

    pub(crate) fn check(status: i32) -> Result<(), Self> {
        if status >= 0 {
            Ok(())
        } else {
            Err(Self(status))
        }
    }
}

impl fmt::Display for MpvErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ({})", self.description(), self.0)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlayerError {
    #[error("mpv_create returned no handle")]
    CreateFailed,
    #[error("mpv_initialize failed: {0}")]
    InitializeFailed(MpvErrorCode),
    #[error("mpv rejected option {name}: {code}")]
    OptionRejected { name: String, code: MpvErrorCode },
    #[error("mpv rejected stream protocol {scheme}: {code}")]
    StreamProtocolRejected { scheme: String, code: MpvErrorCode },
    #[error("observing property {name} failed: {code}")]
    ObserveFailed {
        name: &'static str,
        code: MpvErrorCode,
    },
    #[error("{field} contains a NUL byte")]
    InteriorNul { field: &'static str },
    #[error("mpv command {command} failed: {code}")]
    CommandFailed { command: String, code: MpvErrorCode },
    #[error("writing property {name} failed: {code}")]
    PropertyWriteFailed { name: String, code: MpvErrorCode },
    #[error("the session was condemned after a write hung for {waited_ms} ms")]
    SessionCondemned { waited_ms: u64 },
    #[error("the session is closed")]
    SessionClosed,
    #[error("timed out waiting for the player")]
    Timeout,
    #[error("spawning the player thread failed: {0}")]
    ThreadSpawn(io::Error),
    #[error("no chapter follows the current position")]
    NoNextChapter,
    #[error("chapter {0} does not exist")]
    ChapterOutOfRange(usize),
    #[error("no marker is active at the current position")]
    NoActiveMarker,
    #[error("creating the render context failed: {0}")]
    RenderContextCreate(MpvErrorCode),
    #[error("rendering a frame failed: {0}")]
    RenderFailed(MpvErrorCode),
    #[error("the media at {path} could not be opened for thumbnails")]
    ThumbnailSourceFailed { path: String },
    #[error("thumbnail request was cancelled")]
    ThumbnailCancelled,
    #[error("the thumbnail at {seconds} s produced no frame")]
    ThumbnailNoFrame { seconds: f64 },
    #[error("the media has no video to preview")]
    ThumbnailNoVideo,
    #[error("thumbnail size {width}x{height} is not supported")]
    ThumbnailSize { width: u32, height: u32 },
    #[error("screenshot target {0} is not valid UTF-8")]
    ScreenshotPath(PathBuf),
    #[error("shader path {0} is not valid UTF-8")]
    ShaderPath(PathBuf),
}
