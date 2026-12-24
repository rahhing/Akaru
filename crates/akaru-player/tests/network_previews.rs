mod support;

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};

use akaru_player::{
    ContentKey, MediaSource, Storyboard, StoryboardStatus, Thumbnailer, storyboard::Sweep,
    thumbnail::ThumbnailerOptions,
};

use self::support::FilmServer;

const LENGTH: u64 = 120;
const STEP: u64 = 4;
const LATENCY: Duration = Duration::from_millis(40);
const BANDWIDTH: u64 = 6 * 1024 * 1024;
const FRAME_TIMEOUT: Duration = Duration::from_secs(3);

fn film() -> &'static Path {
    static FILM: OnceLock<PathBuf> = OnceLock::new();

    FILM.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-network-previews");
        let path = directory.join("grey-steps.mkv");
        let filter = format!(
            "color=black:s=640x360:r=24:d={LENGTH},geq=lum='16+floor(T/{STEP})*7':cb=128:cr=128,noise=alls=6:allf=t"
        );

        std::fs::create_dir_all(&directory).unwrap();

        assert!(
            Command::new("ffmpeg")
                .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(filter)
                .args(["-c:v", "mpeg4", "-b:v", "3M", "-g", "240"])
                .args(["-sc_threshold", "1000000000"])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        path
    })
}

fn shown_step(storyboard: &Storyboard, second: u64) -> Option<u64> {
    let frame = storyboard.hover_frame(Duration::from_secs(second))?;
    let pixels = frame.image.pixels.as_chunks::<4>().0;
    let sum: u64 = pixels.iter().map(|pixel| u64::from(pixel[1])).sum();

    let grey = sum as f64 / pixels.len() as f64;

    Some((grey * 219.0 / 255.0 / 7.0).round() as u64)
}

fn open(server: &FilmServer, sweep: Sweep) -> (Arc<Storyboard>, Thumbnailer) {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("grey-steps"));

    storyboard.set_sweep(sweep);

    let thumbnailer = Thumbnailer::open(
        MediaSource::new(server.uri.clone()),
        Arc::clone(&storyboard),
        ThumbnailerOptions {
            frame_timeout: FRAME_TIMEOUT,
            ..ThumbnailerOptions::default()
        },
    )
    .unwrap();

    (storyboard, thumbnailer)
}

fn wait_until(limit: Duration, what: &str, mut done: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();

    while !done() {
        assert!(
            started.elapsed() < limit,
            "{what} took longer than {limit:?}"
        );

        thread::sleep(Duration::from_millis(10));
    }
    started.elapsed()
}

fn hover_until_shown(
    storyboard: &Storyboard,
    thumbnailer: &Thumbnailer,
    second: u64,
) -> (u64, Duration) {
    let mut step = None;

    let waited = wait_until(Duration::from_secs(10), "the hovered picture", || {
        thumbnailer.focus(Duration::from_secs(second));
        step = shown_step(storyboard, second);
        step.is_some()
    });

    (step.unwrap(), waited)
}

#[test]
fn one_stalled_request_does_not_end_the_previews() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let (storyboard, _thumbnailer) = open(&server, Sweep::Exact);

    wait_until(Duration::from_secs(15), "the first pictures", || {
        storyboard.len() >= 2
    });

    server.stall_next(1);

    wait_until(Duration::from_secs(10), "the stall", || {
        server.stalls_left() == 0
    });

    let before = storyboard.len();

    wait_until(Duration::from_secs(15), "the recovery", || {
        storyboard.len() >= before + 4
    });
}

#[test]
fn a_hovered_picture_shows_its_own_moment() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let (storyboard, thumbnailer) = open(&server, Sweep::HoveredOnly);

    storyboard.set_duration(Duration::from_secs(LENGTH));

    for second in [57, 13, 97, 34, 118] {
        let (step, _) = hover_until_shown(&storyboard, &thumbnailer, second);

        assert_eq!(step, second / STEP, "at {second} s");
    }
}

#[test]
fn nothing_is_read_before_the_first_hover_when_only_hovers_count() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let (storyboard, thumbnailer) = open(&server, Sweep::HoveredOnly);

    storyboard.set_duration(Duration::from_secs(LENGTH));
    thread::sleep(Duration::from_secs(1));

    assert_eq!(server.requests(), 0);

    hover_until_shown(&storyboard, &thumbnailer, 57);

    assert_eq!(storyboard.len(), 1);
}

#[test]
fn a_keyframe_sweep_covers_a_film_with_a_fraction_of_its_bytes() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let (storyboard, _thumbnailer) = open(&server, Sweep::Keyframes);

    wait_until(Duration::from_secs(20), "the sweep", || {
        storyboard.status() == StoryboardStatus::Complete
    });

    let film_bytes = std::fs::metadata(film()).unwrap().len();

    assert!(storyboard.len() >= 10);
    assert!(
        server.sent() < film_bytes / 3,
        "{} of {film_bytes} bytes",
        server.sent()
    );
}

#[test]
fn a_hover_after_the_sweep_fetches_the_exact_picture() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let (storyboard, thumbnailer) = open(&server, Sweep::Keyframes);

    wait_until(Duration::from_secs(20), "the sweep", || {
        storyboard.status() == StoryboardStatus::Complete
    });

    assert_eq!(shown_step(&storyboard, 56), None);

    let (step, waited) = hover_until_shown(&storyboard, &thumbnailer, 56);

    assert_eq!(step, 56 / STEP);
    assert!(waited < Duration::from_secs(4), "{waited:?}");
}

#[test]
fn a_hover_does_not_wait_for_a_stuck_background_request() {
    let server = FilmServer::start(film(), LATENCY, BANDWIDTH);
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("stuck"));

    let thumbnailer = Thumbnailer::open(
        MediaSource::new(server.uri.clone()),
        Arc::clone(&storyboard),
        ThumbnailerOptions {
            frame_timeout: Duration::from_secs(60),
            ..ThumbnailerOptions::default()
        },
    )
    .unwrap();

    wait_until(Duration::from_secs(15), "the first pictures", || {
        storyboard.len() >= 2
    });

    server.stall_next(1);

    wait_until(Duration::from_secs(10), "the stall", || {
        server.stalls_left() == 0
    });
    thread::sleep(Duration::from_secs(4));

    let (step, _) = hover_until_shown(&storyboard, &thumbnailer, 57);

    assert_eq!(step, 57 / STEP);
}
