#![cfg(unix)]

use std::{os::unix::fs::symlink, path::Path, time::Duration};

use akaru_discord::{
    Activity, ActivityKind, Endpoint, Opcode, Presence, PublicImage, read_frame, write_frame,
};
use serde_json::{Value, json};
use tokio::{
    net::UnixListener,
    sync::mpsc,
    time::{self, timeout},
};

fn mock_discord(path: &Path, reject: bool) -> mpsc::UnboundedReceiver<(Opcode, Value)> {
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
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discord-ipc-0");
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
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discord-ipc-0");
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

#[tokio::test]
async fn each_socket_receives_one_update_and_clear_even_with_aliases_and_a_stalled_peer() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("discord-ipc-0");
    let second = dir.path().join("discord-ipc-1");
    let alias = dir.path().join("discord-ipc-2");
    let stalled = dir.path().join("discord-ipc-3");
    let listener = UnixListener::bind(&stalled).unwrap();
    let mut stable = mock_discord(&first, false);
    let mut canary = mock_discord(&second, false);

    symlink(&first, &alias).unwrap();

    let endpoints = [stalled, first.clone(), second, alias, first].map(Endpoint::Socket);
    let presence = Presence::start(&tokio::runtime::Handle::current(), "1234", endpoints.into());

    presence.set(Some(Activity::new(ActivityKind::Watching, "Episode 1")));

    for client in [&mut stable, &mut canary] {
        let (handshake, _) = next(client).await;
        let (_, activity) = next(client).await;

        assert_eq!(handshake, Opcode::Handshake);
        assert_eq!(activity["args"]["activity"]["details"], "Episode 1");
    }

    presence.set(Some(Activity::new(ActivityKind::Watching, "Episode 2")));

    for client in [&mut stable, &mut canary] {
        let (_, activity) = next(client).await;

        assert_eq!(activity["args"]["activity"]["details"], "Episode 2");
    }

    presence.set(None);

    for client in [&mut stable, &mut canary] {
        let (_, clear) = next(client).await;

        assert_eq!(clear["args"]["activity"], Value::Null);
    }

    drop(listener);
    presence.stop().await;

    assert!(stable.try_recv().is_err());
    assert!(canary.try_recv().is_err());
}

#[tokio::test]
async fn late_and_restarted_clients_get_the_current_activity_without_disturbing_others() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("discord-ipc-0");
    let second = dir.path().join("discord-ipc-1");
    let mut stable = mock_discord(&first, false);

    let endpoints = [first, second.clone()].map(Endpoint::Socket);
    let presence = Presence::start(&tokio::runtime::Handle::current(), "1234", endpoints.into());

    presence.set(Some(Activity::new(ActivityKind::Playing, "Reading")));

    let _ = next(&mut stable).await;
    let (_, original) = next(&mut stable).await;

    let mut late = mock_discord(&second, true);

    retry().await;

    let (handshake, _) = next(&mut late).await;
    let (_, latest) = next(&mut late).await;

    assert_eq!(handshake, Opcode::Handshake);
    assert_eq!(latest, original);
    assert!(stable.try_recv().is_err());

    std::fs::remove_file(&second).unwrap();

    let mut restarted = mock_discord(&second, false);

    retry().await;

    let (handshake, _) = next(&mut restarted).await;
    let (_, latest) = next(&mut restarted).await;

    assert_eq!(handshake, Opcode::Handshake);
    assert_eq!(latest, original);
    assert!(stable.try_recv().is_err());

    presence.stop().await;

    for receiver in [&mut stable, &mut restarted] {
        let (_, clear) = next(receiver).await;

        assert_eq!(clear["args"]["activity"], Value::Null);
    }
}

async fn retry() {
    time::pause();
    time::advance(Duration::from_secs(21)).await;
    time::resume();
}

