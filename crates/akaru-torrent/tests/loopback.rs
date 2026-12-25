#![cfg(target_os = "linux")]

use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    num::NonZeroU32,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use akaru_player::{
    ContentKey, PlayerCommand, PlayerEvent, PlayerSession, SeekMode, SeekTarget, SessionConfig,
    StartupProfile, Storyboard, StoryboardStatus, SwRenderContext, Thumbnailer,
    profile::AudioOutput, thumbnail::ThumbnailerOptions,
};
use akaru_torrent::{AddTorrent, AddTorrentOptions, SessionOptions, TorrentSession, TorrentShelf};
use librqbit::{
    CreateTorrentOptions, ListenerMode, ListenerOptions, create_torrent,
    spawn_utils::BlockingSpawner,
};
use tempfile::tempdir;
use tokio::time::{sleep, timeout};

const DEADLINE: Duration = Duration::from_secs(30);

fn generate_clip(path: &Path) {
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=640x360:rate=24",
            "-vf",
            "noise=alls=24:allf=t+u",
            "-t",
            "12",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
            "-g",
            "12",
            "-threads",
            "1",
        ])
        .arg(path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn local_options(listen: bool) -> SessionOptions {
    limited_options(listen, 16 * 1024 * 1024)
}

fn limited_options(listen: bool, download_bps: u32) -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ratelimits: librqbit::limits::LimitsConfig {
            download_bps: (!listen).then(|| NonZeroU32::new(download_bps).unwrap()),
            ..Default::default()
        },
        ipv4_only: true,
        listen: listen.then_some(ListenerOptions {
            listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            mode: ListenerMode::TcpOnly,
            ..ListenerOptions::default()
        }),
        ..SessionOptions::default()
    }
}

