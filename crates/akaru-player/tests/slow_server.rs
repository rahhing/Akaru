use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::Arc,
    thread,
    time::Duration,
};

use akaru_player::{
    MediaSource, PlaybackPhase,
    contract::{HeadlessHarness, Probe},
    tracks::{TrackKind, TrackPlan, TrackPreferences},
};

const PATIENCE: Duration = Duration::from_secs(5);
const START: Duration = Duration::from_secs(39);
const PORTION: usize = 65_536;
const BETWEEN_PORTIONS: Duration = Duration::from_millis(50);

fn episode(directory: &Path) -> Vec<u8> {
    let words = directory.join("words.srt");
    let film = directory.join("film.mkv");
    let lines = (0..29)
        .map(|line| {
            let second = line * 2;

            format!(
                "{}\n00:00:{second:02},000 --> 00:00:{:02},500\nLine\n\n",
                line + 1,
                second + 1
            )
        })
        .collect::<String>();

    fs::write(&words, lines).unwrap();

    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24:duration=60",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=300:duration=60"])
        .args(["-f", "lavfi", "-i", "sine=frequency=500:duration=60"])
        .arg("-i")
        .arg(&words)
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s"])
        .args(["-c:v", "mpeg4", "-b:v", "700k", "-g", "48"])
        .args(["-c:a", "aac", "-c:s", "srt"])
        .args(["-metadata:s:a:0", "language=jpn"])
        .args(["-metadata:s:a:1", "language=eng"])
        .args(["-metadata:s:s:0", "language=eng"])
        .args(["-disposition:s:0", "0"])
        .arg(&film)
        .status()
        .unwrap();

    assert!(status.success());

    fs::read(film).unwrap()
}

fn answer(client: &mut TcpStream, film: &[u8]) {
    let mut request = [0; 4096];

    let length = client.read(&mut request).unwrap_or_default();
    let asked = String::from_utf8_lossy(&request[..length]).to_lowercase();
    let first = asked
        .split_once("bytes=")
        .and_then(|(_, range)| range.split('-').next()?.parse().ok())
        .unwrap_or(0_usize)
        .min(film.len() - 1);

    let _ = write!(
        client,
        "HTTP/1.1 206 Partial Content\r\nContent-Type: video/x-matroska\r\n\
         Accept-Ranges: bytes\r\nConnection: close\r\n\
         Content-Range: bytes {first}-{}/{}\r\nContent-Length: {}\r\n\r\n",
        film.len() - 1,
        film.len(),
        film.len() - first
    );

    for portion in film[first..].chunks(PORTION) {
        if client.write_all(portion).is_err() {
            return;
        }
        thread::sleep(BETWEEN_PORTIONS);
    }
}

fn serve(film: Vec<u8>) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let film = Arc::new(film);

    thread::spawn(move || {
        for client in server.incoming() {
            let mut client = client.unwrap();
            let film = film.clone();

            thread::spawn(move || answer(&mut client, &film));
        }
    });

    format!("http://{address}/film.mkv")
}

#[test]
fn a_film_from_a_slow_server_plays_with_the_wanted_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let address = serve(episode(dir.path()));
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    let english = || vec!["en".to_owned()];
    let source = MediaSource::new(address)
        .starting_at(START)
        .with_tracks(TrackPlan {
            preferences: TrackPreferences {
                audio_languages: english(),
                subtitle_languages: english(),
                ..TrackPreferences::default()
            },
            ..TrackPlan::default()
        });

    probe.session.load(source).wait(PATIENCE).unwrap();

    let first = probe
        .wait_for("an opened film", |s| s.phase == PlaybackPhase::Ready)
        .unwrap();
    let playing = probe
        .wait_for("two seconds of the film", |s| {
            s.phase == PlaybackPhase::Ready && s.position > START + Duration::from_secs(2)
        })
        .unwrap();
    let language = |kind| {
        playing
            .selected_track(kind)
            .and_then(|track| track.language.clone())
    };

    assert!(
        first.position + Duration::from_secs(1) > START,
        "opened at {:?}",
        first.position
    );
    assert_eq!(language(TrackKind::Audio).as_deref(), Some("eng"));
    assert_eq!(language(TrackKind::Subtitle).as_deref(), Some("eng"));
}
