use std::{path::PathBuf, time::Duration};

use crate::{
    display::{DisplayDecision, DolbyVisionMode, HdrMode},
    error::PlayerError,
    loudness::{self, FULL_VOLUME},
    markers::{Marker, active_marker, next_segment_start, previous_segment_start},
    media::{ExternalSubtitle, LoadMode, MediaSource},
    mpv::PropertyValue,
    profile::KEEP_OUTPUT_AWAKE,
    snapshot::PlayerSnapshot,
    tracks::{TrackChoice, TrackId, TrackKind, TrackPlan, TrackSelection},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeekTarget {
    Absolute(Duration),
    Relative(f64),
    Percent(f64),
}

impl SeekTarget {
    fn position_in(self, snapshot: &PlayerSnapshot) -> Duration {
        let seconds = match self {
            Self::Absolute(position) => return position,
            Self::Relative(delta) => snapshot.heading_for().as_secs_f64() + delta,
            Self::Percent(percent) => {
                snapshot.duration.unwrap_or_default().as_secs_f64() * percent.clamp(0.0, 100.0)
                    / 100.0
            }
        };

        Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeekMode {
    Exact,
    Keyframe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackTarget {
    Track(TrackId),
    Off,
    Auto,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderPreset {
    pub name: String,
    pub shaders: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoFit {
    #[default]
    Fit,
    Fill,
    Stretch,
    Original,
}

impl VideoFit {
    pub const ALL: [Self; 4] = [Self::Fit, Self::Fill, Self::Stretch, Self::Original];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Fill => "Fill",
            Self::Stretch => "Stretch",
            Self::Original => "Original size",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Fit => "Whole picture, bars where needed",
            Self::Fill => "Fills the screen, crops the edges",
            Self::Stretch => "Fills the screen, distorts the shape",
            Self::Original => "Native resolution, unscaled",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoMargins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerCommand {
    Load {
        media: MediaSource,
        mode: LoadMode,
    },
    Play,
    Pause,
    TogglePause,
    Stop,
    ClearPlaylist,
    Seek {
        target: SeekTarget,
        mode: SeekMode,
    },
    FrameStep,
    FrameBackStep,
    SetVolume(f64),
    AdjustVolume(f64),
    SetMute(bool),
    ToggleMute,
    SetSpeed(f64),
    AdjustSpeed(f64),
    SelectTrack {
        kind: TrackKind,
        target: TrackTarget,
    },
    CycleTrack(TrackKind),
    ApplyTrackSelection(TrackSelection),
    SetSubtitleDelay(f64),
    SetSubtitleScale(f64),
    LiftSubtitles(f64),
    SetAudioDelay(f64),
    SetZoom(f64),
    SetVideoFit(VideoFit),
    SetHdrMode(HdrMode),
    SetDolbyVisionMode(DolbyVisionMode),
    ApplyDisplayDecision(DisplayDecision),
    ApplyShaderPreset(Option<ShaderPreset>),
    SetMarkers(Vec<Marker>),
    SkipMarker,
    NextChapter,
    PreviousChapter,
    SeekChapter(usize),
    SetVideoMargins(VideoMargins),
    AddSubtitle(ExternalSubtitle),
    Screenshot {
        path: PathBuf,
        include_subtitles: bool,
    },
    ReloadAudioOutput,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MpvOp {
    Command {
        args: Vec<String>,
        tolerate_failure: bool,
    },
    Set {
        name: String,
        value: PropertyValue,
    },
}

impl MpvOp {
    fn command(args: &[&str]) -> Self {
        Self::Command {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            tolerate_failure: false,
        }
    }

    fn tolerant(args: &[&str]) -> Self {
        Self::Command {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            tolerate_failure: true,
        }
    }

    fn set(name: &str, value: PropertyValue) -> Self {
        Self::Set {
            name: name.to_owned(),
            value,
        }
    }

    pub(crate) fn label(&self) -> String {
        match self {
            Self::Command { args, .. } => args.first().cloned().unwrap_or_default(),
            Self::Set { name, .. } => name.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LocalUpdate {
    Markers(Vec<Marker>),
    Loading {
        start: Duration,
        markers: Vec<Marker>,
        side_files: Vec<ExternalSubtitle>,
        tracks: Option<Box<TrackPlan>>,
    },
    Loudness(Option<f64>),
    Jump(Duration),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CommandPlan {
    pub(crate) ops: Vec<MpvOp>,
    pub(crate) local: Option<LocalUpdate>,
}

impl CommandPlan {
    fn ops(ops: Vec<MpvOp>) -> Self {
        Self { ops, local: None }
    }

    fn jump(position: Duration) -> Self {
        Self {
            ops: vec![seek_to(position)],
            local: Some(LocalUpdate::Jump(position)),
        }
    }
}

fn seconds_arg(value: f64) -> String {
    format!("{value:.6}")
}

fn seek_to(position: Duration) -> MpvOp {
    MpvOp::command(&[
        "seek",
        &seconds_arg(position.as_secs_f64()),
        "absolute+exact",
    ])
}

fn track_value(target: TrackTarget) -> PropertyValue {
    match target {
        TrackTarget::Track(id) => PropertyValue::Int(id.0),
        TrackTarget::Off => PropertyValue::String("no".into()),
        TrackTarget::Auto => PropertyValue::String("auto".into()),
    }
}

fn chosen_track(choice: TrackChoice) -> Option<PropertyValue> {
    match choice {
        TrackChoice::Keep => None,
        TrackChoice::Select(id) => Some(track_value(TrackTarget::Track(id))),
        TrackChoice::Off => Some(track_value(TrackTarget::Off)),
    }
}

fn choice_op(kind: TrackKind, choice: TrackChoice) -> Option<MpvOp> {
    chosen_track(choice).map(|track| MpvOp::set(kind.selector_property(), track))
}

pub(crate) fn first_tracks(selection: TrackSelection) -> CommandPlan {
    let ops = [
        (TrackKind::Audio, selection.audio),
        (TrackKind::Subtitle, selection.subtitle),
    ]
    .into_iter()
    .filter_map(|(kind, choice)| {
        let name = format!("file-local-options/{}", kind.selector_property());

        chosen_track(choice).map(|track| MpvOp::set(&name, track))
    })
    .collect();

    CommandPlan::ops(ops)
}

pub(crate) const SPEED_RANGE: (f64, f64) = (0.25, 4.0);
pub const SUBTITLE_SCALE_RANGE: (f64, f64) = (0.5, 2.0);
const DOLBY_VISION_FILTER_LABEL: &str = "@akaru-dv";

fn volume_plan(volume: f64, snapshot: &PlayerSnapshot) -> CommandPlan {
    let target = volume.clamp(0.0, snapshot.volume_limit());
    let amplified = (target > FULL_VOLUME).then_some(target);

    let level = MpvOp::set("volume", PropertyValue::Double(target.min(FULL_VOLUME)));
    let ops = match (snapshot.amplified, amplified) {
        (None, None) => vec![level],
        (None, Some(percent)) => vec![
            level,
            MpvOp::command(&["af", "add", &loudness::filter(percent)]),
        ],
        (Some(_), Some(percent)) => vec![amplify(percent)],
        (Some(_), None) => vec![
            MpvOp::tolerant(&["af", "remove", loudness::FILTER_LABEL]),
            level,
        ],
    };

    CommandPlan {
        ops,
        local: Some(LocalUpdate::Loudness(amplified)),
    }
}

pub(crate) fn amplify(percent: f64) -> MpvOp {
    MpvOp::tolerant(&[
        "af-command",
        loudness::FILTER_NAME,
        "volume",
        &loudness::glide(percent),
        loudness::GAIN_STAGE,
    ])
}

fn restarts_sound(command: &PlayerCommand) -> bool {
    match command {
        PlayerCommand::Load { .. }
        | PlayerCommand::Seek { .. }
        | PlayerCommand::FrameBackStep
        | PlayerCommand::SkipMarker
        | PlayerCommand::NextChapter
        | PlayerCommand::PreviousChapter
        | PlayerCommand::SeekChapter(_)
        | PlayerCommand::ReloadAudioOutput => true,
        PlayerCommand::SelectTrack { kind, .. } | PlayerCommand::CycleTrack(kind) => {
            *kind == TrackKind::Audio
        }
        PlayerCommand::ApplyTrackSelection(selection) => selection.audio != TrackChoice::Keep,
        _ => false,
    }
}

pub(crate) fn compile(
    command: &PlayerCommand,
    snapshot: &PlayerSnapshot,
) -> Result<CommandPlan, PlayerError> {
    let mut plan = compile_alone(command, snapshot)?;

    if let Some(percent) = snapshot.amplified
        && restarts_sound(command)
    {
        plan.ops.insert(
            0,
            MpvOp::tolerant(&["af", "add", &loudness::filter(percent)]),
        );
    }

    Ok(plan)
}

fn next_audio(snapshot: &PlayerSnapshot) -> Option<TrackId> {
    let tracks: Vec<_> = snapshot.tracks_of(TrackKind::Audio).collect();
    let selected = tracks.iter().position(|track| track.is_selected);

    let next = selected.map_or(0, |index| (index + 1) % tracks.len());

    (selected != Some(next))
        .then(|| tracks.get(next).map(|track| track.id))
        .flatten()
}

fn compile_alone(
    command: &PlayerCommand,
    snapshot: &PlayerSnapshot,
) -> Result<CommandPlan, PlayerError> {
    let plan = match command {
        PlayerCommand::Load { media, mode } => CommandPlan {
            ops: vec![MpvOp::Command {
                args: media.loadfile_args(*mode),
                tolerate_failure: false,
            }],
            local: (*mode == LoadMode::Replace).then(|| LocalUpdate::Loading {
                start: media.start.unwrap_or_default(),
                markers: media.markers.clone(),
                side_files: media.external_subtitles.clone(),
                tracks: media.tracks.clone(),
            }),
        },
        PlayerCommand::Play => {
            CommandPlan::ops(vec![MpvOp::set("pause", PropertyValue::Flag(false))])
        }
        PlayerCommand::Pause => {
            CommandPlan::ops(vec![MpvOp::set("pause", PropertyValue::Flag(true))])
        }
        PlayerCommand::TogglePause => CommandPlan::ops(vec![MpvOp::command(&["cycle", "pause"])]),
        PlayerCommand::Stop => CommandPlan::ops(vec![MpvOp::command(&["stop"])]),
        PlayerCommand::ClearPlaylist => CommandPlan::ops(vec![MpvOp::command(&["playlist-clear"])]),
        PlayerCommand::Seek { target, mode } => {
            let (value, reference) = match target {
                SeekTarget::Absolute(position) => (position.as_secs_f64(), "absolute"),
                SeekTarget::Relative(delta) => (*delta, "relative"),
                SeekTarget::Percent(percent) => (percent.clamp(0.0, 100.0), "absolute-percent"),
            };
            let precision = match mode {
                SeekMode::Exact => "exact",
                SeekMode::Keyframe => "keyframes",
            };
            CommandPlan {
                ops: vec![MpvOp::command(&[
                    "seek",
                    &seconds_arg(value),
                    &format!("{reference}+{precision}"),
                ])],
                local: Some(LocalUpdate::Jump(target.position_in(snapshot))),
            }
        }
        PlayerCommand::FrameStep => CommandPlan::ops(vec![MpvOp::command(&["frame-step"])]),
        PlayerCommand::FrameBackStep => {
            CommandPlan::ops(vec![MpvOp::command(&["frame-back-step"])])
        }
        PlayerCommand::SetVolume(volume) => volume_plan(*volume, snapshot),
        PlayerCommand::AdjustVolume(delta) => {
            let target = snapshot.volume + delta;

            volume_plan(
                if snapshot.volume > FULL_VOLUME {
                    target
                } else {
                    target.min(FULL_VOLUME)
                },
                snapshot,
            )
        }
        PlayerCommand::SetMute(muted) => {
            CommandPlan::ops(vec![MpvOp::set("mute", PropertyValue::Flag(*muted))])
        }
        PlayerCommand::ToggleMute => CommandPlan::ops(vec![MpvOp::command(&["cycle", "mute"])]),
        PlayerCommand::SetSpeed(speed) => CommandPlan::ops(vec![MpvOp::set(
            "speed",
            PropertyValue::Double(speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1)),
        )]),
        PlayerCommand::AdjustSpeed(delta) => {
            let target = ((snapshot.speed + delta) * 100.0).round() / 100.0;
            CommandPlan::ops(vec![MpvOp::set(
                "speed",
                PropertyValue::Double(target.clamp(SPEED_RANGE.0, SPEED_RANGE.1)),
            )])
        }
        PlayerCommand::SelectTrack { kind, target } => CommandPlan::ops(vec![MpvOp::set(
            kind.selector_property(),
            track_value(*target),
        )]),
        PlayerCommand::CycleTrack(TrackKind::Audio) => CommandPlan::ops(
            next_audio(snapshot)
                .map(|id| {
                    MpvOp::set(
                        TrackKind::Audio.selector_property(),
                        track_value(TrackTarget::Track(id)),
                    )
                })
                .into_iter()
                .collect(),
        ),
        PlayerCommand::CycleTrack(kind) => {
            CommandPlan::ops(vec![MpvOp::command(&["cycle", kind.selector_property()])])
        }
        PlayerCommand::ApplyTrackSelection(selection) => CommandPlan::ops(
            [
                choice_op(TrackKind::Audio, selection.audio),
                choice_op(TrackKind::Subtitle, selection.subtitle),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        PlayerCommand::SetSubtitleDelay(seconds) => CommandPlan::ops(vec![MpvOp::set(
            "sub-delay",
            PropertyValue::Double(*seconds),
        )]),
        PlayerCommand::LiftSubtitles(share) => CommandPlan::ops(vec![MpvOp::set(
            "sub-pos",
            PropertyValue::Double(100.0 * (1.0 - share.clamp(0.0, 1.0))),
        )]),
        PlayerCommand::SetSubtitleScale(scale) => CommandPlan::ops(vec![MpvOp::set(
            "sub-scale",
            PropertyValue::Double(scale.clamp(SUBTITLE_SCALE_RANGE.0, SUBTITLE_SCALE_RANGE.1)),
        )]),
        PlayerCommand::SetAudioDelay(seconds) => CommandPlan::ops(vec![MpvOp::set(
            "audio-delay",
            PropertyValue::Double(*seconds),
        )]),
        PlayerCommand::SetZoom(zoom) => {
            CommandPlan::ops(vec![MpvOp::set("video-zoom", PropertyValue::Double(*zoom))])
        }
        PlayerCommand::SetVideoFit(fit) => {
            let (keep_aspect, panscan, unscaled) = match fit {
                VideoFit::Fit => (true, 0.0, false),
                VideoFit::Fill => (true, 1.0, false),
                VideoFit::Stretch => (false, 0.0, false),
                VideoFit::Original => (true, 0.0, true),
            };
            CommandPlan::ops(vec![
                MpvOp::set("keepaspect", PropertyValue::Flag(keep_aspect)),
                MpvOp::set("panscan", PropertyValue::Double(panscan)),
                MpvOp::set("video-unscaled", PropertyValue::Flag(unscaled)),
            ])
        }
        PlayerCommand::SetHdrMode(mode) => {
            let hint = match mode {
                HdrMode::Auto => "auto",
                HdrMode::On => "yes",
                HdrMode::Off => "no",
            };
            CommandPlan::ops(vec![MpvOp::set(
                "target-colorspace-hint",
                PropertyValue::String(hint.into()),
            )])
        }
        PlayerCommand::SetDolbyVisionMode(mode) => {
            let remove = MpvOp::tolerant(&["vf", "remove", DOLBY_VISION_FILTER_LABEL]);
            let strip = MpvOp::command(&[
                "vf",
                "add",
                &format!("{DOLBY_VISION_FILTER_LABEL}:format=dolbyvision=no"),
            ]);

            let ops = match mode {
                DolbyVisionMode::Auto | DolbyVisionMode::Passthrough => vec![remove],
                DolbyVisionMode::ConvertToHdr10 => vec![remove, strip],
                DolbyVisionMode::ToneMapToSdr => vec![
                    remove,
                    strip,
                    MpvOp::set("target-colorspace-hint", PropertyValue::String("no".into())),
                ],
            };
            CommandPlan::ops(ops)
        }
        PlayerCommand::ApplyDisplayDecision(decision) => CommandPlan::ops(
            decision
                .properties()
                .into_iter()
                .map(|(name, value)| MpvOp::set(name, value))
                .collect(),
        ),
        PlayerCommand::ApplyShaderPreset(preset) => {
            let paths = preset
                .iter()
                .flat_map(|preset| &preset.shaders)
                .map(|path| {
                    path.to_str()
                        .map(str::to_owned)
                        .ok_or_else(|| PlayerError::ShaderPath(path.clone()))
                })
                .collect::<Result<_, _>>()?;

            CommandPlan::ops(vec![MpvOp::set(
                "glsl-shaders",
                PropertyValue::StringList(paths),
            )])
        }
        PlayerCommand::SetMarkers(markers) => CommandPlan {
            ops: Vec::new(),
            local: Some(LocalUpdate::Markers(markers.clone())),
        },
        PlayerCommand::SkipMarker => {
            let marker = active_marker(&snapshot.markers, snapshot.position)
                .ok_or(PlayerError::NoActiveMarker)?;
            CommandPlan::jump(marker.end)
        }
        PlayerCommand::NextChapter => {
            let next = next_segment_start(&snapshot.segments, snapshot.position)
                .ok_or(PlayerError::NoNextChapter)?;
            CommandPlan::jump(next)
        }
        PlayerCommand::PreviousChapter => CommandPlan::jump(previous_segment_start(
            &snapshot.segments,
            snapshot.position,
        )),
        PlayerCommand::SeekChapter(index) => {
            let segment = snapshot
                .segments
                .get(*index)
                .ok_or(PlayerError::ChapterOutOfRange(*index))?;
            CommandPlan::jump(segment.start)
        }
        PlayerCommand::SetVideoMargins(margins) => CommandPlan::ops(vec![
            MpvOp::set(
                "video-margin-ratio-left",
                PropertyValue::Double(margins.left.clamp(0.0, 1.0)),
            ),
            MpvOp::set(
                "video-margin-ratio-right",
                PropertyValue::Double(margins.right.clamp(0.0, 1.0)),
            ),
            MpvOp::set(
                "video-margin-ratio-top",
                PropertyValue::Double(margins.top.clamp(0.0, 1.0)),
            ),
            MpvOp::set(
                "video-margin-ratio-bottom",
                PropertyValue::Double(margins.bottom.clamp(0.0, 1.0)),
            ),
        ]),
        PlayerCommand::AddSubtitle(subtitle) => CommandPlan::ops(vec![subtitle_op(subtitle)]),
        PlayerCommand::Screenshot {
            path,
            include_subtitles,
        } => {
            let target = path
                .to_str()
                .ok_or_else(|| PlayerError::ScreenshotPath(path.clone()))?;
            let flags = if *include_subtitles {
                "subtitles"
            } else {
                "video"
            };
            CommandPlan::ops(vec![MpvOp::command(&["screenshot-to-file", target, flags])])
        }
        PlayerCommand::ReloadAudioOutput => CommandPlan::ops(vec![MpvOp::command(&["ao-reload"])]),
    };
    Ok(plan)
}

pub(crate) fn release_output() -> CommandPlan {
    CommandPlan::ops(vec![
        MpvOp::set(KEEP_OUTPUT_AWAKE, PropertyValue::Flag(false)),
        MpvOp::tolerant(&["ao-reload"]),
    ])
}

pub(crate) fn reopen_output() -> CommandPlan {
    CommandPlan::ops(vec![
        MpvOp::set(KEEP_OUTPUT_AWAKE, PropertyValue::Flag(true)),
        MpvOp::tolerant(&["ao-reload"]),
    ])
}

pub(crate) fn wake_output() -> CommandPlan {
    let mut plan = reopen_output();

    plan.ops
        .push(MpvOp::tolerant(&["seek", "0", "relative+exact"]));
    plan
}

pub(crate) const ADD_SUBTITLE: &str = "sub-add";

pub(crate) fn subtitle_op(subtitle: &ExternalSubtitle) -> MpvOp {
    let flag = if subtitle.shown { "select" } else { "auto" };
    let mut args = vec![
        ADD_SUBTITLE.to_owned(),
        subtitle.uri.clone(),
        flag.to_owned(),
    ];

    if subtitle.title.is_some() || subtitle.language.is_some() {
        args.push(subtitle.title.clone().unwrap_or_default());
    }
    if let Some(language) = &subtitle.language {
        args.push(language.clone());
    }
    MpvOp::Command {
        args,
        tolerate_failure: false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        markers::{Chapter, MarkerKind},
        snapshot::SessionId,
        tracks::Track,
    };

    fn snapshot_at(position: u64) -> PlayerSnapshot {
        let mut snapshot = PlayerSnapshot::new(SessionId(1));

        snapshot.position = Duration::from_secs(position);
        snapshot.duration = Some(Duration::from_secs(1400));
        snapshot.markers = Arc::from(vec![Marker::new(
            MarkerKind::Intro,
            Duration::from_secs(30),
            Duration::from_secs(120),
        )]);
        snapshot.rebuild_segments();
        snapshot
    }

    fn args(plan: &CommandPlan) -> Vec<Vec<String>> {
        plan.ops
            .iter()
            .filter_map(|op| match op {
                MpvOp::Command { args, .. } => Some(args.clone()),
                MpvOp::Set { .. } => None,
            })
            .collect()
    }

    #[test]
    fn seek_formats_typed_flags() {
        let plan = compile(
            &PlayerCommand::Seek {
                target: SeekTarget::Relative(-2.0),
                mode: SeekMode::Exact,
            },
            &snapshot_at(10),
        )
        .unwrap();

        assert_eq!(args(&plan), [["seek", "-2.000000", "relative+exact"]]);
        assert_eq!(plan.local, Some(LocalUpdate::Jump(Duration::from_secs(8))));
    }

    #[test]
    fn a_jump_says_where_it_leads() {
        let mut snapshot = snapshot_at(10);
        let leads_to = |target, snapshot: &PlayerSnapshot| {
            let plan = compile(
                &PlayerCommand::Seek {
                    target,
                    mode: SeekMode::Exact,
                },
                snapshot,
            )
            .unwrap();

            match plan.local {
                Some(LocalUpdate::Jump(position)) => position.as_secs(),
                other => panic!("{other:?}"),
            }
        };

        assert_eq!(leads_to(SeekTarget::Percent(50.0), &snapshot), 700);
        assert_eq!(leads_to(SeekTarget::Relative(-30.0), &snapshot), 0);
        assert_eq!(
            leads_to(SeekTarget::Absolute(Duration::from_secs(96)), &snapshot),
            96
        );

        snapshot.seeking = true;
        snapshot.expected_position = Duration::from_secs(96);

        assert_eq!(leads_to(SeekTarget::Relative(10.0), &snapshot), 106);

        let chapter = compile(&PlayerCommand::SeekChapter(1), &snapshot).unwrap();

        assert_eq!(
            chapter.local,
            Some(LocalUpdate::Jump(Duration::from_secs(30)))
        );
    }

    #[test]
    fn lifted_subtitles_leave_a_share_of_the_picture_free() {
        let place = |share: f64| {
            let plan = compile(&PlayerCommand::LiftSubtitles(share), &snapshot_at(10)).unwrap();

            match &plan.ops[..] {
                [MpvOp::Set { name, value, .. }] => (name.clone(), value.clone()),
                other => panic!("{other:?}"),
            }
        };

        assert_eq!(place(0.0), ("sub-pos".into(), PropertyValue::Double(100.0)));
        assert_eq!(place(0.25), ("sub-pos".into(), PropertyValue::Double(75.0)));
        assert_eq!(place(7.0), ("sub-pos".into(), PropertyValue::Double(0.0)));
    }

    #[test]
    fn skip_marker_seeks_to_the_marker_end() {
        let inside = compile(&PlayerCommand::SkipMarker, &snapshot_at(45)).unwrap();
        let outside = compile(&PlayerCommand::SkipMarker, &snapshot_at(200));

        assert_eq!(args(&inside), [["seek", "120.000000", "absolute+exact"]]);
        assert!(matches!(outside, Err(PlayerError::NoActiveMarker)));
    }

    #[test]
    fn chapter_navigation_uses_markers_when_the_file_has_no_chapters() {
        let next = compile(&PlayerCommand::NextChapter, &snapshot_at(10)).unwrap();

        assert_eq!(args(&next), [["seek", "30.000000", "absolute+exact"]]);
    }

    #[test]
    fn chapter_navigation_prefers_real_chapters() {
        let mut snapshot = snapshot_at(10);

        snapshot.chapters = Arc::from(vec![
            Chapter {
                index: 0,
                title: None,
                start: Duration::ZERO,
            },
            Chapter {
                index: 1,
                title: None,
                start: Duration::from_secs(600),
            },
        ]);
        snapshot.rebuild_segments();

        let next = compile(&PlayerCommand::NextChapter, &snapshot).unwrap();

        assert_eq!(args(&next), [["seek", "600.000000", "absolute+exact"]]);
    }

    #[test]
    fn each_video_fit_sets_aspect_crop_and_scaling_together() {
        let snapshot = snapshot_at(0);
        let plan = |fit| {
            compile(&PlayerCommand::SetVideoFit(fit), &snapshot)
                .unwrap()
                .ops
        };

        assert_eq!(
            plan(VideoFit::Fill),
            [
                MpvOp::set("keepaspect", PropertyValue::Flag(true)),
                MpvOp::set("panscan", PropertyValue::Double(1.0)),
                MpvOp::set("video-unscaled", PropertyValue::Flag(false)),
            ]
        );
        assert_eq!(
            plan(VideoFit::Stretch)[0],
            MpvOp::set("keepaspect", PropertyValue::Flag(false))
        );
        assert_eq!(
            plan(VideoFit::Original)[2],
            MpvOp::set("video-unscaled", PropertyValue::Flag(true))
        );
        assert_eq!(
            plan(VideoFit::Fit)[1],
            MpvOp::set("panscan", PropertyValue::Double(0.0))
        );
    }

    #[test]
    fn speed_and_volume_are_clamped() {
        let mut snapshot = snapshot_at(0);

        snapshot.speed = 3.95;
        snapshot.volume = 98.0;

        let speed = compile(&PlayerCommand::AdjustSpeed(0.1), &snapshot).unwrap();
        let volume = compile(&PlayerCommand::AdjustVolume(5.0), &snapshot).unwrap();

        assert_eq!(speed.ops, [MpvOp::set("speed", PropertyValue::Double(4.0))]);
        assert_eq!(
            volume.ops,
            [MpvOp::set("volume", PropertyValue::Double(100.0))]
        );
    }

    #[test]
    fn full_volume_never_adds_a_filter() {
        let snapshot = snapshot_at(0);

        for volume in [0.0, 55.0, 100.0] {
            let plan = compile(&PlayerCommand::SetVolume(volume), &snapshot).unwrap();

            assert_eq!(
                plan.ops,
                [MpvOp::set("volume", PropertyValue::Double(volume))]
            );
        }

        assert_eq!(
            compile(&PlayerCommand::Play, &snapshot).unwrap().ops.len(),
            1
        );
    }

    #[test]
    fn louder_sound_adds_one_filter_changes_it_in_place_and_removes_it() {
        let mut snapshot = snapshot_at(10);

        let added = compile(&PlayerCommand::SetVolume(120.0), &snapshot).unwrap();

        assert_eq!(args(&added), [["af", "add", &loudness::filter(120.0)]]);
        assert_eq!(added.local, Some(LocalUpdate::Loudness(Some(120.0))));

        snapshot.set_amplified(Some(120.0));

        let louder = compile(&PlayerCommand::AdjustVolume(90.0), &snapshot).unwrap();
        let seek = compile(&PlayerCommand::SkipMarker, &{
            let mut inside = snapshot.clone();

            inside.position = Duration::from_secs(45);
            inside
        })
        .unwrap();
        let subtitle = compile(&PlayerCommand::CycleTrack(TrackKind::Subtitle), &snapshot).unwrap();
        let normal = compile(&PlayerCommand::SetVolume(100.0), &snapshot).unwrap();

        assert_eq!(louder.ops, [amplify(150.0)]);
        assert_eq!(args(&seek)[0], ["af", "add", &loudness::filter(120.0)]);
        assert_eq!(args(&seek)[1][0], "seek");
        assert_eq!(args(&subtitle).len(), 1);
        assert_eq!(args(&normal), [["af", "remove", "@akaru-loudness"]]);
        assert_eq!(normal.local, Some(LocalUpdate::Loudness(None)));
    }

    #[test]
    fn the_next_sound_is_always_a_sound() {
        let track = |id, is_selected| Track {
            id: TrackId(id),
            demux_index: None,
            kind: TrackKind::Audio,
            title: None,
            language: None,
            codec: None,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_selected,
            hearing_impaired: false,
            is_album_art: false,
            external_uri: None,
            channels: None,
            width: None,
            height: None,
            frame_rate: None,
            rotation: 0,
        };

        for (selected, expected) in [
            (&[true, false][..], Some(2)),
            (&[false, true], Some(1)),
            (&[false, false], Some(1)),
            (&[true], None),
            (&[], None),
        ] {
            let mut snapshot = snapshot_at(0);

            snapshot.tracks = selected
                .iter()
                .zip(1..)
                .map(|(&selected, id)| track(id, selected))
                .collect();

            let plan = compile(&PlayerCommand::CycleTrack(TrackKind::Audio), &snapshot).unwrap();
            let wanted: Vec<_> = expected
                .map(|id| MpvOp::set("aid", track_value(TrackTarget::Track(TrackId(id)))))
                .into_iter()
                .collect();

            assert_eq!(plan.ops, wanted);
        }
    }

    #[test]
    fn passthrough_sound_stays_at_full_volume() {
        let mut snapshot = snapshot_at(0);

        snapshot.set_amplified(Some(130.0));
        snapshot.passthrough = true;
        snapshot.set_amplified(Some(130.0));

        assert_eq!(snapshot.volume, 100.0);
        assert_eq!(snapshot.volume_limit(), 100.0);

        let plan = compile(&PlayerCommand::SetVolume(140.0), &snapshot).unwrap();

        assert_eq!(plan.local, Some(LocalUpdate::Loudness(None)));
    }

    #[test]
    fn track_selection_skips_kept_tracks() {
        let selection = TrackSelection {
            audio: TrackChoice::Keep,
            subtitle: TrackChoice::Off,
        };

        let plan = compile(
            &PlayerCommand::ApplyTrackSelection(selection),
            &snapshot_at(0),
        )
        .unwrap();

        assert_eq!(
            plan.ops,
            [MpvOp::set("sid", PropertyValue::String("no".into()))]
        );
    }

    #[test]
    fn markers_are_a_local_update() {
        let plan = compile(&PlayerCommand::SetMarkers(Vec::new()), &snapshot_at(0)).unwrap();

        assert!(plan.ops.is_empty());
        assert_eq!(plan.local, Some(LocalUpdate::Markers(Vec::new())));
    }
}
