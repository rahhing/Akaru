use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use akaru_app::{
    AniListId, EpisodeCard, EpisodeRef, PresencePreferences, TitleKey, streaming::StreamingSource,
};
use akaru_discord::{Endpoint, Opcode, read_frame, write_frame};
use serde_json::{Value, json};
use slint::ComponentHandle;
use tokio::{net::UnixListener, sync::oneshot};

use super::setup;
use crate::{
    Options, VideoData,
    navigation::{Page, PlayRequest, RAIL_SETTINGS},
    playback,
    router::Video,
    start_session,
};

#[derive(Clone, Copy)]
enum Reply {
    Normal,
    Disconnect,
    Silent,
}

async fn discord(path: &Path, mode: Reply) -> Receiver<Value> {
    let listener = UnixListener::bind(path).unwrap();
    let (send, received) = channel();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            while let Ok((opcode, payload)) = read_frame(&mut stream).await {
                let reply = if opcode == Opcode::Handshake {
                    json!({"evt": "READY"})
                } else {
                    assert_eq!(payload["cmd"], "SET_ACTIVITY");
                    assert_eq!(payload["args"]["pid"], std::process::id());

                    let activity = payload["args"].get("activity").unwrap();

                    send.send(activity.clone()).unwrap();
                    if !activity.is_null() {
                        match mode {
                            Reply::Normal => {}
                            Reply::Disconnect => break,
                            Reply::Silent => continue,
                        }
                    }
                    json!({"nonce": payload["nonce"]})
                };

                if write_frame(&mut stream, Opcode::Frame, &reply)
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    });
    received
}

#[derive(Clone, Copy)]
enum Exit {
    Back,
    Stop,
    Rail,
    UpNext,
    Disable,
    Shutdown,
}

fn exercise(exit: Exit, reply: Reply) {
    const CHILD: &str = "AKARU_PRESENCE_EXIT_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );

        return;
    }

    let options =
        Options::parse(["--offline".into(), "--size".into(), "640x400".into()].into_iter())
            .unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = start_session(&ui, &options, Video::Headless).unwrap();
    let router = &session.router;
    let ctx = router.context();
    let dir = tempfile::tempdir().unwrap();
    let paths = [0, 1].map(|index| dir.path().join(format!("discord-ipc-{index}")));

    let stable = session.runtime.block_on(discord(&paths[0], Reply::Normal));
    let canary = session.runtime.block_on(discord(&paths[1], reply));
    let request = PlayRequest::Local(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4"),
    );
    let mut prepared = session
        .runtime
        .block_on(playback::prepare(&session.app, request.clone(), None))
        .unwrap();

    let (poster, pending) = oneshot::channel();
    let video = ui.global::<VideoData>();
    let wait = |name: &str, predicate: &dyn Fn() -> bool| {
        let start = Instant::now();

        while !predicate() {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Timed out waiting for {name}"
            );

            pump.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    ctx.presence.test_poster.replace(Some(pending));
    ctx.presence
        .test_endpoints
        .replace(paths.map(Endpoint::Socket).into());
    ctx.configure_presence(
        &ui,
        PresencePreferences {
            discord: true,
            ..Default::default()
        },
    );
    router.start(Page::Home);
    wait("home", &|| !router.loading());

    if matches!(exit, Exit::UpNext) {
        let episode = |number| EpisodeCard {
            title_key: TitleKey::AniList(AniListId::new(900_000_001)),
            reference: EpisodeRef::Main { number },
            season: None,
            title: format!("Episode {number}"),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: Vec::new(),
        };

        ctx.offline.set(false);
        prepared.streaming = Some(Box::new(playback::stream_fixture(
            &session.app,
            episode(1),
            [episode(1), episode(2)].into_iter().collect(),
            StreamingSource::Online,
            false,
        )));
    }

    router.open_prepared(request, prepared);
    for client in [&stable, &canary] {
        wait("watching", &|| {
            client.try_recv().is_ok_and(|activity| {
                activity["type"] == 3 && activity["timestamps"]["start"].is_number()
            })
        });
    }

    match exit {
        Exit::Back => video.invoke_back(),
        Exit::Stop => ctx.stop_playback(),
        Exit::Rail => ui.invoke_navigate(RAIL_SETTINGS),
        Exit::UpNext => {
            video.invoke_seek_to(0.94);
            wait("Up Next", &|| !video.get_up_next().is_empty());
        }
        Exit::Disable => ctx.configure_presence(&ui, PresencePreferences::default()),
        Exit::Shutdown => {
            router.shutdown_services();
            router.leave();
        }
    }

    if matches!(exit, Exit::Back | Exit::Stop | Exit::Rail) {
        wait("navigation away from the player", &|| {
            !matches!(router.current(), Page::Player(_))
        });
    }

    for (name, client) in [("stable clear", &stable), ("canary clear", &canary)] {
        wait(name, &|| {
            client.try_recv().is_ok_and(|activity| activity.is_null())
        });
    }

    assert!(ctx.presence.test_poster.borrow().is_none());

    poster
        .send("https://s4.anilist.co/late.jpg".into())
        .unwrap();
    pump.run_for(Duration::from_millis(600));
    router.leave();
    router.shutdown_services();

    assert!(stable.try_recv().is_err());
    assert!(canary.try_recv().is_err());
}

#[test]
fn back_clears_both_clients() {
    exercise(Exit::Back, Reply::Normal);
}

#[test]
fn stop_clears_a_disconnected_client() {
    exercise(Exit::Stop, Reply::Disconnect);
}

#[test]
fn rail_clears_both_clients() {
    exercise(Exit::Rail, Reply::Normal);
}

#[test]
fn episode_end_clears_while_up_next_is_visible() {
    exercise(Exit::UpNext, Reply::Normal);
}

#[test]
fn shutdown_clears_even_with_a_missing_reply() {
    exercise(Exit::Shutdown, Reply::Silent);
}

#[test]
fn disabling_sharing_clears_and_suppresses_late_artwork() {
    exercise(Exit::Disable, Reply::Normal);
}
