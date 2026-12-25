use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use akaru_player::{
    MediaSource, PlaybackPhase, PlayerCommand, PlayerSession, SessionConfig, StartupProfile,
    SwFormat, SwRenderContext,
    contract::generate_clips,
    profile::{AudioOutput, HardwareDecoding},
};

const NO_PICTURE_BEFORE_ITS_TIME: (&str, &str) = ("video-timing-offset", "0");

fn silent_session(options: &[(&str, &str)]) -> PlayerSession {
    let mut profile = StartupProfile::render_api();

    profile.audio_output = AudioOutput::Null;
    profile.hardware_decoding = HardwareDecoding::Off;
    profile.extra.extend(
        options
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into())),
    );

    PlayerSession::start(SessionConfig::new(profile)).unwrap()
}

fn wait_until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);

    while !holds() {
        assert!(Instant::now() < deadline, "waited in vain: {what}");

        std::thread::sleep(Duration::from_millis(20));
    }
}

fn draws_a_picture(render: &SwRenderContext) -> bool {
    let (width, height, stride) = (64u32, 48u32, 64 * 4);

    let mut words = vec![0u32; stride / 4 * height as usize];

    let pixels =
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 4) };

    render.update();

    render
        .render_into(width, height, SwFormat::Rgb0, stride, pixels)
        .is_ok()
        && pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|[red, green, blue, _]| red.max(green).max(blue) > &100)
}

#[test]
fn a_paused_film_gets_its_picture_back_with_the_next_render_context() {
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-player-clips");
    let clips = generate_clips(&directory).expect("ffmpeg generates the contract clips");

    let session = silent_session(&[NO_PICTURE_BEFORE_ITS_TIME]);
    let source = session.render_source();
    let before = source.create_sw().unwrap();

    drop(session.load(MediaSource::new(clips.chaptered.display().to_string())));

    wait_until("a second of the film", || {
        draws_a_picture(&before) && session.snapshot().position > Duration::from_secs(1)
    });

    drop(session.send(PlayerCommand::Pause));

    wait_until("a paused film", || session.snapshot().paused);

    drop(before);

    let after = source.create_sw().unwrap();

    source.show_the_picture_again().unwrap();

    wait_until("the picture after the absence", || draws_a_picture(&after));

    assert!(session.snapshot().paused);
}

#[test]
fn frames_render_into_padded_caller_memory_in_both_byte_orders() {
    let session = silent_session(&[]);
    let render = session.render_source().create_sw().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);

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
