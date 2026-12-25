use std::{sync::Arc, time::Duration};

use arc_swap::{ArcSwap, ArcSwapOption};

use crate::{
    display::DynamicRange,
    loudness::{FULL_VOLUME, VOLUME_LIMIT},
    markers::{Chapter, Marker, SeekSegment, parse_chapters, seek_segments},
    mpv::NodeValue,
    tracks::{Track, TrackId, TrackKind, parse_track_list},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackPhase {
    Idle,
    Loading,
    Ready,
    Ended,
    Failed,
    Condemned,
    Closed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotChanges(u32);

impl SnapshotChanges {
    pub const PHASE: Self = Self(1);
    pub const POSITION: Self = Self(1 << 1);
    pub const DURATION: Self = Self(1 << 2);
    pub const PAUSE: Self = Self(1 << 3);
    pub const BUFFERING: Self = Self(1 << 4);
    pub const VOLUME: Self = Self(1 << 5);
    pub const SPEED: Self = Self(1 << 6);
    pub const TRACKS: Self = Self(1 << 7);
    pub const CHAPTERS: Self = Self(1 << 8);
    pub const MARKERS: Self = Self(1 << 9);
    pub const VIDEO: Self = Self(1 << 10);
    pub const AUDIO_OUTPUT: Self = Self(1 << 11);
    pub const DELAYS: Self = Self(1 << 12);
    pub const STATISTICS: Self = Self(1 << 13);
    pub const TITLE: Self = Self(1 << 14);
    pub const SEEKING: Self = Self(1 << 15);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl std::ops::BitOr for SnapshotChanges {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoParams {
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub pixel_format: Option<String>,
    pub primaries: Option<String>,
    pub colormatrix: Option<String>,
    pub transfer: Option<String>,
    pub peak_nits: Option<f64>,
    pub dynamic_range: DynamicRange,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackStatistics {
    pub dropped_frames: u64,
    pub decoder_dropped_frames: u64,
    pub delayed_frames: u64,
    pub mistimed_frames: u64,
    pub container_fps: Option<f64>,
    pub estimated_display_fps: Option<f64>,
    pub video_bitrate: Option<f64>,
    pub audio_bitrate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSnapshot {
    pub session: SessionId,
    pub revision: u64,
    pub changes: SnapshotChanges,
    pub phase: PlaybackPhase,
    pub address_refused: bool,
    pub output_refused: bool,
    pub http_error: Option<u16>,
    pub connection_lost: bool,
    pub playlist_entry_id: Option<i64>,
    pub title: Option<String>,
    pub tags: Arc<MediaTags>,
    pub path: Option<String>,
    pub position: Duration,
    pub(crate) expected_position: Duration,
    played_on: Duration,
    pub duration: Option<Duration>,
    pub buffered_until: Option<Duration>,
    pub paused: bool,
    pub buffering: bool,
    pub buffering_percent: Option<u8>,
    pub seeking: bool,
    pub seekable: bool,
    pub end_reached: bool,
    pub volume: f64,
    pub(crate) amplified: Option<f64>,
    pub(crate) passthrough: bool,
    pub(crate) amplifier_missing: bool,
    pub muted: bool,
    pub speed: f64,
    pub subtitle_delay: f64,
    pub subtitle_scale: f64,
    pub audio_delay: f64,
    pub tracks: Arc<[Track]>,
    pub chapters: Arc<[Chapter]>,
    pub current_chapter: Option<usize>,
    pub markers: Arc<[Marker]>,
    pub segments: Arc<[SeekSegment]>,
    pub video: Option<VideoParams>,
    pub audio_output: Option<String>,
    pub hardware_decoder: Option<String>,
    pub statistics: PlaybackStatistics,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

const END_MARGIN: Duration = Duration::from_secs(5);
const LONGEST_STEP: Duration = Duration::from_secs(1);
const UNTIL_A_JUMP_IS_OVER: Duration = Duration::from_secs(2);

impl PlayerSnapshot {
    pub fn is_cut_off(&self) -> bool {
        self.phase == PlaybackPhase::Ended && self.breaks_off_at(self.position)
    }

    pub fn has_ended(&self) -> bool {
        self.phase == PlaybackPhase::Ended && !self.is_cut_off()
    }

    fn breaks_off_at(&self, position: Duration) -> bool {
        (self.http_error.is_some() || self.connection_lost)
            && self
                .duration
                .is_some_and(|whole| position + END_MARGIN < whole)
    }

    pub(crate) fn opens_at(&mut self, start: Duration) {
        self.heads_for(start);
        self.position = start;
    }

    pub(crate) fn heads_for(&mut self, position: Duration) {
        self.expected_position = position;
        self.played_on = Duration::ZERO;
    }

    pub(crate) fn heading_for(&self) -> Duration {
        if self.seeking {
            self.expected_position
        } else {
            self.position
        }
    }

    pub(crate) fn settle(&mut self) -> SnapshotChanges {
        if !matches!(self.phase, PlaybackPhase::Ready | PlaybackPhase::Ended) {
            return SnapshotChanges::empty();
        }

        if self.position.abs_diff(self.expected_position) < END_MARGIN {
            self.expected_position = self.position;
            return SnapshotChanges::empty();
        }

        let stopped = self.phase == PlaybackPhase::Ended || !self.breaks_off_at(self.position);

        if !stopped || !self.breaks_off_at(self.expected_position) {
            return SnapshotChanges::empty();
        }

        self.stand_at(self.expected_position);
        SnapshotChanges::POSITION
    }

    fn moves_to(&mut self, position: Duration) {
        self.played_on = match position.checked_sub(self.position) {
            Some(step) if step < LONGEST_STEP => self.played_on + step,
            _ => Duration::ZERO,
        };

        if self.played_on >= UNTIL_A_JUMP_IS_OVER {
            self.expected_position = position;
        }

        self.stand_at(position);
    }

    fn stand_at(&mut self, position: Duration) {
        self.position = position;

        if self.chapters.is_empty() {
            self.current_chapter = self
                .segments
                .iter()
                .rposition(|segment| segment.start <= position);
        }
    }

    pub(crate) fn new(session: SessionId) -> Self {
        Self {
            session,
            revision: 0,
            changes: SnapshotChanges::empty(),
            phase: PlaybackPhase::Idle,
            address_refused: false,
            output_refused: false,
            http_error: None,
            connection_lost: false,
            playlist_entry_id: None,
            title: None,
            tags: Arc::default(),
            path: None,
            position: Duration::ZERO,
            expected_position: Duration::ZERO,
            played_on: Duration::ZERO,
            duration: None,
            buffered_until: None,
            paused: false,
            buffering: false,
            buffering_percent: None,
            seeking: false,
            seekable: false,
            end_reached: false,
            volume: FULL_VOLUME,
            amplified: None,
            passthrough: false,
            amplifier_missing: false,
            muted: false,
            speed: 1.0,
            subtitle_delay: 0.0,
            subtitle_scale: 1.0,
            audio_delay: 0.0,
            tracks: Arc::from(Vec::new()),
            chapters: Arc::from(Vec::new()),
            current_chapter: None,
            markers: Arc::from(Vec::new()),
            segments: Arc::from(Vec::new()),
            video: None,
            audio_output: None,
            hardware_decoder: None,
            statistics: PlaybackStatistics::default(),
        }
    }

    pub fn volume_limit(&self) -> f64 {
        if self.passthrough || self.amplifier_missing {
            FULL_VOLUME
        } else {
            VOLUME_LIMIT
        }
    }

    pub(crate) fn set_amplified(&mut self, percent: Option<f64>) {
        self.amplified = percent;

        if let Some(percent) = percent {
            self.volume = percent.min(self.volume_limit());
        }
    }

    pub fn selected_track(&self, kind: TrackKind) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.kind == kind && track.is_selected)
    }

    pub fn tracks_of(&self, kind: TrackKind) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |track| track.kind == kind)
    }

    pub fn track(&self, id: TrackId, kind: TrackKind) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.id == id && track.kind == kind)
    }

    pub fn progress(&self) -> Option<f64> {
        let duration = self.duration?.as_secs_f64();
        (duration > 0.0).then(|| (self.position.as_secs_f64() / duration).clamp(0.0, 1.0))
    }

    pub fn shown_frame_rate(&self) -> Option<f64> {
        let runs = self.phase == PlaybackPhase::Ready && !self.paused;

        self.statistics
            .container_fps
            .filter(|_| runs)
            .map(|rate| rate * self.speed)
    }

    pub(crate) fn rebuild_segments(&mut self) {
        self.segments = Arc::from(seek_segments(
            self.duration.unwrap_or_default(),
            &self.chapters,
            &self.markers,
        ));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObservedProperty {
    Pause,
    TimePos,
    Duration,
    DemuxerCacheTime,
    PausedForCache,
    CacheBufferingState,
    Seeking,
    EofReached,
    Volume,
    Mute,
    Speed,
    TrackList,
    ChapterList,
    Chapter,
    CurrentAo,
    AudioDeviceList,
    VideoParams,
    ContainerFps,
    EstimatedDisplayFps,
    HwdecCurrent,
    MediaTitle,
    Path,
    SubDelay,
    AudioDelay,
    FrameDropCount,
    DecoderFrameDropCount,
    DelayedFrameCount,
    MistimedFrameCount,
    VideoBitrate,
    AudioBitrate,
    Metadata,
    Seekable,
    AudioFormat,
    SubScale,
}

impl ObservedProperty {
    pub(crate) const ALL: [Self; 34] = [
        Self::Pause,
        Self::TimePos,
        Self::Duration,
        Self::DemuxerCacheTime,
        Self::PausedForCache,
        Self::CacheBufferingState,
        Self::Seeking,
        Self::EofReached,
        Self::Volume,
        Self::Mute,
        Self::Speed,
        Self::TrackList,
        Self::ChapterList,
        Self::Chapter,
        Self::CurrentAo,
        Self::AudioDeviceList,
        Self::VideoParams,
        Self::ContainerFps,
        Self::EstimatedDisplayFps,
        Self::HwdecCurrent,
        Self::MediaTitle,
        Self::Path,
        Self::SubDelay,
        Self::AudioDelay,
        Self::FrameDropCount,
        Self::DecoderFrameDropCount,
        Self::DelayedFrameCount,
        Self::MistimedFrameCount,
        Self::VideoBitrate,
        Self::AudioBitrate,
        Self::Metadata,
        Self::Seekable,
        Self::AudioFormat,
        Self::SubScale,
    ];

    pub(crate) const USERDATA_BASE: u64 = 1 << 62;

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::TimePos => "time-pos",
            Self::Duration => "duration",
            Self::DemuxerCacheTime => "demuxer-cache-time",
            Self::PausedForCache => "paused-for-cache",
            Self::CacheBufferingState => "cache-buffering-state",
            Self::Seeking => "seeking",
            Self::EofReached => "eof-reached",
            Self::Volume => "volume",
            Self::Mute => "mute",
            Self::Speed => "speed",
            Self::TrackList => "track-list",
            Self::ChapterList => "chapter-list",
            Self::Chapter => "chapter",
            Self::CurrentAo => "current-ao",
            Self::AudioDeviceList => "audio-device-list",
            Self::VideoParams => "video-params",
            Self::ContainerFps => "container-fps",
            Self::EstimatedDisplayFps => "estimated-display-fps",
            Self::HwdecCurrent => "hwdec-current",
            Self::MediaTitle => "media-title",
            Self::Path => "path",
            Self::SubDelay => "sub-delay",
            Self::AudioDelay => "audio-delay",
            Self::FrameDropCount => "frame-drop-count",
            Self::DecoderFrameDropCount => "decoder-frame-drop-count",
            Self::DelayedFrameCount => "vo-delayed-frame-count",
            Self::MistimedFrameCount => "mistimed-frame-count",
            Self::VideoBitrate => "video-bitrate",
            Self::AudioBitrate => "audio-bitrate",
            Self::Metadata => "metadata",
            Self::Seekable => "seekable",
            Self::AudioFormat => "audio-params/format",
            Self::SubScale => "sub-scale",
        }
    }

    pub(crate) fn userdata(self) -> u64 {
        Self::USERDATA_BASE
            + Self::ALL
                .iter()
                .position(|candidate| *candidate == self)
                .unwrap_or_default() as u64
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|property| property.name() == name)
    }

    pub(crate) fn from_userdata(userdata: u64) -> Option<Self> {
        let index = userdata.checked_sub(Self::USERDATA_BASE)?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }
}

