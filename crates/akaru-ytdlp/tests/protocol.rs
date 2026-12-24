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
