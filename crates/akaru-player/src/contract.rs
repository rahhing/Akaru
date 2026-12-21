#[cfg(not(target_os = "ios"))]
use std::process::Command;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use crate::{
    command::{PlayerCommand, SeekMode, SeekTarget, TrackTarget},
    error::PlayerError,
    events::{LogSeverity, PlayerEvent},
    markers::{Marker, MarkerKind},
    media::MediaSource,
    mpv::{EndFileReason, NodeValue},
    profile::StartupProfile,
    session::{PlayerSession, SessionConfig},
    snapshot::{PlaybackPhase, PlayerSnapshot},
    tracks::{SubtitleMode, TrackId, TrackKind, TrackPreferences},
};

pub const CLIP_SECONDS: u64 = 10;
pub const CHAPTER_STARTS: [u64; 3] = [0, 3, 7];
const WAIT: Duration = Duration::from_secs(10);
const COMMAND_WAIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(5);

#[derive(Debug, thiserror::Error)]
pub enum ClipError {
    #[error("creating the clip directory failed: {0}")]
    Directory(io::Error),
    #[error("writing {path} failed: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("running ffmpeg failed: {0}")]
    Spawn(io::Error),
    #[error("ffmpeg exited with {status} while creating {path}")]
    Encode {
        path: PathBuf,
        status: std::process::ExitStatus,
    },
    #[error("moving {path} into place failed: {source}")]
    Rename { path: PathBuf, source: io::Error },
    #[error("clip generation is unavailable on iOS")]
    Unsupported,
}

#[derive(Clone, Debug)]
pub struct Clips {
    pub chaptered: PathBuf,
    pub colors: PathBuf,
    pub tone: PathBuf,
    pub missing: PathBuf,
}

const CHAPTER_METADATA: &str = ";FFMETADATA1
[CHAPTER]
TIMEBASE=1/1000
START=0
END=3000
title=Opening
[CHAPTER]
TIMEBASE=1/1000
START=3000
END=7000
title=Part A
[CHAPTER]
TIMEBASE=1/1000
START=7000
END=10000
title=Ending
";

const SUBTITLES: &str = "1
00:00:00,500 --> 00:00:04,000
Akaru contract subtitle

2
00:00:05,000 --> 00:00:09,000
Second line
";

fn write(path: &Path, contents: &str) -> Result<(), ClipError> {
    fs::write(path, contents).map_err(|source| ClipError::Write {
        path: path.to_owned(),
        source,
    })
}

#[cfg(target_os = "ios")]
fn encode(_target: &Path, _args: &[&str]) -> Result<(), ClipError> {
    Err(ClipError::Unsupported)
}

#[cfg(not(target_os = "ios"))]
fn encode(target: &Path, args: &[&str]) -> Result<(), ClipError> {
    if target.exists() {
        return Ok(());
    }

    let partial = target.with_extension(format!("partial-{}.mkv", std::process::id()));
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .arg(&partial)
        .status()
        .map_err(ClipError::Spawn)?;

    if !status.success() {
        return Err(ClipError::Encode {
            path: target.to_owned(),
            status,
        });
    }
    fs::rename(&partial, target).map_err(|source| ClipError::Rename {
        path: target.to_owned(),
        source,
    })
}

pub fn generate_clips(directory: &Path) -> Result<Clips, ClipError> {
    fs::create_dir_all(directory).map_err(ClipError::Directory)?;

    let chapters = directory.join("chapters.ffmeta");
    let subtitles = directory.join("subtitles.srt");

    write(&chapters, CHAPTER_METADATA)?;
    write(&subtitles, SUBTITLES)?;

    let duration = CLIP_SECONDS.to_string();
    let video = format!("testsrc2=size=320x180:rate=24:duration={duration}");
    let low = format!("sine=frequency=440:duration={duration}");
    let high = format!("sine=frequency=660:duration={duration}");
    let chaptered = directory.join("chaptered.mkv");

    encode(
        &chaptered,
        &[
            "-f",
            "lavfi",
            "-i",
            &video,
            "-f",
            "lavfi",
            "-i",
            &low,
            "-f",
            "lavfi",
            "-i",
            &high,
            "-i",
            subtitles.to_str().unwrap_or_default(),
            "-i",
            chapters.to_str().unwrap_or_default(),
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-map",
            "3:s",
            "-map_chapters",
            "4",
            "-c:v",
            "mpeg4",
            "-q:v",
            "5",
            "-g",
            "24",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:0",
            "title=English",
            "-metadata:s:a:1",
            "language=jpn",
            "-metadata:s:a:1",
            "title=Japanese",
            "-metadata:s:s:0",
            "language=eng",
        ],
    )?;

    let colors = directory.join("colors.mkv");

    encode(
        &colors,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=red:size=160x90:rate=24:duration=2",
            "-f",
            "lavfi",
            "-i",
            "color=c=lime:size=160x90:rate=24:duration=2",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:size=160x90:rate=24:duration=2",
            "-filter_complex",
            "[0][1][2]concat=n=3:v=1:a=0",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
            "-g",
            "24",
        ],
    )?;

    let tone = directory.join("tone.mkv");

    encode(
        &tone,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:duration=3",
            "-c:a",
            "aac",
            "-b:a",
            "32k",
        ],
    )?;

    Ok(Clips {
        chaptered,
        colors,
        tone,
        missing: directory.join("does-not-exist.mkv"),
    })
}

