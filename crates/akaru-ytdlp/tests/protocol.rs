use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use akaru_web_video::{Event, Request, WebLink, WebVideoError};

fn send(request: &Request) -> Event {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akaru-ytdlp"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let mut answer = None;

    writeln!(input, "{}", serde_json::to_string(request).unwrap()).unwrap();
    for line in output.lines() {
        let event: Event = serde_json::from_str(&line.unwrap()).unwrap();

        assert!(answer.is_none());
        if !matches!(event, Event::Progress(_)) {
            answer = Some(event);
        }
    }

    assert!(child.wait().unwrap().success());
    answer.unwrap()
}

#[test]
fn direct_file_resumes_with_a_range_and_emits_only_json() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let mut resumed = false;

        for connection in listener.incoming() {
            let mut socket = connection.unwrap();

            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();

            let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();

            let Some(first) = lines.next() else { break };
            let first = first.unwrap();
            let headers = lines
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            let range = headers.contains("range: bytes=3-");

            assert!(!headers.contains("cookie:"));

            resumed |= range;

            let (status, data) = if range {
                ("206 Partial Content\r\nContent-Range: bytes 3-5/6", "456")
            } else {
                ("200 OK", "123456")
            };

            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).unwrap();
            if !first.starts_with("HEAD") {
                let _ = socket.write_all(data.as_bytes());
            }
        }
        resumed
    });
    let url = WebLink::parse(&format!("http://{address}/sample.mp4")).unwrap();
    let directory =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("direct-{}", std::process::id()));
    let file = directory.join("sample.mp4");

    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("sample.mp4.part"), b"123").unwrap();

    let Event::Video(video) = send(&Request::LookUp { url: url.clone() }) else {
        panic!()
    };
    let reply = send(&Request::Download {
        url,
        choice: video.qualities[0].choice.clone(),
        file: file.clone(),
        subtitles: Vec::new(),
    });

    drop(TcpStream::connect(address).unwrap());

    assert!(server.join().unwrap());
    assert!(
        matches!(reply, Event::Done(ref done) if done.bytes == 6 && done.file == file),
        "{reply:?}"
    );
    assert_eq!(fs::read(&file).unwrap(), b"123456");

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unsupported_addresses_are_rejected_before_extraction() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akaru-ytdlp"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut input = child.stdin.take().unwrap();

    writeln!(input, r#"{{"type":"look_up","url":"file:///local"}}"#).unwrap();

    let output = child.wait_with_output().unwrap();
    let event: Event = serde_json::from_slice(&output.stdout).unwrap();

    assert_eq!(
        event,
        Event::Failed {
            reason: WebVideoError::InvalidReply
        }
    );
}

#[cfg(target_os = "linux")]
fn serve_a_film(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> WebLink {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    thread::spawn(move || {
        for connection in listener.incoming() {
            let mut socket = connection.unwrap();

            let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();

            let Some(Ok(asked)) = lines.next() else {
                continue;
            };

            for line in lines.by_ref() {
                if line.is_ok_and(|line| line.is_empty()) {
                    break;
                }
            }

            let body = answer(&asked);
            let kind = if asked.contains(".m3u8") {
                "application/vnd.apple.mpegurl"
            } else {
                "video/mp2t"
            };

            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            if !asked.starts_with("HEAD") {
                let _ = socket.write_all(&body);
            }
        }
    });

    WebLink::parse(&format!("http://{address}/film.m3u8")).unwrap()
}

#[cfg(target_os = "linux")]
fn pieces(names: impl Iterator<Item = String>) -> String {
    let pieces: String = names
        .map(|name| format!("#EXTINF:4,\n{name}.ts\n"))
        .collect();

    format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n{pieces}#EXT-X-ENDLIST\n"
    )
}

