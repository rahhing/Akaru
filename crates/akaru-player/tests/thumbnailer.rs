use std::{
    path::PathBuf,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use akaru_player::{
    ContentKey, MediaSource, Storyboard, StoryboardStatus, StoryboardStore, ThumbnailRequest,
    Thumbnailer,
    contract::{Clips, generate_clips},
    storyboard::DEFAULT_BUDGET,
    thumbnail::ThumbnailerOptions,
};

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-player-clips");
        generate_clips(&directory).expect("ffmpeg generates the contract clips")
    })
}

fn average_rgb(pixels: &[u8]) -> [u64; 3] {
    let count = (pixels.len() / 4) as u64;
    let mut sums = [0u64; 3];

    for pixel in pixels.as_chunks::<4>().0 {
        for channel in 0..3 {
            sums[channel] += u64::from(pixel[channel]);
        }
    }
    sums.map(|sum| sum / count)
}

fn dominant_channel(pixels: &[u8]) -> usize {
    let average = average_rgb(pixels);
    (0..3)
        .max_by_key(|channel| average[*channel])
        .unwrap_or_default()
}

fn request(seconds: u64) -> ThumbnailRequest {
    ThumbnailRequest {
        at: Duration::from_secs(seconds),
        width: 64,
        height: 36,
    }
}

fn media(path: &std::path::Path) -> MediaSource {
    MediaSource::new(path.display().to_string())
}

fn wait_for_status(storyboard: &Storyboard, status: StoryboardStatus) {
    let deadline = Instant::now() + Duration::from_secs(20);

    while storyboard.status() != status {
        assert!(
            Instant::now() < deadline,
            "the storyboard stayed {:?} with {} frames",
            storyboard.status(),
            storyboard.len()
        );

        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn renders_keyframes_in_memory_and_caches_them() {
    let path = clips().colors.clone();
    let content = ContentKey::from_file(&path).unwrap();

    let thumbnailer = Thumbnailer::open(
        media(&path),
        Storyboard::in_memory(content),
        ThumbnailerOptions::default(),
    )
    .unwrap();

    let red = thumbnailer
        .request(request(1))
        .completion
        .wait(Duration::from_secs(10))
        .unwrap();
    let green = thumbnailer
        .request(request(3))
        .completion
        .wait(Duration::from_secs(10))
        .unwrap();
    let blue = thumbnailer
        .request(request(5))
        .completion
        .wait(Duration::from_secs(10))
        .unwrap();
    let cached = thumbnailer.request(request(3));

    assert_eq!(
        (red.width, red.height, red.pixels.len()),
        (64, 36, 64 * 36 * 4)
    );
    assert_eq!(dominant_channel(&red.pixels), 0);
    assert_eq!(dominant_channel(&green.pixels), 1);
    assert_eq!(dominant_channel(&blue.pixels), 2);
    assert!(cached.completion.is_ready());
    assert_eq!(thumbnailer.cached_count(), 3);
}

#[test]
fn fills_the_whole_storyboard_in_the_background() {
    let path = clips().colors.clone();
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("colors-storyboard"));

    let _thumbnailer = Thumbnailer::open(
        media(&path),
        storyboard.clone(),
        ThumbnailerOptions::default(),
    )
    .unwrap();

    wait_for_status(&storyboard, StoryboardStatus::Complete);

    let red = storyboard.frame_near(Duration::from_millis(900)).unwrap();
    let green = storyboard.frame_near(Duration::from_millis(3100)).unwrap();
    let blue = storyboard.frame_near(Duration::from_millis(5200)).unwrap();

    assert_eq!(storyboard.plan().unwrap().slots(), 3);
    assert_eq!((red.image.width, red.image.height), (320, 180));
    assert_eq!(dominant_channel(&red.image.pixels), 0);
    assert_eq!(dominant_channel(&green.image.pixels), 1);
    assert_eq!(dominant_channel(&blue.image.pixels), 2);
}

#[test]
fn a_saved_storyboard_is_ready_before_any_frame_is_decoded() {
    let path = clips().colors.clone();
    let directory = tempfile::tempdir().unwrap();
    let store = StoryboardStore::new(directory.path().to_owned(), DEFAULT_BUDGET);
    let content = ContentKey::from_file(&path).unwrap();

    {
        let storyboard = store.open(content);
        let _thumbnailer = Thumbnailer::open(
            media(&path),
            storyboard.clone(),
            ThumbnailerOptions::default(),
        )
        .unwrap();

        wait_for_status(&storyboard, StoryboardStatus::Complete);
    }

    let reopened = store.open(content);
    let deadline = Instant::now() + Duration::from_secs(5);

    while !reopened.is_restored() {
        assert!(Instant::now() < deadline);

        thread::sleep(Duration::from_millis(5));
    }

    let blue = reopened.frame_near(Duration::from_secs(5)).unwrap();

    assert_eq!(reopened.len(), 3);
    assert_eq!(dominant_channel(&blue.image.pixels), 2);
}

#[test]
fn media_without_video_gets_no_storyboard() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("tone"));

    let thumbnailer = Thumbnailer::open(
        media(&clips().tone),
        storyboard.clone(),
        ThumbnailerOptions::default(),
    )
    .unwrap();

    wait_for_status(&storyboard, StoryboardStatus::NoVideo);

    let outcome = thumbnailer
        .request(request(1))
        .completion
        .wait(Duration::from_secs(10));

    assert!(storyboard.is_empty());
    assert!(outcome.is_err());
}