#[tokio::test]
async fn idle_clients_answer_pings_and_reconnect_after_a_close_on_the_same_socket() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&path).unwrap();
    let presence = Presence::start(
        &tokio::runtime::Handle::current(),
        "1234",
        vec![Endpoint::Socket(path)],
    );

    presence.set(Some(Activity::new(ActivityKind::Watching, "A long film")));

    let (mut client, _) = listener.accept().await.unwrap();
    let (hello, _) = read_frame(&mut client).await.unwrap();

    assert_eq!(hello, Opcode::Handshake);

    write_frame(&mut client, Opcode::Frame, &json!({"evt": "READY"}))
        .await
        .unwrap();

    let (_, activity) = read_frame(&mut client).await.unwrap();
    let reply = json!({"nonce": activity["nonce"]});
    let ping = json!({"tick": 1});

    write_frame(&mut client, Opcode::Frame, &reply)
        .await
        .unwrap();
    write_frame(&mut client, Opcode::Ping, &ping).await.unwrap();

    let pong = timeout(Duration::from_secs(2), read_frame(&mut client))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(pong, (Opcode::Pong, ping));

    write_frame(&mut client, Opcode::Close, &json!({}))
        .await
        .unwrap();

    let closed = timeout(Duration::from_secs(2), read_frame(&mut client))
        .await
        .unwrap();

    assert!(closed.is_err());

    retry().await;

    let (mut next, _) = timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let (hello, _) = read_frame(&mut next).await.unwrap();

    assert_eq!(hello, Opcode::Handshake);

    presence.set(None);
    write_frame(&mut next, Opcode::Frame, &json!({"evt": "READY"}))
        .await
        .unwrap();

    let (_, clear) = timeout(Duration::from_secs(2), read_frame(&mut next))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(clear["args"].get("activity"), Some(&Value::Null));

    write_frame(&mut next, Opcode::Frame, &json!({"nonce": clear["nonce"]}))
        .await
        .unwrap();
    presence.stop().await;

    assert!(read_frame(&mut next).await.is_err());
}

async fn accept(listener: &UnixListener) -> tokio::net::UnixStream {
    let (mut client, _) = timeout(Duration::from_secs(3), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let (opcode, _) = read_frame(&mut client).await.unwrap();

    assert_eq!(opcode, Opcode::Handshake);

    write_frame(&mut client, Opcode::Frame, &json!({"evt": "READY"}))
        .await
        .unwrap();
    client
}

#[tokio::test]
async fn timed_out_update_and_rejected_clear_are_retried_until_acknowledged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&path).unwrap();
    let presence = Presence::start(
        &tokio::runtime::Handle::current(),
        "1234",
        vec![Endpoint::Socket(path)],
    );

    presence.set(Some(Activity::new(ActivityKind::Watching, "A long film")));

    let mut client = accept(&listener).await;

    let (_, activity) = read_frame(&mut client).await.unwrap();

    assert_eq!(activity["args"]["activity"]["details"], "A long film");

    time::pause();
    time::advance(Duration::from_secs(6)).await;
    time::resume();

    assert!(
        timeout(Duration::from_secs(1), read_frame(&mut client))
            .await
            .unwrap()
            .is_err()
    );

    presence.set(None);

    let mut retry = accept(&listener).await;

    let (_, clear) = read_frame(&mut retry).await.unwrap();

    assert_eq!(clear["args"]["pid"], activity["args"]["pid"]);
    assert_eq!(clear["args"].get("activity"), Some(&Value::Null));

    write_frame(
        &mut retry,
        Opcode::Frame,
        &json!({"evt":"ERROR","nonce":clear["nonce"]}),
    )
    .await
    .unwrap();

    let mut last = accept(&listener).await;

    let (_, repeated) = read_frame(&mut last).await.unwrap();

    assert_eq!(repeated["args"], clear["args"]);

    write_frame(
        &mut last,
        Opcode::Frame,
        &json!({"nonce":repeated["nonce"]}),
    )
    .await
    .unwrap();
    presence.stop().await;
}

#[tokio::test]
async fn a_clear_overtakes_a_delayed_reply_on_the_original_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&path).unwrap();
    let presence = Presence::start(
        &tokio::runtime::Handle::current(),
        "1234",
        vec![Endpoint::Socket(path)],
    );

    presence.set(Some(Activity::new(ActivityKind::Watching, "A long film")));

    let mut client = accept(&listener).await;

    let (_, activity) = read_frame(&mut client).await.unwrap();

    presence.set(None);

    let (_, clear) = timeout(Duration::from_secs(1), read_frame(&mut client))
        .await
        .unwrap()
        .unwrap();

    assert_ne!(activity["nonce"], clear["nonce"]);
    assert_eq!(clear["args"].get("activity"), Some(&Value::Null));

    for frame in [activity, clear] {
        write_frame(&mut client, Opcode::Frame, &json!({"nonce":frame["nonce"]}))
            .await
            .unwrap();
    }

    presence.stop().await;

    assert!(read_frame(&mut client).await.is_err());
}