#[derive(Debug, thiserror::Error)]
pub enum ContractFailure {
    #[error("player error: {0}")]
    Player(#[from] PlayerError),
    #[error("timed out waiting for {0}")]
    TimedOut(&'static str),
    #[error("expectation {check} failed: observed {observed}")]
    Expectation {
        check: &'static str,
        observed: String,
    },
}

fn expect(
    check: &'static str,
    holds: bool,
    observed: impl std::fmt::Debug,
) -> Result<(), ContractFailure> {
    if holds {
        Ok(())
    } else {
        Err(ContractFailure::Expectation {
            check,
            observed: format!("{observed:?}"),
        })
    }
}

pub trait ContractHarness: Sync {
    fn name(&self) -> &'static str;

    fn profile(&self) -> StartupProfile;

    fn attach(&self, _session: &PlayerSession) {}
}

pub struct HeadlessHarness;

impl ContractHarness for HeadlessHarness {
    fn name(&self) -> &'static str {
        "headless"
    }

    fn profile(&self) -> StartupProfile {
        StartupProfile::headless()
    }
}

pub struct Probe {
    pub session: PlayerSession,
    pub events: mpsc::Receiver<PlayerEvent>,
}

impl Probe {
    pub fn start(
        harness: &dyn ContractHarness,
        config: impl FnOnce(SessionConfig) -> SessionConfig,
    ) -> Result<Self, ContractFailure> {
        let (sender, events) = mpsc::channel();
        let listener = Arc::new(move |event: &PlayerEvent| {
            let _ = sender.send(event.clone());
        });
        let session = PlayerSession::start(config(
            SessionConfig::new(harness.profile()).with_listener(listener),
        ))?;

        harness.attach(&session);
        Ok(Self { session, events })
    }

    pub fn open(
        harness: &dyn ContractHarness,
        media: MediaSource,
    ) -> Result<Self, ContractFailure> {
        let probe = Self::start(harness, |config| config)?;

        probe.session.load(media).wait(COMMAND_WAIT)?;
        probe.wait_for("file ready", |snapshot| {
            snapshot.phase == PlaybackPhase::Ready && snapshot.duration.is_some()
        })?;
        Ok(probe)
    }

    pub fn wait_for(
        &self,
        what: &'static str,
        condition: impl Fn(&PlayerSnapshot) -> bool,
    ) -> Result<Arc<PlayerSnapshot>, ContractFailure> {
        let deadline = Instant::now() + WAIT;
        loop {
            let snapshot = self.session.snapshot();

            if condition(&snapshot) {
                return Ok(snapshot);
            }
            if Instant::now() >= deadline {
                return Err(ContractFailure::TimedOut(what));
            }
            thread::sleep(POLL);
        }
    }

    pub fn wait_event(
        &self,
        what: &'static str,
        matches: impl Fn(&PlayerEvent) -> bool,
    ) -> Result<Vec<PlayerEvent>, ContractFailure> {
        let deadline = Instant::now() + WAIT;
        let mut seen = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = self
                .events
                .recv_timeout(remaining)
                .map_err(|_| ContractFailure::TimedOut(what))?;
            let found = matches(&event);

            seen.push(event);
            if found {
                return Ok(seen);
            }
        }
    }

    pub fn expect_shader_chain(&self, paths: &[PathBuf]) -> Result<(), ContractFailure> {
        let property = self.session.property("glsl-shaders");
        let matches = property.as_ref().is_ok_and(|value| {
            value
                .as_array()
                .iter()
                .map(NodeValue::as_str)
                .eq(paths.iter().map(|path| path.to_str()))
        });

        expect("glsl-shaders", matches, property)
    }

