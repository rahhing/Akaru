#![cfg(unix)]

use std::{path::PathBuf, time::Duration};

use akaru_discord::{
    Activity, ActivityKind, Endpoint, Opcode, Presence, PublicImage, read_frame, write_frame,
};
use serde_json::{Value, json};
use tokio::{net::UnixListener, sync::mpsc, time::timeout};

fn socket_path(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("akaru-discord-test-{}-{name}", std::process::id()));

    let _ = std::fs::remove_dir_all(&directory);

    std::fs::create_dir_all(&directory).unwrap();
    directory.join("discord-ipc-0")
}

fn mock_discord(path: &PathBuf, reject: bool) -> mpsc::UnboundedReceiver<(Opcode, Value)> {
    let listener = UnixListener::bind(path).unwrap();
    let (frames, received) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let frames = frames.clone();

            tokio::spawn(async move {
                while let Ok((opcode, payload)) = read_frame(&mut stream).await {
                    let _ = frames.send((opcode, payload.clone()));

                    let reply = match opcode {
                        Opcode::Handshake => {
                            json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } })
                        }
                        _ if reject => json!({
                            "cmd": "SET_ACTIVITY",
                            "evt": "ERROR",
                            "nonce": payload["nonce"],
                            "data": { "code": 4000, "message": "invalid activity" },
                        }),
                        _ => {
                            json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": payload["nonce"], "data": {} })
                        }
                    };

                    if write_frame(&mut stream, Opcode::Frame, &reply)
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    });

    received
}

async fn next(received: &mut mpsc::UnboundedReceiver<(Opcode, Value)>) -> (Opcode, Value) {
    timeout(Duration::from_secs(5), received.recv())
        .await
        .expect("the mock Discord received a frame")
        .expect("the mock Discord is running")
}

#[tokio::test(flavor = "multi_thread")]
async fn presence_handshakes_sets_and_clears_the_activity() {
    let path = socket_path("set");
    let mut received = mock_discord(&path, false);
    let presence = Presence::start(
        &tokio::runtime::Handle::current(),
        "1234",
        vec![
            Endpoint::Socket(path.with_file_name("discord-ipc-9")),
            Endpoint::Socket(path.clone()),
        ],
    );
    let mut activity = Activity::new(ActivityKind::Watching, "Frieren");

    activity.state = Some("Episode 9".into());
    activity.image = PublicImage::new("https://s4.anilist.co/cover.jpg");
    presence.set(Some(activity));

    let (handshake, hello) = next(&mut received).await;
    let (frame, set) = next(&mut received).await;

    assert_eq!(handshake, Opcode::Handshake);
    assert_eq!(hello, json!({ "v": 1, "client_id": "1234" }));
    assert_eq!(frame, Opcode::Frame);
    assert_eq!(set["cmd"], "SET_ACTIVITY");
    assert_eq!(set["args"]["pid"], std::process::id());
    assert_eq!(set["args"]["activity"]["details"], "Frieren");
    assert_eq!(set["args"]["activity"]["type"], 3);
    assert_eq!(
        set["args"]["activity"]["assets"]["large_image"],
        "https://s4.anilist.co/cover.jpg"
    );

    presence.set(None);

    let (_, cleared) = next(&mut received).await;

    assert_eq!(cleared["cmd"], "SET_ACTIVITY");
    assert_eq!(cleared["args"]["activity"], Value::Null);

    presence.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_discord_is_not_an_error_and_a_rejection_reconnects_later() {
    let path = socket_path("reject");
    let presence = Presence::start(
        &tokio::runtime::Handle::current(),
        "1234",
        vec![Endpoint::Socket(path.clone())],
    );

    presence.set(Some(Activity::new(
        ActivityKind::Listening,
        "Signal at Dusk",
    )));
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut received = mock_discord(&path, true);

    presence.set(Some(Activity::new(ActivityKind::Listening, "Low Orbit")));

    let (handshake, _) = next(&mut received).await;
    let (_, rejected) = next(&mut received).await;

    assert_eq!(handshake, Opcode::Handshake);
    assert_eq!(rejected["args"]["activity"]["details"], "Low Orbit");
    assert_eq!(rejected["args"]["activity"]["type"], 2);

    presence.stop().await;
}
