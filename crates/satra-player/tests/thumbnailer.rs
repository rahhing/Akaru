use std::{path::PathBuf, sync::OnceLock, time::Duration};

use satra_player::{
    ContentKey, MediaSource, ThumbnailRequest, Thumbnailer,
    contract::{Clips, generate_clips},
    thumbnail::ThumbnailerOptions,
};

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("satra-player-clips");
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

#[test]
fn renders_keyframes_in_memory_and_caches_them() {
    let path = clips().colors.clone();
    let content = ContentKey::from_file(&path).unwrap();

    let thumbnailer = Thumbnailer::open(
        MediaSource::new(path.display().to_string()),
        content,
        None,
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
fn scrubbing_cancels_superseded_requests() {
    let path = clips().colors.clone();
    let thumbnailer = Thumbnailer::open(
        MediaSource::new(path.display().to_string()),
        ContentKey::from_identity("scrub"),
        None,
        ThumbnailerOptions::default(),
    )
    .unwrap();

    let tickets: Vec<_> = (0..6)
        .map(|second| thumbnailer.scrub(request(second)))
        .collect();
    let outcomes: Vec<_> = tickets
        .into_iter()
        .map(|ticket| ticket.completion.wait(Duration::from_secs(10)))
        .collect();

    assert!(outcomes.last().unwrap().is_ok());
    assert!(outcomes.iter().filter(|outcome| outcome.is_err()).count() >= 1);
}

#[test]
fn missing_media_fails_without_hanging() {
    let thumbnailer = Thumbnailer::open(
        MediaSource::new(clips().missing.display().to_string()),
        ContentKey::from_identity("missing"),
        None,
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
}