    pub fn run(&self, command: PlayerCommand) -> Result<(), ContractFailure> {
        Ok(self.session.send(command).wait(COMMAND_WAIT)?)
    }
}

fn near(actual: Duration, expected: f64, tolerance: f64) -> bool {
    (actual.as_secs_f64() - expected).abs() <= tolerance
}

fn opens_and_reports_metadata(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()).with_title("Contract"),
    )?;
    let snapshot = probe.wait_for("tracks and chapters", |snapshot| {
        snapshot.tracks.len() >= 4 && snapshot.chapters.len() == CHAPTER_STARTS.len()
    })?;

    let audio_languages: Vec<Option<&str>> = snapshot
        .tracks_of(TrackKind::Audio)
        .map(|track| track.language.as_deref())
        .collect();
    let chapter_starts: Vec<u64> = snapshot
        .chapters
        .iter()
        .map(|chapter| chapter.start.as_secs())
        .collect();

    expect(
        "duration",
        snapshot
            .duration
            .is_some_and(|duration| near(duration, CLIP_SECONDS as f64, 0.2)),
        snapshot.duration,
    )?;
    expect(
        "audio languages",
        audio_languages == [Some("eng"), Some("jpn")],
        &audio_languages,
    )?;
    expect(
        "one subtitle",
        snapshot.tracks_of(TrackKind::Subtitle).count() == 1,
        snapshot.tracks.len(),
    )?;
    expect(
        "chapter starts",
        chapter_starts == CHAPTER_STARTS,
        &chapter_starts,
    )?;
    expect(
        "segments follow chapters",
        snapshot.segments.len() == CHAPTER_STARTS.len(),
        snapshot.segments.len(),
    )?;
    expect(
        "title",
        snapshot.title.as_deref() == Some("Contract"),
        &snapshot.title,
    )?;
    expect(
        "video size",
        snapshot
            .video
            .as_ref()
            .is_some_and(|video| video.width == 320),
        &snapshot.video,
    )
}

fn pause_resume_and_progress(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;

    probe.run(PlayerCommand::Pause)?;

    let paused = probe.wait_for("pause", |snapshot| snapshot.paused)?;
    let held = paused.position;

    thread::sleep(Duration::from_millis(300));

    let still = probe.session.snapshot().position;

    probe.run(PlayerCommand::Play)?;
    probe.wait_for("resume", |snapshot| {
        !snapshot.paused && snapshot.position > still + Duration::from_millis(200)
    })?;

    expect(
        "paused position holds",
        still.abs_diff(held) < Duration::from_millis(50),
        (held, still),
    )
}

fn exact_seek_lands(harness: &dyn ContractHarness, clips: &Clips) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;

    probe.run(PlayerCommand::Pause)?;

    probe.run(PlayerCommand::Seek {
        target: SeekTarget::Absolute(Duration::from_secs(6)),
        mode: SeekMode::Exact,
    })?;
    probe.wait_event("playback restart", |event| {
        *event == PlayerEvent::PlaybackRestarted
    })?;

    let snapshot = probe.wait_for("seek position", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 6.0, 0.1)
    })?;

    expect(
        "chapter after seek",
        snapshot.current_chapter == Some(1),
        snapshot.current_chapter,
    )
}

fn screenshot_writes_a_jpeg_frame(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.colors.display().to_string()),
    )?;
    let target = clips.colors.with_file_name("resume-frame.part.jpg");

    let _ = fs::remove_file(&target);

    probe.run(PlayerCommand::Pause)?;
    probe.run(PlayerCommand::Screenshot {
        path: target.clone(),
        include_subtitles: false,
    })?;

    let bytes = fs::read(&target).unwrap_or_default();
    let _ = fs::remove_file(&target);

    expect(
        "screenshot is a JPEG file",
        bytes.starts_with(&[0xff, 0xd8, 0xff]),
        bytes.len(),
    )
}