#[test]
fn missing_media_fails_without_hanging() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("missing"));

    let thumbnailer = Thumbnailer::open(
        media(&clips().missing),
        storyboard.clone(),
        ThumbnailerOptions {
            frame_timeout: Duration::from_secs(3),
            ..ThumbnailerOptions::default()
        },
    )
    .unwrap();

    let outcome = thumbnailer
        .request(request(1))
        .completion
        .wait(Duration::from_secs(10));

    assert!(outcome.is_err());
    assert!(storyboard.is_empty());
    assert_eq!(storyboard.status(), StoryboardStatus::Filling);
}

#[test]
fn hover_thumbnails_follow_timestamps_between_distant_keyframes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("long-gop.mkv");
    let filter = "color=red:s=96x54:r=24:d=6,drawbox=color=lime:t=fill:enable='between(t,2,3.999)',drawbox=color=blue:t=fill:enable='gte(t,4)'";

    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                filter,
                "-c:v",
                "mpeg4",
                "-g",
                "240",
                "-sc_threshold",
                "1000000000",
                "-threads",
                "1",
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );

    let board = Storyboard::in_memory(ContentKey::from_identity("long-gop"));
    let _worker =
        Thumbnailer::open(media(&path), board.clone(), ThumbnailerOptions::default()).unwrap();

    wait_for_status(&board, StoryboardStatus::Complete);
    for (second, color) in [(1, 0), (3, 1), (5, 2)] {
        let frame = board.hover_frame(Duration::from_secs(second)).unwrap();

        assert_eq!(
            dominant_channel(&frame.image.pixels),
            color,
            "scrub time {second}s"
        );
    }
}

#[test]
fn a_moving_pointer_never_costs_the_sweep_a_slot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("steady.mkv");

    assert!(
        std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=s=320x180:r=24:d=90")
            .args(["-c:v", "mpeg4", "-g", "48"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );

    let storyboard = Storyboard::in_memory(ContentKey::from_identity("steady"));
    let thumbnailer = Thumbnailer::open(
        media(&path),
        storyboard.clone(),
        ThumbnailerOptions::default(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);

    while storyboard.status() != StoryboardStatus::Complete {
        assert!(
            Instant::now() < deadline,
            "stuck with {} frames",
            storyboard.len()
        );

        thumbnailer.focus(Duration::from_secs(1));
        thread::sleep(Duration::from_millis(3));
    }
}
