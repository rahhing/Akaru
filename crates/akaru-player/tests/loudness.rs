use std::{
    f64::consts::TAU,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use akaru_player::{
    MediaSource, PlaybackPhase, PlayerCommand, PlayerSession, PlayerSnapshot, SeekMode, SeekTarget,
    SessionConfig, StartupProfile, loudness::gain, profile::AudioOutput,
};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const SECONDS: usize = 8;
const HEADER: usize = 44;
const RIFF_HEADER: usize = 12;
const FULL_SCALE: f64 = 32_768.0;
const COMMAND_WAIT: Duration = Duration::from_secs(5);
const PLAY_WAIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(5);

fn workspace(name: &str) -> PathBuf {
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("akaru-loudness")
        .join(name);

    fs::create_dir_all(&directory).unwrap();
    directory
}

struct Rendered(Vec<i16>);

impl Rendered {
    fn peak(&self) -> f64 {
        self.0
            .iter()
            .map(|sample| f64::from(*sample).abs())
            .fold(0.0, f64::max)
            / FULL_SCALE
    }

    fn loudness(&self) -> f64 {
        let power: f64 = self
            .0
            .iter()
            .map(|sample| (f64::from(*sample) / FULL_SCALE).powi(2))
            .sum();

        (power / self.0.len() as f64).sqrt()
    }

    fn after(&self, seconds: f64) -> Self {
        let from = (seconds * f64::from(RATE)) as usize * CHANNELS;

        Self(self.0[from..].to_vec())
    }
}

fn wave(samples: &[i16]) -> Vec<u8> {
    let data = u32::try_from(samples.len() * 2).unwrap();
    let channels = u16::try_from(CHANNELS).unwrap();
    let frame = channels * 2;
    let mut bytes = Vec::with_capacity(HEADER + samples.len() * 2);

    bytes.extend(b"RIFF");
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * u32::from(frame)).to_le_bytes());
    bytes.extend(frame.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    bytes
}

fn sound_data(bytes: &[u8]) -> &[u8] {
    let mut at = RIFF_HEADER;

    loop {
        let (name, rest) = bytes[at..].split_at(4);
        let (length, content) = rest.split_at(4);
        let length = u32::from_le_bytes(length.try_into().unwrap()) as usize;

        if name == b"data" {
            return &content[..length];
        }

        at += 8 + length;
    }
}

fn tone(path: &Path, level: f64) -> Vec<i16> {
    let samples: Vec<i16> = (0..RATE as usize * SECONDS)
        .flat_map(|index| {
            let time = index as f64 / f64::from(RATE);
            let sample = (level * (TAU * 220.0 * time).sin() * (FULL_SCALE - 1.0)).round() as i16;

            [sample; CHANNELS]
        })
        .collect();

    fs::write(path, wave(&samples)).unwrap();
    samples
}

struct Recording {
    session: PlayerSession,
    output: PathBuf,
}

impl Recording {
    fn start(directory: &Path, name: &str) -> Self {
        let output = directory.join(name);
        let mut profile = StartupProfile::audio_only();

        profile.audio_output = AudioOutput::Named("pcm".into());
        profile.start_paused = true;
        profile.extra.extend([
            ("ao-pcm-file".into(), output.to_str().unwrap().into()),
            ("audio-format".into(), "s16".into()),
        ]);

        Self {
            session: PlayerSession::start(SessionConfig::new(profile)).unwrap(),
            output,
        }
    }

    fn run(&self, command: PlayerCommand) -> &Self {
        self.session.send(command).wait(COMMAND_WAIT).unwrap();
        self
    }

    fn load(&self, source: &Path) -> &Self {
        self.session
            .load(MediaSource::new(source.to_str().unwrap()))
            .wait(COMMAND_WAIT)
            .unwrap();
        self.wait(|snapshot| snapshot.phase == PlaybackPhase::Ready && snapshot.duration.is_some());
        self
    }