fn tracks_switch_and_auto_select(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let media = MediaSource::new(clips.chaptered.display().to_string());
    let probe = Probe::start(harness, |config| {
        config.with_track_preferences(
            TrackPreferences {
                audio_language: Some("ja".into()),
                subtitle_language: Some("en".into()),
                subtitle_mode: SubtitleMode::Always,
            },
            Vec::new(),
        )
    })?;

    probe.session.load(media).wait(COMMAND_WAIT)?;

    let auto = probe.wait_for("preferred audio", |snapshot| {
        snapshot
            .selected_track(TrackKind::Audio)
            .is_some_and(|track| track.language.as_deref() == Some("jpn"))
            && snapshot.selected_track(TrackKind::Subtitle).is_some()
    })?;

    probe.run(PlayerCommand::SelectTrack {
        kind: TrackKind::Audio,
        target: TrackTarget::Track(TrackId(1)),
    })?;
    probe.run(PlayerCommand::SelectTrack {
        kind: TrackKind::Subtitle,
        target: TrackTarget::Off,
    })?;

    let switched = probe.wait_for("manual selection", |snapshot| {
        snapshot
            .selected_track(TrackKind::Audio)
            .is_some_and(|track| track.id == TrackId(1))
            && snapshot.selected_track(TrackKind::Subtitle).is_none()
    })?;

    expect(
        "auto subtitle language",
        auto.selected_track(TrackKind::Subtitle).is_some(),
        &auto.tracks,
    )?;
    expect(
        "manual audio",
        switched.selected_track(TrackKind::Audio).is_some(),
        &switched.tracks,
    )
}

fn chapters_navigate(harness: &dyn ContractHarness, clips: &Clips) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;

    probe.run(PlayerCommand::Pause)?;

    probe.run(PlayerCommand::NextChapter)?;
    probe.wait_for("second chapter", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 3.0, 0.1)
    })?;
    probe.run(PlayerCommand::NextChapter)?;
    probe.wait_for("third chapter", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 7.0, 0.1)
    })?;

    let beyond = probe
        .session
        .send(PlayerCommand::NextChapter)
        .wait(COMMAND_WAIT);

    expect(
        "no chapter after the last",
        matches!(beyond, Err(PlayerError::NoNextChapter)),
        beyond.err(),
    )
}

fn markers_skip(harness: &dyn ContractHarness, clips: &Clips) -> Result<(), ContractFailure> {
    let markers = vec![Marker::new(
        MarkerKind::Intro,
        Duration::from_secs(1),
        Duration::from_secs(4),
    )];
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.colors.display().to_string()).with_markers(markers),
    )?;

    probe.run(PlayerCommand::Pause)?;

    let segments = probe.session.snapshot().segments.len();

    probe.run(PlayerCommand::Seek {
        target: SeekTarget::Absolute(Duration::from_secs(2)),
        mode: SeekMode::Exact,
    })?;
    probe.wait_for("inside intro", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 2.0, 0.1)
    })?;
    probe.run(PlayerCommand::SkipMarker)?;
    probe.wait_for("after intro", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 4.0, 0.1)
    })?;

    expect("markers become segments", segments == 3, segments)
}

fn end_of_file_keeps_the_session(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;

    probe.run(PlayerCommand::Seek {
        target: SeekTarget::Absolute(Duration::from_millis(9_500)),
        mode: SeekMode::Exact,
    })?;

    let ended = probe.wait_for("end of file", |snapshot| {
        snapshot.phase == PlaybackPhase::Ended
    })?;

    probe.run(PlayerCommand::Seek {
        target: SeekTarget::Absolute(Duration::from_secs(1)),
        mode: SeekMode::Exact,
    })?;
    probe.wait_for("ready again", |snapshot| {
        snapshot.phase == PlaybackPhase::Ready && !snapshot.end_reached
    })?;

    expect("eof flag", ended.end_reached, ended.end_reached)
}

fn failed_open_logs_before_end_file(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::start(harness, |config| config)?;

    probe
        .session
        .load(MediaSource::new(clips.missing.display().to_string()))
        .wait(COMMAND_WAIT)?;

    let seen = probe.wait_event("error end-file", |event| {
        matches!(
            event,
            PlayerEvent::EndOfFile {
                reason: EndFileReason::Error,
                ..
            }
        )
    })?;

    probe.wait_for("failed phase", |snapshot| {
        snapshot.phase == PlaybackPhase::Failed
    })?;

    let error_logs = seen
        .iter()
        .filter(|event| {
            matches!(
                event,
                PlayerEvent::Log {
                    severity: LogSeverity::Error | LogSeverity::Fatal,
                    ..
                }
            )
        })
        .count();
    expect("error lines precede the end-file", error_logs > 0, &seen)
}

fn speed_and_volume(harness: &dyn ContractHarness, clips: &Clips) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;

    probe.run(PlayerCommand::SetSpeed(1.5))?;
    probe.run(PlayerCommand::SetVolume(40.0))?;
    probe.run(PlayerCommand::AdjustVolume(5.0))?;
    probe.run(PlayerCommand::SetMute(true))?;

    let snapshot = probe.wait_for("speed and volume", |snapshot| {
        (snapshot.speed - 1.5).abs() < 1e-6
            && (snapshot.volume - 45.0).abs() < 1e-6
            && snapshot.muted
    })?;

    expect("speed", (snapshot.speed - 1.5).abs() < 1e-6, snapshot.speed)
}