fn draw_frame(render: &SwRenderContext) -> bool {
    if !render.update().new_frame {
        return false;
    }

    render
        .render_rgba(192, 108)
        .unwrap()
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[..3] != [0, 0, 0])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plays_and_seeks_synthetic_clip_from_a_loopback_peer() {
    let dir = tempdir().unwrap();
    let seed_dir = dir.path().join("seed");
    let stream_dir = dir.path().join("stream");

    fs::create_dir(&seed_dir).unwrap();
    fs::create_dir(&stream_dir).unwrap();

    let clip = seed_dir.join("sample.mp4");

    generate_clip(&clip);

    let size = fs::metadata(&clip).unwrap().len();
    let torrent = create_torrent(
        &clip,
        CreateTorrentOptions {
            piece_length: Some(64 * 1024),
            ..CreateTorrentOptions::default()
        },
        &BlockingSpawner::new(4),
    )
    .await
    .unwrap();
    let metainfo = dir.path().join("sample.torrent");

    fs::write(&metainfo, torrent.as_bytes().unwrap()).unwrap();

    let seed = TorrentSession::start(seed_dir, local_options(true))
        .await
        .unwrap();
    let address = seed.listen_addr().unwrap();

    assert!(address.ip().is_loopback());

    let hash = seed
        .add(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            AddTorrentOptions {
                overwrite: true,
                ..AddTorrentOptions::default()
            },
        )
        .await
        .unwrap();

    timeout(DEADLINE, seed.wait_until_complete(hash))
        .await
        .unwrap()
        .unwrap();

    let client = TorrentSession::start(stream_dir.clone(), local_options(false))
        .await
        .unwrap();
    let restarts = Arc::new(AtomicUsize::new(0));
    let events = Arc::clone(&restarts);
    let listener = Arc::new(move |event: &PlayerEvent| {
        if event == &PlayerEvent::PlaybackRestarted {
            events.fetch_add(1, Ordering::Release);
        }
        if matches!(event, PlayerEvent::EndOfFile { error: Some(_), .. }) {
            eprintln!("{event:?}");
        }
    });
    let mut profile = StartupProfile::render_api();

    profile.audio_output = AudioOutput::Disabled;
    profile.start_paused = true;
    profile
        .extra
        .push(("demuxer-seekable-cache".into(), "no".into()));

    let player = PlayerSession::start(SessionConfig::new(profile).with_listener(listener)).unwrap();
    let render = player.render_source().create_sw().unwrap();

    client.register_protocol(&player).unwrap();

    assert!(!stream_dir.join("sample.mp4").exists());

    let start = Instant::now();
    let received = client
        .add(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            AddTorrentOptions {
                initial_peers: Some(vec![address]),
                ..AddTorrentOptions::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(received, hash);

    let prepared = client.prepare(hash, 0, DEADLINE).await.unwrap();
    let index_ready = start.elapsed();

    player.load(prepared.media_source()).await.unwrap();

    timeout(DEADLINE, async {
        while !draw_frame(&render) {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("no rendered video frame");

    let first_frame = start.elapsed();
    let downloaded = prepared.downloaded_bytes();

    assert!(downloaded > 0 && downloaded < size);

    timeout(DEADLINE, async {
        while restarts.load(Ordering::Acquire) == 0 {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("initial playback did not restart");

    println!(
        "clip {size} bytes, startup gate {:.1} ms, first frame {:.1} ms, downloaded {} bytes",
        index_ready.as_secs_f64() * 1000.,
        first_frame.as_secs_f64() * 1000.,
        downloaded,
    );

    for (label, position) in [("start", 0.125), ("middle", 6.0), ("near end", 11.5)] {
        let start = Instant::now();
        let before = restarts.load(Ordering::Acquire);

        player
            .send(PlayerCommand::Seek {
                target: SeekTarget::Absolute(Duration::from_secs_f64(position)),
                mode: SeekMode::Exact,
            })
            .await
            .unwrap();

        let actual = timeout(DEADLINE, async {
            let mut frame_drawn = false;

            loop {
                frame_drawn |= draw_frame(&render);

                let actual = player.snapshot().position;

                if restarts.load(Ordering::Acquire) > before
                    && frame_drawn
                    && (actual.as_secs_f64() - position).abs() <= 0.075
                {
                    break actual;
                }

                sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("seek did not restart playback at the requested position");

        println!(
            "{label} seek {:.1} ms at {:.3} s",
            start.elapsed().as_secs_f64() * 1000.,
            actual.as_secs_f64()
        );
    }

    println!(
        "protocol served {} bytes across {} seeks",
        prepared.bytes_read(),
        prepared.seeks()
    );

    assert!(prepared.bytes_read() > 0);
    assert!(prepared.seeks() >= 3);

    drop(render);
    drop(player);
    client.stop().await;
    seed.stop().await;
}

async fn seeded(
    directory: &Path,
) -> (
    TorrentSession,
    std::path::PathBuf,
    akaru_torrent::Id20,
    SocketAddr,
    u64,
) {
    let seed_dir = directory.join("seed");

    fs::create_dir(&seed_dir).unwrap();

    let clip = seed_dir.join("sample.mp4");

    generate_clip(&clip);

    let size = fs::metadata(&clip).unwrap().len();
    let torrent = create_torrent(
        &clip,
        CreateTorrentOptions {
            piece_length: Some(64 * 1024),
            ..CreateTorrentOptions::default()
        },
        &BlockingSpawner::new(4),
    )
    .await
    .unwrap();
    let metainfo = directory.join("sample.torrent");

    fs::write(&metainfo, torrent.as_bytes().unwrap()).unwrap();

    let seed = TorrentSession::start(seed_dir, local_options(true))
        .await
        .unwrap();
    let address = seed.listen_addr().unwrap();
    let hash = seed
        .add(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            AddTorrentOptions {
                overwrite: true,
                ..AddTorrentOptions::default()
            },
        )
        .await
        .unwrap();

    timeout(DEADLINE, seed.wait_until_complete(hash))
        .await
        .unwrap()
        .unwrap();

    (seed, metainfo, hash, address, size)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn previews_fill_from_downloaded_pieces_only() {
    let dir = tempdir().unwrap();
    let (seed, metainfo, hash, address, size) = seeded(dir.path()).await;
    let stream_dir = dir.path().join("stream");

    fs::create_dir(&stream_dir).unwrap();

    let complete = seed.prepare(hash, 0, DEADLINE).await.unwrap();
    let full = Storyboard::in_memory(ContentKey::from_identity("seeded"));

    let _seeded_previews = Thumbnailer::open(
        complete.media_source(),
        full.clone(),
        ThumbnailerOptions {
            protocols: vec![seed.preview_protocol()],
            ..ThumbnailerOptions::default()
        },
    )
    .unwrap();

    timeout(DEADLINE, async {
        while full.status() != StoryboardStatus::Complete {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the seeded storyboard never completed");

    let client = TorrentSession::start(stream_dir, limited_options(false, 96 * 1024))
        .await
        .unwrap();

    client
        .add(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            AddTorrentOptions {
                initial_peers: Some(vec![address]),
                ..AddTorrentOptions::default()
            },
        )
        .await
        .unwrap();

    let prepared = client.prepare(hash, 0, DEADLINE).await.unwrap();
    let partial = Storyboard::in_memory(ContentKey::from_identity("streaming"));

    let _streaming_previews = Thumbnailer::open(
        prepared.media_source(),
        partial.clone(),
        ThumbnailerOptions {
            protocols: vec![client.preview_protocol()],
            ..ThumbnailerOptions::default()
        },
    )
    .unwrap();

    sleep(Duration::from_secs(3)).await;

    let downloaded = prepared.downloaded_bytes();
    let slots = full.plan().unwrap().slots() as usize;

    println!(
        "seeded {} of {slots} frames, streaming {} frames with {downloaded} of {size} bytes",
        full.len(),
        partial.len()
    );

    assert!(full.len() >= slots / 2);
    assert!(partial.len() < slots);
    assert!(downloaded < size);
    assert_eq!(partial.status(), StoryboardStatus::Filling);

    client.stop().await;
    seed.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_film_that_rests_loads_nothing_until_somebody_wants_it_again() {
    let dir = tempdir().unwrap();
    let (seed, metainfo, hash, address, size) = seeded(dir.path()).await;
    let stream_dir = dir.path().join("stream");

    fs::create_dir(&stream_dir).unwrap();

    let client = TorrentSession::start(stream_dir, limited_options(false, 96 * 1024))
        .await
        .unwrap();

    client
        .add(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            AddTorrentOptions {
                initial_peers: Some(vec![address]),
                ..AddTorrentOptions::default()
            },
        )
        .await
        .unwrap();

    let film = client.prepare(hash, 0, DEADLINE).await.unwrap();

    client.rest(&film).await.unwrap();
    client.rest(&film).await.unwrap();
    sleep(Duration::from_millis(500)).await;

    let at_rest = film.downloaded_bytes();

    sleep(Duration::from_secs(2)).await;

    assert!(at_rest < size);
    assert_eq!(film.downloaded_bytes(), at_rest);

    client.resume(&film).await.unwrap();
    client.resume(&film).await.unwrap();

    timeout(DEADLINE, async {
        while film.downloaded_bytes() <= at_rest {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the film didn’t go on");

    client.rest(&film).await.unwrap();
    client
        .add_file(
            AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
            0,
        )
        .await
        .unwrap();

    let chosen_again = film.downloaded_bytes();

    timeout(DEADLINE, async {
        while film.downloaded_bytes() <= chosen_again {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a film that was chosen again kept resting");

    client.stop().await;
    seed.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_later_engine_plays_in_the_same_player() {
    let dir = tempdir().unwrap();
    let (seed, metainfo, hash, address, _) = seeded(dir.path()).await;
    let shelf = TorrentShelf::default();
    let mut profile = StartupProfile::render_api();

    profile.audio_output = AudioOutput::Disabled;
    profile.start_paused = true;

    let player = PlayerSession::start(SessionConfig::new(profile)).unwrap();
    let render = player.render_source().create_sw().unwrap();
    let mut files = Vec::new();

    for visit in ["first", "second"] {
        let folder = dir.path().join(visit);

        fs::create_dir(&folder).unwrap();

        let mut client = TorrentSession::start_on(&shelf, folder, local_options(false))
            .await
            .unwrap();

        let mut engine = client.engine();

        if files.is_empty() {
            client.register_protocol(&player).unwrap();
        }

        client
            .add(
                AddTorrent::from_local_filename(metainfo.to_str().unwrap()).unwrap(),
                AddTorrentOptions {
                    initial_peers: Some(vec![address]),
                    ..AddTorrentOptions::default()
                },
            )
            .await
            .unwrap();

        let prepared = client.prepare(hash, 0, DEADLINE).await.unwrap();

        assert_eq!(prepared.bytes_read(), 0);

        player.load(prepared.media_source()).await.unwrap();

        timeout(DEADLINE, async {
            while !draw_frame(&render) || prepared.bytes_read() == 0 {
                sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("no rendered video frame");

        files.push(prepared);
        drop(client);

        timeout(DEADLINE, engine.wait_until_unused())
            .await
            .expect("the engine is still in use");
        engine.stop().await;
    }

    drop(render);
    drop(player);
    seed.stop().await;
}
