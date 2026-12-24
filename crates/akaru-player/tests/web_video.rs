use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use akaru_player::{
    MediaSource, PlaybackPhase,
    contract::{HeadlessHarness, Probe},
};

#[test]
fn an_expired_stream_is_distinct_from_a_missing_file() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let reply = thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut buffer = [0; 4096];

        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();

        let _ = client.read(&mut buffer).unwrap();

        client
            .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });

    let probe = Probe::start(&HeadlessHarness, |config| config).unwrap();
    let source = MediaSource::new(format!("http://{address}/expired.mp4"));

    probe
        .session
        .load(source)
        .wait(Duration::from_secs(3))
        .unwrap();

    let failed = probe
        .wait_for("forbidden", |s| s.phase == PlaybackPhase::Failed)
        .unwrap();

    assert!(failed.http_forbidden);

    reply.join().unwrap();

    let dir = tempfile::tempdir().unwrap();
    let absent = MediaSource::new(dir.path().join("missing.mp4").display().to_string());

    probe
        .session
        .load(absent)
        .wait(Duration::from_secs(3))
        .unwrap();

    let missing = probe
        .wait_for("missing", |s| {
            s.phase == PlaybackPhase::Failed && s.playlist_entry_id != failed.playlist_entry_id
        })
        .unwrap();

    assert!(!missing.http_forbidden);
}