    fn wait(&self, condition: impl Fn(&PlayerSnapshot) -> bool) {
        let deadline = std::time::Instant::now() + PLAY_WAIT;

        while !condition(&self.session.snapshot()) {
            assert!(std::time::Instant::now() < deadline, "playback stalled");

            std::thread::sleep(POLL);
        }
    }

    fn finish(self) -> Rendered {
        self.run(PlayerCommand::Play);
        self.wait(|snapshot| snapshot.phase == PlaybackPhase::Ended);
        drop(self.session);

        let bytes = fs::read(&self.output).unwrap();

        Rendered(
            sound_data(&bytes)
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes)
                .collect(),
        )
    }
}

fn at_volume(directory: &Path, source: &Path, percent: f64) -> Rendered {
    let recording = Recording::start(directory, &format!("volume-{percent}.wav"));

    recording
        .run(PlayerCommand::SetVolume(percent))
        .load(source);
    recording.finish()
}

#[test]
fn full_volume_is_the_source_bit_for_bit() {
    let directory = workspace("full");
    let source = directory.join("loud.wav");
    let samples = tone(&source, 0.99);

    let untouched = {
        let recording = Recording::start(&directory, "untouched.wav");

        recording.load(&source);
        recording.finish()
    };
    let full = at_volume(&directory, &source, 100.0);

    assert!(untouched.0 == samples);
    assert!(full.0 == samples);
}

#[test]
fn every_step_above_full_volume_is_louder_and_nothing_clips() {
    let directory = workspace("steps");
    let quiet = directory.join("quiet.wav");
    let loud = directory.join("loud.wav");

    tone(&quiet, 0.2);
    tone(&loud, 0.99);

    let base = at_volume(&directory, &quiet, 100.0).after(1.0).loudness();

    for percent in [105.0, 120.0, 150.0] {
        let louder = at_volume(&directory, &quiet, percent).after(1.0);
        let limited = at_volume(&directory, &loud, percent);

        let measured = louder.loudness() / base;

        println!(
            "{percent} %: quiet tone x{measured:.3}, loud tone peak {:.4}",
            limited.peak()
        );

        assert!((measured / gain(percent) - 1.0).abs() < 0.01);
        assert!(limited.peak() < 0.975);
        assert!(limited.after(1.0).loudness() > 0.65);
    }
}

#[test]
fn seeking_and_a_new_speed_keep_the_newest_loudness() {
    let directory = workspace("seek");
    let source = directory.join("quiet.wav");

    tone(&source, 0.2);

    let recording = Recording::start(&directory, "seek.wav");

    recording
        .run(PlayerCommand::SetVolume(110.0))
        .load(&source)
        .run(PlayerCommand::SetVolume(150.0))
        .run(PlayerCommand::Seek {
            target: SeekTarget::Absolute(Duration::from_secs(4)),
            mode: SeekMode::Exact,
        })
        .run(PlayerCommand::SetSpeed(1.5));

    let snapshot = recording.session.snapshot();
    let tail = recording.finish();
    let end = Rendered(tail.0[tail.0.len() - RATE as usize * CHANNELS..].to_vec());

    assert_eq!(snapshot.volume, 150.0);
    assert!((end.peak() / 0.2 / gain(150.0) - 1.0).abs() < 0.03);
}

#[test]
fn muting_returns_to_the_same_loud_volume() {
    let directory = workspace("mute");
    let recording = Recording::start(&directory, "mute.wav");

    recording
        .run(PlayerCommand::SetVolume(130.0))
        .run(PlayerCommand::ToggleMute);
    recording.wait(|snapshot| snapshot.muted);

    assert_eq!(recording.session.snapshot().volume, 130.0);

    recording.run(PlayerCommand::ToggleMute);
    recording.wait(|snapshot| !snapshot.muted);

    assert_eq!(recording.session.snapshot().volume, 130.0);

    recording.run(PlayerCommand::SetVolume(90.0));
    recording.wait(|snapshot| snapshot.volume == 90.0);
}
