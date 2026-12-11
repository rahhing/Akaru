//! Rendering into caller-owned memory, as picture in picture does.

use std::time::{Duration, Instant};

use akaru_player::{
    MediaSource, PlaybackPhase, PlayerSession, SessionConfig, StartupProfile, SwFormat,
    profile::{AudioOutput, HardwareDecoding},
};

#[test]
fn frames_render_into_padded_caller_memory_in_both_byte_orders() {
    let mut profile = StartupProfile::render_api();

    profile.audio_output = AudioOutput::Null;
    profile.hardware_decoding = HardwareDecoding::Off;

    let session = PlayerSession::start(SessionConfig::new(profile)).unwrap();
    let render = session.render_source().create_sw().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);

    // A solid red test source: no files or ffmpeg needed.
    drop(session.load(MediaSource::new(
        "av://lavfi:color=c=red:size=64x48:rate=10",
    )));

    while session.snapshot().phase != PlaybackPhase::Ready || session.snapshot().video.is_none() {
        assert!(Instant::now() < deadline, "the test source never started");
        std::thread::sleep(Duration::from_millis(20));
    }

    let (width, height, stride) = (64u32, 48u32, 64 * 4 + 64);
    let mut words = vec![0u32; stride / 4 * height as usize];
    let pixels =
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 4) };
    let center = stride * 24 + 32 * 4;

    loop {
        assert!(Instant::now() < deadline, "no frame was rendered");
        render.update();

        if render
            .render_into(width, height, SwFormat::Bgr0, stride, pixels)
            .is_ok()
            && pixels[center + 2] > 200
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(pixels[center] < 50, "blue comes first in bgr0");
    assert!(pixels[center + 1] < 50);

    render
        .render_into(width, height, SwFormat::Rgb0, stride, pixels)
        .unwrap();

    assert!(pixels[center] > 200, "red comes first in rgb0");
    assert!(pixels[center + 2] < 50);
    assert!(
        render
            .render_into(
                width,
                height,
                SwFormat::Rgb0,
                width as usize * 4 - 4,
                pixels
            )
            .is_err(),
        "a stride shorter than a row is refused"
    );
}