#[cfg(target_os = "linux")]
fn separate_sound(asked: &str) -> Vec<u8> {
    if asked.contains("/film.m3u8") {
        "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"sound\",NAME=\"Sound\",DEFAULT=YES,URI=\"sound.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\",AUDIO=\"sound\"\npicture.m3u8\n".into()
    } else if let Some(name) = ["sound", "picture"]
        .into_iter()
        .find(|name| asked.contains(&format!("/{name}.m3u8")))
    {
        pieces([name.to_owned()].into_iter()).into()
    } else {
        "G".repeat(188 * 8).into()
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_film_paused_again_and_again_holds_each_piece_once() {
    const PIECES: u8 = 60;

    let piece = |number: u8| [&b"G"[..], &[number; 187]].concat().repeat(8);
    let url = serve_a_film(move |asked| {
        let number = asked
            .split(['/', '.'])
            .find_map(|part| part.strip_prefix("piece")?.parse().ok());

        let Some(number) = number else {
            return pieces((0..PIECES).map(|number| format!("piece{number}"))).into();
        };

        thread::sleep(Duration::from_millis(15));
        piece(number)
    });
    let directory =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("paused-{}", std::process::id()));
    let file = directory.join("film.mp4");

    fs::create_dir_all(&directory).unwrap();

    let Event::Video(video) = send(&Request::LookUp { url: url.clone() }) else {
        panic!()
    };
    let request = serde_json::to_string(&Request::Download {
        url,
        choice: video.qualities[0].choice.clone(),
        file: file.clone(),
        subtitles: Vec::new(),
    })
    .unwrap();

    let mut pauses = 0;

    while !file.exists() {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akaru-ytdlp"))
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let mut input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());

        writeln!(input.as_mut().unwrap(), "{request}").unwrap();
        for _ in output.lines() {
            pauses += usize::from(input.take().is_some());
        }

        assert!(child.wait().unwrap().success());
        assert!(pauses < 30);
    }

    assert!(pauses > 1);
    assert!(fs::read(&file).unwrap() == (0..PIECES).flat_map(piece).collect::<Vec<_>>());

    fs::remove_dir_all(directory).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn an_abandoned_helper_ends_its_ffmpeg() {
    use std::{os::unix::fs::PermissionsExt, time::Instant};

    use akaru_web_video::Step;

    let directory =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("joining-{}", std::process::id()));
    let ffmpeg = directory.join("ffmpeg");
    let note = directory.join("pid");
    let file = directory.join("film.mp4");

    fs::create_dir_all(&directory).unwrap();
    fs::write(
        &ffmpeg,
        "#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'ffmpeg version 8.0'; exit 0; fi\necho $$ > \"${0%/*}/pid\"\nexec /bin/sleep 60\n",
    )
    .unwrap();
    fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();

    let start = |request: &Request| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akaru-ytdlp"))
            .env_clear()
            .env("PATH", &directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let mut input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());

        writeln!(input, "{}", serde_json::to_string(request).unwrap()).unwrap();
        (child, input, output)
    };
    let url = serve_a_film(separate_sound);

    let (mut looking, input, output) = start(&Request::LookUp { url: url.clone() });
    let answer = output.lines().next().unwrap().unwrap();

    drop(input);

    assert!(looking.wait().unwrap().success());

    let Event::Video(video) = serde_json::from_str(&answer).unwrap() else {
        panic!("{answer}")
    };
    let choice = video
        .qualities
        .iter()
        .map(|quality| quality.choice.clone())
        .find(|choice| choice.audio.is_some())
        .unwrap();
    let (mut joining, input, output) = start(&Request::Download {
        url,
        choice,
        file,
        subtitles: Vec::new(),
    });
    let begun = output.lines().map(Result::unwrap).any(|line| {
        matches!(
            serde_json::from_str(&line).unwrap(),
            Event::Progress(progress) if progress.step == Step::Joining
        )
    });
    let deadline = Instant::now() + Duration::from_secs(10);

    assert!(begun);

    let process = loop {
        let pid = fs::read_to_string(&note).unwrap_or_default();

        if pid.ends_with('\n') {
            break PathBuf::from("/proc").join(pid.trim());
        }

        assert!(Instant::now() < deadline);

        thread::sleep(Duration::from_millis(5));
    };

    assert!(process.exists());

    drop(input);

    assert!(joining.wait().unwrap().success());
    assert!(!process.exists());

    fs::remove_dir_all(directory).unwrap();
}
