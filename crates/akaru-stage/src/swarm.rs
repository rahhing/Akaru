use std::{
    fs,
    net::{IpAddr, SocketAddr},
    path::Path,
};

use akaru_torrent::{AddTorrent, AddTorrentOptions, SessionOptions, TorrentSession};
use axum::response::IntoResponse;
use librqbit::{
    CreateTorrentOptions, ListenerMode, ListenerOptions, create_torrent,
    spawn_utils::BlockingSpawner,
};

use crate::{
    StageError,
    hall::{Answer, Hall},
    words::RELEASE,
};

const HASHING_THREADS: usize = 4;

pub(crate) struct Release {
    pub(crate) hash: String,
    pub(crate) magnet: String,
    seed: SocketAddr,
}

impl Release {
    pub(crate) fn peers(&self) -> Answer {
        let IpAddr::V4(address) = self.seed.ip() else {
            return Answer::Absent;
        };
        let mut answer = b"d8:intervali60e5:peers6:".to_vec();

        answer.extend(address.octets());
        answer.extend(self.seed.port().to_be_bytes());
        answer.push(b'e');

        Answer::Sent(answer.into_response())
    }
}

pub(crate) struct Swarm {
    _seed: TorrentSession,
}

impl Swarm {
    pub(crate) async fn start(hall: &Hall, folder: &Path) -> Result<Self, StageError> {
        let shared = folder.join("seed");
        let clip = shared.join(RELEASE);
        let details = folder.join("clip.torrent");
        let host = hall
            .base
            .host_str()
            .and_then(|host| host.parse::<IpAddr>().ok())
            .ok_or(StageError::Unreachable)?;

        fs::create_dir_all(&shared)?;
        fs::write(&clip, &hall.props.clip.bytes)?;

        let torrent = create_torrent(
            &clip,
            CreateTorrentOptions::default(),
            &BlockingSpawner::new(HASHING_THREADS),
        )
        .await
        .map_err(|error| StageError::Description(error.into()))?;
        let description = torrent
            .as_bytes()
            .map_err(|error| StageError::Description(error.into()))?;

        fs::write(&details, description)?;

        let session = TorrentSession::start(
            shared,
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ipv4_only: true,
                listen: Some(ListenerOptions {
                    listen_addr: SocketAddr::new(host, 0),
                    mode: ListenerMode::TcpOnly,
                    ..ListenerOptions::default()
                }),
                ..SessionOptions::default()
            },
        )
        .await?;
        let file = AddTorrent::from_local_filename(&details.to_string_lossy())
            .map_err(|error| StageError::Description(error.into()))?;

        let added = session
            .add(
                file,
                AddTorrentOptions {
                    overwrite: true,
                    ..AddTorrentOptions::default()
                },
            )
            .await?;

        session.wait_until_complete(added).await?;

        let hash = torrent.info_hash().as_string();
        let tracker = format!("{}swarm.example/announce", hall.base);
        let tracker: String = url::form_urlencoded::byte_serialize(tracker.as_bytes()).collect();
        let _ = hall.release.set(Release {
            magnet: format!("magnet:?xt=urn:btih:{hash}&dn=clip&tr={tracker}"),
            hash,
            seed: session.listen_addr().ok_or(StageError::Unreachable)?,
        });

        Ok(Self { _seed: session })
    }
}
