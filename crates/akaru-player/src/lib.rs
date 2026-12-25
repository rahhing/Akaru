#[cfg(target_os = "android")]
mod android;
pub mod command;
pub mod completion;
pub mod contract;
pub mod display;
pub mod error;
pub mod events;
pub mod external;
pub mod keymap;
pub mod loudness;
pub mod markers;
pub mod media;
pub mod mpv;
pub mod output_rest;
pub mod policy;
pub mod profile;
pub mod render;
pub mod session;
pub mod shaders;
pub mod snapshot;
pub mod storyboard;
pub mod thumbnail;
pub mod tracks;
#[cfg(any(target_os = "android", test))]
pub mod window;

#[cfg(target_os = "android")]
pub use crate::{
    android::use_java_machine,
    window::{FilmWindow, WindowOutput},
};
pub use crate::{
    command::{
        PlayerCommand, SeekMode, SeekTarget, ShaderPreset, TrackTarget, VideoFit, VideoMargins,
    },
    completion::Completion,
    error::{MpvErrorCode, PlayerError},
    events::{LogSeverity, PlayerEvent, PlayerListener},
    media::{ExternalSubtitle, LoadMode, MediaSource},
    mpv::{ProtocolStream, ReadSeek},
    profile::{CacheProfile, StartupProfile},
    render::{GlRenderContext, GlRenderOptions, GlTarget, RgbaFrame, SwFormat, SwRenderContext},
    session::{PlayerSession, RenderSource, SessionConfig},
    snapshot::{PlaybackPhase, PlayerSnapshot, SessionId, SnapshotChanges},
    storyboard::{
        IndexError, PreviewFrame, ServerIndex, Storyboard, StoryboardStatus, StoryboardStore,
        TileLayout, bif_index, tile_index,
    },
    thumbnail::{ContentKey, StreamProtocol, ThumbnailRequest, Thumbnailer},
};
