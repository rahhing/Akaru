use akaru_servers::PlayMethod;

use crate::{MediaDuration, MediaError, VersionId};

#[derive(Debug, thiserror::Error)]
pub enum PlayLinkError {
    #[error("no connected server has a matching title")]
    NoMatchingTitle,
    #[error("activate the profile requested by this playback link first")]
    ProfileRequired,
    #[error(transparent)]
    Media(#[from] MediaError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayOptions {
    pub version: Option<VersionId>,
    pub max_bitrate: Option<u32>,
    pub start: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub burn_subtitles: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct RequestHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackPart {
    pub url: String,
    pub headers: Vec<RequestHeader>,
    pub duration: Option<MediaDuration>,
    pub timeline_offset: MediaDuration,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackSubtitle {
    pub index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub forced: bool,
    pub url: Option<String>,
    pub headers: Vec<RequestHeader>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackCue {
    pub kind: String,
    pub start: MediaDuration,
    pub end: MediaDuration,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PlaybackSource {
    pub title: String,
    pub parts: Vec<PlaybackPart>,
    pub initial_part: u32,
    pub start_in_part: MediaDuration,
    pub version: VersionId,
    pub available_versions: Vec<VersionId>,
    pub method: PlayMethod,
    pub subtitles: Vec<PlaybackSubtitle>,
    pub cues: Vec<PlaybackCue>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}

impl PlaybackSource {
    pub(crate) fn local(
        title: String,
        url: url::Url,
        file: &crate::LocalFileId,
        options: PlayOptions,
    ) -> Self {
        let version = VersionId::new(file.as_str());

        Self {
            title,
            parts: vec![PlaybackPart {
                url: url.into(),
                headers: Vec::new(),
                duration: None,
                timeline_offset: MediaDuration::default(),
            }],
            initial_part: 0,
            start_in_part: options.start.unwrap_or_default(),
            version: version.clone(),
            available_versions: vec![version],
            method: PlayMethod::DirectPlay,
            subtitles: Vec::new(),
            cues: Vec::new(),
            audio_stream: options.audio_stream,
            subtitle_stream: options.subtitle_stream,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackEvent {
    Started,
    Playing,
    Paused,
    Seeked,
    Stopped,
    Completed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaybackProgress {
    pub position: MediaDuration,
    pub duration: Option<MediaDuration>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
}
