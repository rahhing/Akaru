use std::{
    fs::{self, File},
    io::{self, SeekFrom},
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use akaru_player::snapshot::PlaybackStatistics;
use librqbit::{
    CreateTorrentOptions, ListenerMode, ListenerOptions, create_torrent,
    spawn_utils::BlockingSpawner,
};
use parking_lot::Mutex;
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{
        TcpListener, TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::oneshot,
    time::{sleep, timeout},
};

use crate::{
    AddTorrent, AddTorrentOptions, SessionOptions, TAIL_BYTES, TorrentSession, open_file,
    priority::{CURSOR_BYTES, FileGeometry, MAX_WINDOW_BYTES, window_bytes},
};

const MIB: u64 = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(10);

#[test]
fn read_ahead_uses_measured_media_bitrate() {
    let mut stats = PlaybackStatistics::default();

    assert_eq!(window_bytes(&stats, None, 60 * MIB), CURSOR_BYTES);
    assert_eq!(
        window_bytes(&stats, Some(Duration::from_secs(30)), 60 * MIB),
        60 * MIB
    );

    stats.video_bitrate = Some(16_000_000.0);
    stats.audio_bitrate = Some(320_000.0);

    assert_eq!(window_bytes(&stats, None, 0), 61_200_000);

    stats.video_bitrate = Some(2_000_000.0);

    assert_eq!(window_bytes(&stats, None, 0), CURSOR_BYTES);

    stats.video_bitrate = Some(200_000_000.0);

    assert_eq!(window_bytes(&stats, None, 0), MAX_WINDOW_BYTES);
}

#[test]
fn extension_waits_for_the_native_window_and_moves_to_the_seek() {
    let file = FileGeometry {
        len: 140 * MIB,
        offset: MIB / 2,
        piece_len: MIB,
    };

    assert_eq!(file.prefetch_start(0, 60 * MIB, |piece| piece != 7), None);
    assert_eq!(file.prefetch_start(0, 60 * MIB, |piece| piece != 16), None);
    assert_eq!(file.prefetch_start(0, 32 * MIB, |piece| piece < 33), None);
    assert_eq!(
        file.prefetch_start(0, 60 * MIB, |piece| piece < 33),
        Some(28 * MIB)
    );

    let position = 50 * MIB;

    assert_eq!(
        file.prefetch_start(position, 70 * MIB, |piece| (50..83).contains(&piece)),
        Some(82 * MIB + MIB / 2)
    );
    assert_eq!(
        file.prefetch_start(position, 70 * MIB, |piece| (50..90).contains(&piece)),
        Some(88 * MIB)
    );
    assert_eq!(file.prefetch_start(120 * MIB, 60 * MIB, |_| true), None);
}

fn local_options(listen: bool) -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        ipv4_only: true,
        listen: listen.then_some(ListenerOptions {
            listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            mode: ListenerMode::TcpOnly,
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn forward_requests(
    mut client: OwnedReadHalf,
    mut seed: OwnedWriteHalf,
    order: Arc<Mutex<Vec<u32>>>,
) -> io::Result<()> {
    let mut handshake = [0; 68];

    client.read_exact(&mut handshake).await?;
    seed.write_all(&handshake).await?;

    loop {
        let length = client.read_u32().await?;
        let mut message = vec![0; length as usize];

        client.read_exact(&mut message).await?;

        if let [6, piece @ ..] = message.as_slice()
            && length == 13
        {
            let piece = u32::from_be_bytes(piece[..4].try_into().unwrap());
            let mut observed = order.lock();

            if !observed.contains(&piece) {
                observed.push(piece);
            }
        }

        seed.write_u32(length).await?;
        seed.write_all(&message).await?;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_native_reader_windows_before_background_pieces() {
    let directory = tempdir().unwrap();
    let seed_dir = directory.path().join("seed");
    let client_dir = directory.path().join("client");
    let file = seed_dir.join("sample.bin");
    let size = 72 * MIB;

    fs::create_dir(&seed_dir).unwrap();
    fs::create_dir(&client_dir).unwrap();
    File::create(&file).unwrap().set_len(size).unwrap();

    let metainfo = create_torrent(
        &file,
        CreateTorrentOptions {
            piece_length: Some(MIB as u32),
            ..Default::default()
        },
        &BlockingSpawner::new(4),
    )
    .await
    .unwrap()
    .as_bytes()
    .unwrap();
    let seed = TorrentSession::start(seed_dir, local_options(true))
        .await
        .unwrap();

    let hash = seed
        .add(
            AddTorrent::from_bytes(metainfo.clone()),
            AddTorrentOptions {
                overwrite: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    timeout(DEADLINE, seed.wait_until_complete(hash))
        .await
        .unwrap()
        .unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let client_address = listener.local_addr().unwrap();
    let seed_address = seed.listen_addr().unwrap();
    let order = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&order);
    let (release, ready) = oneshot::channel();

    let proxy = tokio::spawn(async move {
        let (client, _) = listener.accept().await.unwrap();

        ready.await.unwrap();

        let seed = TcpStream::connect(seed_address).await.unwrap();
        let (client_read, mut client_write) = client.into_split();
        let (mut seed_read, seed_write) = seed.into_split();

        tokio::select! {
            _ = forward_requests(client_read, seed_write, recorded) => (),
            _ = tokio::io::copy(&mut seed_read, &mut client_write) => (),
        }
    });

    let client = TorrentSession::start(client_dir, local_options(false))
        .await
        .unwrap();

    client
        .add(
            AddTorrent::from_bytes(metainfo),
            AddTorrentOptions {
                initial_peers: Some(vec![client_address]),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let torrent = client.torrent(hash).unwrap();
    let reader = timeout(DEADLINE, open_file(&torrent, 0))
        .await
        .unwrap()
        .unwrap();
    let mut tail = timeout(DEADLINE, open_file(&torrent, 0))
        .await
        .unwrap()
        .unwrap();

    tail.seek(SeekFrom::Start(size - TAIL_BYTES)).await.unwrap();
    release.send(()).unwrap();

    let order = timeout(DEADLINE, async {
        loop {
            let observed = order.lock().clone();

            if observed.len() > (CURSOR_BYTES + TAIL_BYTES) as usize / MIB as usize {
                break observed;
            }

            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let native_end = (CURSOR_BYTES / MIB) as u32;
    let tail_start = ((size - TAIL_BYTES) / MIB) as u32;
    let tail_end = (size / MIB) as u32;

    let foreground = &order[..(native_end + tail_end - tail_start) as usize];
    let head: Vec<_> = foreground
        .iter()
        .copied()
        .filter(|piece| *piece < native_end)
        .collect();
    let tail_pieces: Vec<_> = foreground
        .iter()
        .copied()
        .filter(|piece| *piece >= tail_start)
        .collect();

    assert_eq!(head, (0..native_end).collect::<Vec<_>>(), "{order:?}");
    assert_eq!(
        tail_pieces,
        (tail_start..tail_end).collect::<Vec<_>>(),
        "{order:?}"
    );
    assert_eq!(order[foreground.len()], native_end, "{order:?}");

    drop((reader, tail));
    proxy.abort();
    client.stop().await;
    seed.stop().await;
}