fn counter(value: &NodeValue) -> u64 {
    value
        .as_i64()
        .and_then(|count| u64::try_from(count).ok())
        .unwrap_or(0)
}

fn optional_text(value: &NodeValue) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn parse_video_params(value: &NodeValue) -> Option<VideoParams> {
    let dimension = |key: &str| {
        value
            .get(key)
            .and_then(NodeValue::as_i64)
            .and_then(|size| u32::try_from(size).ok())
    };
    let text = |key: &str| {
        value
            .get(key)
            .and_then(NodeValue::as_str)
            .map(str::to_owned)
    };

    let width = dimension("w")?;
    let height = dimension("h")?;
    let transfer = text("gamma");
    let dolby_vision_profile = value
        .get("dolby-vision-profile")
        .and_then(NodeValue::as_i64)
        .and_then(|profile| u8::try_from(profile).ok())
        .filter(|profile| *profile > 0);
    Some(VideoParams {
        width,
        height,
        display_width: dimension("dw").unwrap_or(width),
        display_height: dimension("dh").unwrap_or(height),
        pixel_format: text("pixelformat"),
        primaries: text("primaries"),
        colormatrix: text("colormatrix"),
        dynamic_range: DynamicRange::from_mpv(transfer.as_deref(), dolby_vision_profile),
        transfer,
        peak_nits: value.get("max-luma").and_then(NodeValue::as_f64),
    })
}