fn load_replaces_in_place(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;
    let first_entry = probe.session.snapshot().playlist_entry_id;

    probe
        .session
        .load(MediaSource::new(clips.colors.display().to_string()).with_title("Colors"))
        .wait(COMMAND_WAIT)?;

    probe.wait_for("second file and its metadata", |snapshot| {
        snapshot.phase == PlaybackPhase::Ready
            && snapshot.playlist_entry_id.is_some()
            && snapshot.playlist_entry_id != first_entry
            && snapshot.title.as_deref() == Some("Colors")
            && snapshot.chapters.is_empty()
            && snapshot
                .duration
                .is_some_and(|duration| near(duration, 6.0, 0.2))
    })?;
    Ok(())
}

fn sessions_are_independent(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let first = Probe::open(
        harness,
        MediaSource::new(clips.chaptered.display().to_string()),
    )?;
    let second = Probe::open(
        harness,
        MediaSource::new(clips.colors.display().to_string()),
    )?;
    let first_id = first.session.id();
    let second_id = second.session.id();

    drop(first);
    second.run(PlayerCommand::Pause)?;
    second.run(PlayerCommand::Seek {
        target: SeekTarget::Absolute(Duration::from_secs(3)),
        mode: SeekMode::Exact,
    })?;
    second.wait_for("survivor seeks", |snapshot| {
        !snapshot.seeking && near(snapshot.position, 3.0, 0.1)
    })?;

    expect(
        "distinct sessions",
        first_id != second_id,
        (first_id, second_id),
    )
}

fn drop_while_loading_is_prompt(
    harness: &dyn ContractHarness,
    clips: &Clips,
) -> Result<(), ContractFailure> {
    let probe = Probe::start(harness, |config| config)?;
    let pending = probe
        .session
        .load(MediaSource::new(clips.chaptered.display().to_string()));

    let started = Instant::now();

    drop(probe);

    let elapsed = started.elapsed();
    let outcome = pending.wait(Duration::from_secs(1));

    expect("teardown time", elapsed < Duration::from_secs(3), elapsed)?;
    expect(
        "load settles",
        !matches!(outcome, Err(PlayerError::Timeout)),
        outcome.err(),
    )
}

pub struct ContractCase {
    pub name: &'static str,
    pub run: fn(&dyn ContractHarness, &Clips) -> Result<(), ContractFailure>,
}

pub fn cases() -> Vec<ContractCase> {
    vec![
        ContractCase {
            name: "opens_and_reports_metadata",
            run: opens_and_reports_metadata,
        },
        ContractCase {
            name: "pause_resume_and_progress",
            run: pause_resume_and_progress,
        },
        ContractCase {
            name: "exact_seek_lands",
            run: exact_seek_lands,
        },
        ContractCase {
            name: "tracks_switch_and_auto_select",
            run: tracks_switch_and_auto_select,
        },
        ContractCase {
            name: "chapters_navigate",
            run: chapters_navigate,
        },
        ContractCase {
            name: "markers_skip",
            run: markers_skip,
        },
        ContractCase {
            name: "end_of_file_keeps_the_session",
            run: end_of_file_keeps_the_session,
        },
        ContractCase {
            name: "failed_open_logs_before_end_file",
            run: failed_open_logs_before_end_file,
        },
        ContractCase {
            name: "speed_and_volume",
            run: speed_and_volume,
        },
        ContractCase {
            name: "load_replaces_in_place",
            run: load_replaces_in_place,
        },
        ContractCase {
            name: "sessions_are_independent",
            run: sessions_are_independent,
        },
        ContractCase {
            name: "drop_while_loading_is_prompt",
            run: drop_while_loading_is_prompt,
        },
        ContractCase {
            name: "screenshot_writes_a_jpeg_frame",
            run: screenshot_writes_a_jpeg_frame,
        },
    ]
}

pub struct CaseOutcome {
    pub name: &'static str,
    pub result: Result<(), ContractFailure>,
}

pub fn run_suite(harness: &dyn ContractHarness, clips: &Clips) -> Vec<CaseOutcome> {
    thread::scope(|scope| {
        let handles: Vec<_> = cases()
            .into_iter()
            .map(|case| {
                scope.spawn(move || CaseOutcome {
                    name: case.name,
                    result: (case.run)(harness, clips),
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    })
}
