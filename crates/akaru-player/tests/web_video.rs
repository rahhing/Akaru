use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use akaru_player::{
    ExternalSubtitle, MediaSource, PlaybackPhase, PlayerCommand, PlayerSnapshot, SeekMode,
    SeekTarget,
    contract::{HeadlessHarness, Probe},
};

const PATIENCE: Duration = Duration::from_secs(5);
const SAMPLES_PER_SECOND: u32 = 48000;
const SECONDS: u32 = 60;

fn silence() -> Vec<u8> {
    let samples = SAMPLES_PER_SECOND * SECONDS;
    let mut file = Vec::new();

    file.extend(b"RIFF");
    file.extend((36 + samples).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(SAMPLES_PER_SECOND.to_le_bytes());
    file.extend(SAMPLES_PER_SECOND.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(8_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(samples.to_le_bytes());
    file.resize(file.len() + samples as usize, 128);
    file
}

fn serve(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let answer = Arc::new(answer);

    thread::spawn(move || {
        for client in server.incoming() {
            let mut client = client.unwrap();
            let answer = answer.clone();

            thread::spawn(move || {
                let mut request = [0; 4096];

                let length = client.read(&mut request).unwrap_or_default();

                answer(&String::from_utf8_lossy(&request[..length]), &mut client);
            });
        }
    });

    format!("http://{address}")
}

fn refuse(client: &mut TcpStream) {
    let _ = client
        .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
}

fn send_part(asked: &str, client: &mut TcpStream, most: usize) {
    send_part_of(&silence(), asked, client, most);
}

fn send_part_of(film: &[u8], asked: &str, client: &mut TcpStream, most: usize) {
    let first = asked
        .split_once("bytes=")
        .and_then(|(_, range)| range.split('-').next()?.parse().ok())
        .unwrap_or(0_usize);

    let end = film.len().min(first + most);

    let _ = write!(
        client,
        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\n\
         Content-Range: bytes {first}-{}/{}\r\nContent-Length: {}\r\n\r\n",
        film.len() - 1,
        film.len(),
        film.len() - first
    );
    let _ = client.write_all(&film[first..end]);
}

#[test]
fn an_expired_stream_is_distinct_from_a_missing_file() {
    let address = serve(|_, client| refuse(client));
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();
    let source = MediaSource::new(format!("{address}/expired.mp4"));

    probe.session.load(source).wait(PATIENCE).unwrap();

    let failed = probe
        .wait_for("forbidden", |s| s.phase == PlaybackPhase::Failed)
        .unwrap();

    assert!(failed.address_refused);
    assert_eq!(failed.http_error, Some(403));

    let dir = tempfile::tempdir().unwrap();
    let absent = MediaSource::new(dir.path().join("missing.mp4").display().to_string());

    probe.session.load(absent).wait(PATIENCE).unwrap();

    let missing = probe
        .wait_for("missing", |s| {
            s.phase == PlaybackPhase::Failed && s.playlist_entry_id != failed.playlist_entry_id
        })
        .unwrap();

    assert!(!missing.address_refused);
    assert_eq!(missing.http_error, None);
}

#[test]
fn a_stream_that_expires_while_it_plays_says_so() {
    let expired = Arc::new(AtomicBool::new(false));
    let late = expired.clone();
    let address = serve(move |asked, client| {
        if late.load(Ordering::SeqCst) {
            refuse(client);
            return;
        }

        send_part(asked, client, 5 * SAMPLES_PER_SECOND as usize);
        while !late.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(5));
        }
    });

    let source = MediaSource::new(format!("{address}/film.wav"));
    let probe = Probe::open(&HeadlessHarness, source).unwrap();

    assert!(!probe.session.snapshot().address_refused);

    expired.store(true, Ordering::SeqCst);

    let ended = probe
        .wait_for("the end of what was loaded", |s| {
            s.phase == PlaybackPhase::Ended
        })
        .unwrap();

    assert!(ended.address_refused);
    assert!(ended.is_cut_off());
    assert!(!ended.has_ended());
    assert!(ended.position < Duration::from_secs(6));
    assert_eq!(ended.duration, Some(Duration::from_secs(60)));
}

fn pictures() -> Vec<u8> {
    let mut film = b"YUV4MPEG2 W16 H16 F10:1 Ip A1:1 C420jpeg\n".to_vec();

    for number in 0..SECONDS * 10 {
        film.extend(b"FRAME\n");
        film.resize(film.len() + 16 * 16 * 3 / 2, number.to_le_bytes()[0]);
    }

    film
}

fn film_that_ends_in_the_middle(leave: fn(&mut TcpStream)) -> PlayerSnapshot {
    let gone = Arc::new(AtomicBool::new(false));
    let away = gone.clone();
    let film = pictures();

    let address = serve(move |asked, client| {
        if away.load(Ordering::SeqCst) {
            leave(client);
        } else {
            let most = film.len() / 2;

            send_part_of(&film, asked, client, most);

            while !away.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
        }
    });

    let source = MediaSource::new(format!("{address}/film.y4m"));
    let probe = Probe::open(&HeadlessHarness, source).unwrap();

    gone.store(true, Ordering::SeqCst);
    probe
        .session
        .send(PlayerCommand::Seek {
            target: SeekTarget::Absolute(Duration::from_secs(45)),
            mode: SeekMode::Exact,
        })
        .wait(PATIENCE)
        .unwrap();

    let ended = probe
        .wait_for("the end of a jump into nothing", |s| {
            s.phase == PlaybackPhase::Ended
        })
        .unwrap();

    PlayerSnapshot::clone(&ended)
}

#[test]
fn a_jump_that_finds_nothing_breaks_off_where_it_leads() {
    let refused = film_that_ends_in_the_middle(refuse);

    assert_eq!(refused.http_error, Some(403));
    assert!(refused.is_cut_off());
    assert_eq!(refused.position, Duration::from_secs(45));
}

#[test]
fn a_server_that_never_answers_is_not_the_end_of_a_film() {
    let silent = film_that_ends_in_the_middle(|_| {});

    assert_eq!(silent.http_error, None);
    assert!(silent.connection_lost);
    assert!(silent.is_cut_off());
    assert_eq!(silent.position, Duration::from_secs(45));
}

#[test]
fn a_film_that_reaches_its_end_was_not_cut_off() {
    let address = serve(|asked, client| send_part(asked, client, usize::MAX / 2));
    let source =
        MediaSource::new(format!("{address}/film.wav")).starting_at(Duration::from_secs(59));
    let probe = Probe::open(&HeadlessHarness, source).unwrap();

    let ended = probe
        .wait_for("the end of the film", |s| s.phase == PlaybackPhase::Ended)
        .unwrap();

    assert!(ended.has_ended());
    assert!(!ended.is_cut_off());
}

#[test]
fn a_refused_subtitle_says_nothing_about_the_video() {
    let address = serve(|asked, client| {
        if asked.contains("/film.wav") {
            send_part(asked, client, usize::MAX / 2);
        } else {
            refuse(client);
        }
    });

    let source = MediaSource::new(format!("{address}/film.wav")).with_subtitle(ExternalSubtitle {
        uri: format!("{address}/words.vtt"),
        language: None,
        title: None,
        shown: false,
    });
    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();

    probe.session.load(source).wait(PATIENCE).unwrap();
    probe
        .wait_event("the subtitle was refused", |event| {
            format!("{event:?}").contains("external file")
        })
        .unwrap();

    let playing = probe
        .wait_for("playing", |s| s.position > Duration::from_millis(500))
        .unwrap();

    assert!(!playing.address_refused);
    assert_eq!(playing.http_error, None);
}