pub(crate) fn fold_property(
    snapshot: &mut PlayerSnapshot,
    property: ObservedProperty,
    value: &NodeValue,
) -> SnapshotChanges {
    match property {
        ObservedProperty::Pause => {
            snapshot.paused = value.as_bool().unwrap_or(false);
            SnapshotChanges::PAUSE
        }
        ObservedProperty::TimePos => {
            snapshot.moves_to(value.media_time().unwrap_or(snapshot.expected_position));
            SnapshotChanges::POSITION
        }
        ObservedProperty::Duration => {
            snapshot.duration = value.media_time();
            snapshot.rebuild_segments();
            SnapshotChanges::DURATION | SnapshotChanges::CHAPTERS
        }
        ObservedProperty::DemuxerCacheTime => {
            snapshot.buffered_until = value.media_time();
            SnapshotChanges::BUFFERING
        }
        ObservedProperty::PausedForCache => {
            snapshot.buffering = value.as_bool().unwrap_or(false);
            SnapshotChanges::BUFFERING
        }
        ObservedProperty::CacheBufferingState => {
            snapshot.buffering_percent = value
                .as_i64()
                .and_then(|percent| u8::try_from(percent.clamp(0, 100)).ok());
            SnapshotChanges::BUFFERING
        }
        ObservedProperty::Seeking => {
            snapshot.seeking = value.as_bool().unwrap_or(false);
            SnapshotChanges::SEEKING
        }
        ObservedProperty::EofReached => {
            snapshot.end_reached = value.as_bool().unwrap_or(false);
            if snapshot.end_reached && snapshot.phase == PlaybackPhase::Ready {
                snapshot.phase = PlaybackPhase::Ended;
                return SnapshotChanges::PHASE;
            }
            if !snapshot.end_reached && snapshot.phase == PlaybackPhase::Ended {
                snapshot.phase = PlaybackPhase::Ready;
                return SnapshotChanges::PHASE;
            }
            SnapshotChanges::empty()
        }
        ObservedProperty::Volume => {
            if snapshot.amplified.is_none() {
                snapshot.volume = value.as_f64().unwrap_or(snapshot.volume);
            }
            SnapshotChanges::VOLUME
        }
        ObservedProperty::AudioFormat => {
            snapshot.passthrough = value
                .as_str()
                .is_some_and(|format| format.starts_with("spdif"));
            snapshot.set_amplified(snapshot.amplified);
            SnapshotChanges::VOLUME
        }
        ObservedProperty::SubScale => {
            snapshot.subtitle_scale = value.as_f64().unwrap_or(1.0);
            SnapshotChanges::DELAYS
        }
        ObservedProperty::Mute => {
            snapshot.muted = value.as_bool().unwrap_or(false);
            SnapshotChanges::VOLUME
        }
        ObservedProperty::Speed => {
            snapshot.speed = value.as_f64().unwrap_or(1.0);
            SnapshotChanges::SPEED
        }
        ObservedProperty::TrackList => {
            snapshot.tracks = Arc::from(parse_track_list(value));
            SnapshotChanges::TRACKS
        }
        ObservedProperty::ChapterList => {
            snapshot.chapters = Arc::from(parse_chapters(value));
            snapshot.rebuild_segments();
            SnapshotChanges::CHAPTERS
        }
        ObservedProperty::Chapter => {
            if !snapshot.chapters.is_empty() {
                snapshot.current_chapter =
                    value.as_i64().and_then(|index| usize::try_from(index).ok());
            }
            SnapshotChanges::CHAPTERS
        }
        ObservedProperty::CurrentAo => {
            snapshot.audio_output = optional_text(value);
            SnapshotChanges::AUDIO_OUTPUT
        }
        ObservedProperty::AudioDeviceList => SnapshotChanges::AUDIO_OUTPUT,
        ObservedProperty::VideoParams => {
            snapshot.video = parse_video_params(value);
            SnapshotChanges::VIDEO
        }
        ObservedProperty::ContainerFps => {
            snapshot.statistics.container_fps = value.as_f64();
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::EstimatedDisplayFps => {
            snapshot.statistics.estimated_display_fps = value.as_f64();
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::HwdecCurrent => {
            snapshot.hardware_decoder = optional_text(value).filter(|name| name != "no");
            SnapshotChanges::VIDEO
        }
        ObservedProperty::MediaTitle => {
            snapshot.title = optional_text(value);
            SnapshotChanges::TITLE
        }
        ObservedProperty::Metadata => {
            let mut tags = MediaTags::default();

            if let NodeValue::Map(entries) = value {
                for (key, value) in entries {
                    if key.eq_ignore_ascii_case("title") {
                        tags.title = optional_text(value);
                    } else if key.eq_ignore_ascii_case("artist") {
                        tags.artist = optional_text(value);
                    } else if key.eq_ignore_ascii_case("album") {
                        tags.album = optional_text(value);
                    }
                }
            }

            snapshot.tags = Arc::new(tags);
            SnapshotChanges::TITLE
        }
        ObservedProperty::Seekable => {
            snapshot.seekable = value.as_bool().unwrap_or(false);
            SnapshotChanges::SEEKING
        }
        ObservedProperty::Path => {
            snapshot.path = optional_text(value);
            SnapshotChanges::TITLE
        }
        ObservedProperty::SubDelay => {
            snapshot.subtitle_delay = value.as_f64().unwrap_or(0.0);
            SnapshotChanges::DELAYS
        }
        ObservedProperty::AudioDelay => {
            snapshot.audio_delay = value.as_f64().unwrap_or(0.0);
            SnapshotChanges::DELAYS
        }
        ObservedProperty::FrameDropCount => {
            snapshot.statistics.dropped_frames = counter(value);
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::DecoderFrameDropCount => {
            snapshot.statistics.decoder_dropped_frames = counter(value);
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::DelayedFrameCount => {
            snapshot.statistics.delayed_frames = counter(value);
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::MistimedFrameCount => {
            snapshot.statistics.mistimed_frames = counter(value);
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::VideoBitrate => {
            snapshot.statistics.video_bitrate = value.as_f64();
            SnapshotChanges::STATISTICS
        }
        ObservedProperty::AudioBitrate => {
            snapshot.statistics.audio_bitrate = value.as_f64();
            SnapshotChanges::STATISTICS
        }
    }
}

type Watcher = Box<dyn Fn(SnapshotChanges) + Send + Sync>;

pub struct SnapshotCell {
    current: ArcSwap<PlayerSnapshot>,
    watcher: ArcSwapOption<Watcher>,
}

impl SnapshotCell {
    pub(crate) fn new(initial: PlayerSnapshot) -> Self {
        Self {
            current: ArcSwap::from_pointee(initial),
            watcher: ArcSwapOption::empty(),
        }
    }

    pub fn load(&self) -> Arc<PlayerSnapshot> {
        self.current.load_full()
    }

    pub fn watch(&self, watcher: impl Fn(SnapshotChanges) + Send + Sync + 'static) {
        self.watcher.store(Some(Arc::new(Box::new(watcher))));
    }

    pub(crate) fn publish(&self, snapshot: PlayerSnapshot) {
        let changes = snapshot.changes;

        self.current.store(Arc::new(snapshot));

        if let Some(watcher) = &*self.watcher.load() {
            watcher(changes);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use parking_lot::Mutex;

    use super::*;

    #[test]
    fn userdata_round_trips_for_every_property() {
        for property in ObservedProperty::ALL {
            assert_eq!(
                ObservedProperty::from_userdata(property.userdata()),
                Some(property)
            );
        }

        assert_eq!(ObservedProperty::from_userdata(5), None);
    }

    #[test]
    fn only_a_running_film_asks_for_a_frame_rate() {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.statistics.container_fps = Some(24.0);

        assert_eq!(snapshot.shown_frame_rate(), None);

        snapshot.phase = PlaybackPhase::Ready;

        assert_eq!(snapshot.shown_frame_rate(), Some(24.0));

        snapshot.speed = 1.5;

        assert_eq!(snapshot.shown_frame_rate(), Some(36.0));

        snapshot.paused = true;

        assert_eq!(snapshot.shown_frame_rate(), None);
    }

    #[test]
    fn eof_moves_between_ready_and_ended() {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.phase = PlaybackPhase::Ready;

        let ended = fold_property(
            &mut snapshot,
            ObservedProperty::EofReached,
            &NodeValue::Flag(true),
        );
        let phase_after_end = snapshot.phase;
        let resumed = fold_property(
            &mut snapshot,
            ObservedProperty::EofReached,
            &NodeValue::Flag(false),
        );

        assert_eq!(ended, SnapshotChanges::PHASE);
        assert_eq!(phase_after_end, PlaybackPhase::Ended);
        assert_eq!(resumed, SnapshotChanges::PHASE);
        assert_eq!(snapshot.phase, PlaybackPhase::Ready);
    }

    #[test]
    fn a_film_that_opens_stands_where_it_will_start() {
        let position_after = |snapshot: &mut PlayerSnapshot, value| {
            fold_property(snapshot, ObservedProperty::TimePos, &value);
            snapshot.position
        };
        let start = Duration::from_secs(39);

        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.opens_at(start);

        let left_over = position_after(&mut snapshot, NodeValue::Double(12.0));
        let opened = position_after(&mut snapshot, NodeValue::None);
        let playing = position_after(&mut snapshot, NodeValue::Double(40.0));

        assert_eq!(left_over, Duration::from_secs(12));
        assert_eq!(opened, start);
        assert_eq!(playing, Duration::from_secs(40));
    }

    fn film_that_lost_its_server(expected: u64, position: u64) -> PlayerSnapshot {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.duration = Some(Duration::from_secs(120));
        snapshot.http_error = Some(503);
        snapshot.expected_position = Duration::from_secs(expected);
        snapshot.position = Duration::from_secs(position);

        snapshot
    }

    #[test]
    fn a_film_that_finds_nothing_after_a_jump_breaks_off_where_it_was_sent() {
        for position in [120, 20] {
            let mut snapshot = film_that_lost_its_server(96, position);

            snapshot.phase = PlaybackPhase::Ended;

            assert_eq!(snapshot.settle(), SnapshotChanges::POSITION);
            assert_eq!(snapshot.position, Duration::from_secs(96));
            assert!(snapshot.is_cut_off());
        }
    }

    #[test]
    fn a_film_never_leaps_to_its_end_when_its_server_is_gone() {
        let mut snapshot = film_that_lost_its_server(96, 120);

        snapshot.phase = PlaybackPhase::Ready;

        assert_eq!(snapshot.settle(), SnapshotChanges::POSITION);
        assert_eq!(snapshot.position, Duration::from_secs(96));

        snapshot.position = Duration::from_secs(20);

        assert_eq!(snapshot.settle(), SnapshotChanges::empty());
        assert_eq!(snapshot.position, Duration::from_secs(20));
    }

    #[test]
    fn a_film_that_was_played_or_sent_to_its_end_has_ended() {
        let mut played = film_that_lost_its_server(100, 100);

        played.phase = PlaybackPhase::Ready;

        for second in 101..=120 {
            played.position = Duration::from_secs(second);
            played.settle();
        }

        played.phase = PlaybackPhase::Ended;
        played.settle();

        let mut sent = film_that_lost_its_server(118, 120);

        sent.phase = PlaybackPhase::Ended;
        sent.settle();

        for snapshot in [played, sent] {
            assert_eq!(snapshot.position, Duration::from_secs(120));
            assert!(snapshot.has_ended());
        }
    }

    fn plays(snapshot: &mut PlayerSnapshot, tenths: RangeInclusive<u32>) {
        snapshot.phase = PlaybackPhase::Ready;

        for tenth in tenths {
            let position = NodeValue::Double(f64::from(tenth) / 10.0);

            fold_property(snapshot, ObservedProperty::TimePos, &position);
            snapshot.settle();
        }
    }

    #[test]
    fn a_film_that_plays_on_after_a_jump_ends_at_its_end() {
        let mut snapshot = film_that_lost_its_server(40, 50);

        plays(&mut snapshot, 501..=1200);
        snapshot.phase = PlaybackPhase::Ended;
        snapshot.settle();

        assert_eq!(snapshot.position, Duration::from_secs(120));
        assert!(snapshot.has_ended());
    }

    #[test]
    fn a_film_keeps_the_place_it_was_sent_to_until_the_jump_begins() {
        let mut snapshot = film_that_lost_its_server(20, 20);

        plays(&mut snapshot, 201..=300);
        snapshot.heads_for(Duration::from_secs(96));
        plays(&mut snapshot, 301..=305);

        fold_property(
            &mut snapshot,
            ObservedProperty::TimePos,
            &NodeValue::Double(120.0),
        );
        snapshot.phase = PlaybackPhase::Ended;
        snapshot.settle();

        assert_eq!(snapshot.position, Duration::from_secs(96));
        assert!(snapshot.is_cut_off());
    }

    #[test]
    fn a_film_whose_length_is_wrong_ends_where_it_stops() {
        let mut snapshot = film_that_lost_its_server(20, 21);

        snapshot.http_error = None;
        snapshot.phase = PlaybackPhase::Ended;
        snapshot.settle();

        assert!(snapshot.has_ended());

        snapshot.connection_lost = true;

        assert!(snapshot.is_cut_off());
    }

    #[test]
    fn negative_and_missing_times_clamp_to_zero() {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        fold_property(
            &mut snapshot,
            ObservedProperty::TimePos,
            &NodeValue::Double(-0.04),
        );

        let clamped = snapshot.position;

        fold_property(&mut snapshot, ObservedProperty::Duration, &NodeValue::None);

        for time in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
            fold_property(
                &mut snapshot,
                ObservedProperty::Duration,
                &NodeValue::Double(time),
            );

            assert_eq!(snapshot.duration, None);
        }

        assert_eq!(clamped, Duration::ZERO);
        assert_eq!(snapshot.duration, None);
    }

    #[test]
    fn video_params_detect_hdr_transfer() {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));
        let params = NodeValue::Map(vec![
            ("w".into(), NodeValue::Int(3840)),
            ("h".into(), NodeValue::Int(2160)),
            ("gamma".into(), NodeValue::String("pq".into())),
        ]);

        fold_property(&mut snapshot, ObservedProperty::VideoParams, &params);

        let video = snapshot.video.unwrap();

        assert_eq!((video.width, video.height), (3840, 2160));
        assert_eq!(video.dynamic_range, DynamicRange::Hdr10);
    }

    #[test]
    fn a_watcher_finds_the_snapshot_that_it_is_told_about() {
        let cell = Arc::new(SnapshotCell::new(PlayerSnapshot::new(SessionId(1))));
        let seen = Arc::new(Mutex::new(Vec::new()));

        let (noted, watched) = (Arc::clone(&seen), Arc::downgrade(&cell));

        cell.watch(move |changes| {
            let paused = watched.upgrade().unwrap().load().paused;

            noted.lock().push((changes, paused));
        });
        cell.publish(PlayerSnapshot {
            changes: SnapshotChanges::PAUSE,
            paused: true,
            ..PlayerSnapshot::new(SessionId(1))
        });

        assert_eq!(*seen.lock(), [(SnapshotChanges::PAUSE, true)]);
    }

    #[test]
    fn change_sets_combine() {
        let mut changes = SnapshotChanges::empty();

        changes.insert(SnapshotChanges::POSITION | SnapshotChanges::PAUSE);

        assert!(changes.contains(SnapshotChanges::PAUSE));
        assert!(changes.intersects(SnapshotChanges::POSITION | SnapshotChanges::TRACKS));
        assert!(!changes.contains(SnapshotChanges::TRACKS));
    }
}
