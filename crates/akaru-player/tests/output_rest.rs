use std::{
    path::PathBuf,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use akaru_player::{
    MediaSource, PlaybackPhase, PlayerCommand, PlayerSession, SessionConfig, StartupProfile,
    contract::{Clips, generate_clips},
    output_rest::OutputRestLimits,
    profile::AudioOutput,
};

const LIMITS: OutputRestLimits = OutputRestLimits {
    kept_awake: Duration::from_millis(150),
    waking: Duration::from_millis(400),
};
const LONGEST: Duration = Duration::from_secs(10);

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-output-rest-clips");
        generate_clips(&directory).expect("ffmpeg generates the clips")
    })
}

struct Film(PlayerSession);

impl Film {
    fn playing() -> Self {
        let mut profile = StartupProfile::headless();

        profile.audio_output = AudioOutput::Null;
        profile.output_rest = Some(LIMITS);

        let session = PlayerSession::start(SessionConfig::new(profile)).unwrap();
        let film = Self(session);

        film.0
            .load(MediaSource::new(clips().chaptered.display().to_string()))
            .wait(LONGEST)
            .unwrap();
        film.until("the film plays", |film| {
            let snapshot = film.0.snapshot();

            snapshot.phase == PlaybackPhase::Ready && snapshot.position > Duration::ZERO
        });
        film
    }

    fn until(&self, what: &str, reached: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + LONGEST;

        while !reached(self) {
            assert!(Instant::now() < deadline, "never happened: {what}");

            thread::sleep(Duration::from_millis(5));
        }
    }

    fn run(&self, command: PlayerCommand) {
        self.0.send(command).wait(LONGEST).unwrap();
    }

    fn output_is_kept_awake(&self) -> bool {
        self.0
            .property("audio-stream-silence")
            .unwrap()
            .as_bool()
            .unwrap()
    }

    fn pause_until_the_output_rests(&self) {
        self.run(PlayerCommand::Pause);
        self.until("the output rests", |film| !film.output_is_kept_awake());
    }
}

#[test]
fn a_long_pause_ends_with_the_output_awake_and_the_film_where_it_was() {
    let film = Film::playing();

    film.pause_until_the_output_rests();

    let held = film.0.snapshot().position;
    let asked = Instant::now();

    film.run(PlayerCommand::TogglePause);

    let waited = asked.elapsed();
    let resumed = film.0.snapshot().position;

    assert!(film.output_is_kept_awake());
    assert!(waited >= LIMITS.waking, "played after {waited:?}");
    assert!(resumed.abs_diff(held) < Duration::from_millis(200));

    film.until("the film goes on", |film| {
        let snapshot = film.0.snapshot();

        !snapshot.paused && snapshot.position > held + Duration::from_millis(100)
    });
}

#[test]
fn a_second_press_while_the_output_wakes_keeps_the_film_paused() {
    let film = Film::playing();

    film.pause_until_the_output_rests();

    let play = film.0.send(PlayerCommand::TogglePause);

    film.run(PlayerCommand::TogglePause);
    play.wait(LONGEST).unwrap();
    film.until("the output rests again", |film| {
        !film.output_is_kept_awake()
    });

    assert!(film.0.snapshot().paused);
}

#[test]
fn another_film_after_a_long_pause_keeps_its_output_awake() {
    let film = Film::playing();

    film.pause_until_the_output_rests();

    let mut next = MediaSource::new(clips().colors.display().to_string());

    next.file_options.push(("pause".into(), "no".into()));
    film.0.load(next).wait(LONGEST).unwrap();
    film.until("the output is awake", Film::output_is_kept_awake);
}
