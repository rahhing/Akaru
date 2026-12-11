#![cfg(unix)]

use std::{path::PathBuf, sync::OnceLock, time::Duration};

use akaru_player::{
    MediaSource,
    contract::{Clips, generate_clips},
    external::{ExternalPlayerKind, ProgressSource, launch},
};

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-player-clips");
        generate_clips(&directory).expect("ffmpeg generates the contract clips")
    })
}

#[test]
fn tracks_progress_of_an_external_mpv_over_json_ipc() {
    let kind = ExternalPlayerKind::Mpv {
        program: PathBuf::from("mpv"),
        extra_args: ["--no-config", "--vo=null", "--ao=null", "--keep-open=no"]
            .map(str::to_owned)
            .to_vec(),
    };
    let media = MediaSource::new(clips().chaptered.display().to_string())
        .starting_at(Duration::from_secs(2));

    let mut playback = launch(&kind, &media).unwrap();

    let ProgressSource::MpvIpc(tracker) = &playback.progress else {
        panic!("mpv reports progress over JSON IPC");
    };
    let reached = tracker.wait_until(Duration::from_secs(10), |progress, _| {
        progress.duration.is_some() && progress.position >= Duration::from_secs(3)
    });
    let snapshot = tracker.progress();

    tracker.command(&["quit"]).unwrap();

    let closed = tracker.wait_until(Duration::from_secs(10), |_, closed| closed);
    let status = playback.child.wait().unwrap();

    assert!(reached, "{snapshot:?}");
    assert!(snapshot.position >= Duration::from_secs(2));
    assert!(snapshot.fraction().is_some_and(|fraction| fraction > 0.2));
    assert!(closed);
    assert!(status.success());
}
