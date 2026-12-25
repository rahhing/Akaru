mod index;
mod leftovers;
mod peek;
mod priority;

use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, SeekFrom},
    net::SocketAddr,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use akaru_player::{MediaSource, PlayerError, PlayerSession, ProtocolStream, StreamProtocol};
pub use librqbit::{AddTorrent, AddTorrentOptions, DhtSessionConfig, SessionOptions};
use librqbit::{AddTorrentResponse, Api, ManagedTorrent, Session, api::TorrentIdOrHash};
pub use librqbit_core::{Id20, magnet::Magnet};
use parking_lot::Mutex;
pub use reqwest::Url;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt},
    runtime::{Handle, RuntimeFlavor, TryCurrentError},
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
    time::{self, MissedTickBehavior, error::Elapsed},
};
use tokio_util::sync::CancellationToken;

pub use crate::leftovers::keep_newest;
use crate::{
    index::await_index,
    priority::{FileGeometry, Prefetch},
};

const SCHEME: &str = "akaru-torrent";
const IO_TIMEOUT: Duration = Duration::from_secs(20);
pub const IMMEDIATE_BYTES: u64 = 8 * 1024 * 1024;
pub const READ_AHEAD_BYTES: u64 = 24 * 1024 * 1024;
pub const TAIL_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum TorrentError {
    #[error("torrent streaming requires a running Tokio runtime")]
    NoRuntime(#[source] TryCurrentError),
    #[error("torrent streaming requires a multithreaded Tokio runtime")]
    SingleThreadRuntime,
    #[error("could not start the torrent session")]
    Session(#[source] anyhow::Error),
    #[error("could not add torrent")]
    Add(#[source] anyhow::Error),
    #[error("could not read metadata for torrent {0:?}")]
    Metadata(Id20, #[source] librqbit::ApiError),
    #[error("torrent was listed without being added")]
    ListOnly,
    #[error("torrent {0:?} is absent from the session")]
    MissingTorrent(Id20),
    #[error("could not open torrent {hash:?} file {file}")]
    Stream {
        hash: Id20,
        file: usize,
        #[source]
        source: anyhow::Error,
    },
    #[error("torrent file {file} does not exist in {hash:?}")]
    FileMissing { hash: Id20, file: usize },
    #[error("could not update the torrent file selection")]
    Selection(#[source] anyhow::Error),
    #[error("could not create the torrent staging directory")]
    Staging(#[source] io::Error),
    #[error("could not move the completed torrent file")]
    Move(#[source] io::Error),
    #[error("the completed torrent file does not exist")]
    Unavailable(#[source] io::Error),
    #[error("could not wait for torrent completion")]
    Completion(#[source] anyhow::Error),
    #[error("could not let the torrent rest")]
    Rest(#[source] anyhow::Error),
    #[error("could not go on with the torrent")]
    Resume(#[source] anyhow::Error),
    #[error("torrent file length {0} is outside the supported range")]
    Size(u64),
    #[error("timed out waiting for the torrent header and index")]
    StartupTimeout(#[source] Elapsed),
    #[error("reading the torrent header or index failed")]
    IndexRead(#[from] io::Error),
    #[error("unsupported torrent container")]
    Container,
    #[error("invalid or absent {0} container index")]
    Index(&'static str),
    #[error("could not register torrent playback")]
    Protocol(#[from] PlayerError),
}

const SLOWEST_UPLOAD: NonZeroU32 = NonZeroU32::new(16 * 1024).unwrap();

type ReadyFiles = Arc<Mutex<HashMap<(Id20, usize), Weak<ReadyFile>>>>;

#[derive(Clone, Default)]
pub struct TorrentShelf(ReadyFiles);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentFile {
    pub index: usize,
    pub path: PathBuf,
    pub bytes: u64,
}

pub struct TorrentSession {
    session: Arc<Session>,
    runtime: Handle,
    ready: ReadyFiles,
    cursors: Arc<Semaphore>,
    used: Option<oneshot::Sender<()>>,
}

pub struct TorrentEngine {
    session: Arc<Session>,
    unused: oneshot::Receiver<()>,
}

impl TorrentEngine {
    pub async fn wait_until_unused(&mut self) {
        let _nobody_is_left = (&mut self.unused).await;
    }

    pub async fn stop(self) {
        self.session.stop().await;
    }
}

fn keep_peers_in(folder: &Path, options: &mut SessionOptions) {
    let peers = options
        .dht
        .as_mut()
        .and_then(|dht| dht.persistence.as_mut());

    if let Some(peers) = peers {
        peers
            .config_filename
            .get_or_insert_with(|| folder.join("peers.json"));
    }
}

pub fn magnet_from_torrent(bytes: &[u8]) -> Option<String> {
    let torrent = librqbit_core::torrent_metainfo::torrent_from_bytes(bytes).ok()?;
    let trackers = torrent
        .iter_announce()
        .filter_map(|tracker| std::str::from_utf8(tracker.as_ref()).ok())
        .filter(|tracker| {
            tracker.starts_with("https:")
                || tracker.starts_with("http:")
                || tracker.starts_with("udp:")
        })
        .map(str::to_owned)
        .collect();

    Some(Magnet::from_id20(torrent.info_hash, trackers, None).to_string())
}

pub async fn download_file(
    magnet: &str,
    file: usize,
    staging: &Path,
    target: &Path,
    shares: impl Fn() -> bool,
    mut progress: impl FnMut(u64),
) -> Result<u64, TorrentError> {
    let cancellation = CancellationToken::new();
    let _stop = cancellation.clone().drop_guard();
    let options = SessionOptions {
        dht: Some(DhtSessionConfig {
            persistence: None,
            ..Default::default()
        }),
        cancellation_token: Some(cancellation),
        ..Default::default()
    };

    tokio::fs::create_dir_all(staging)
        .await
        .map_err(TorrentError::Staging)?;

    let session = TorrentSession::start(staging.to_owned(), options).await?;

    session.share(shares());

    let hash = time::timeout(
        Duration::from_secs(60),
        session.add_file(AddTorrent::from_url(magnet), file),
    )
    .await
    .map_err(TorrentError::StartupTimeout)??;

    let handle = session.torrent(hash)?;
    let mut tick = time::interval(Duration::from_millis(500));
    let complete = handle.wait_until_completed();

    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    tokio::pin!(complete);

    loop {
        tokio::select! {
            result = &mut complete => {
                result.map_err(TorrentError::Completion)?;
                break;
            }
            _ = tick.tick() => {
                session.share(shares());
                progress(handle.stats().progress_bytes);
            }
        }
    }

    let path = handle
        .with_metadata(|metadata| {
            metadata
                .file_infos
                .get(file)
                .map(|info| handle.output_folder().join(&info.relative_filename))
        })
        .map_err(TorrentError::Completion)?
        .ok_or(TorrentError::FileMissing { hash, file })?;
    let bytes = tokio::fs::metadata(&path)
        .await
        .map_err(TorrentError::Unavailable)?
        .len();

    session.stop().await;
    tokio::fs::rename(path, target)
        .await
        .map_err(TorrentError::Move)?;

    let _ = tokio::fs::remove_dir_all(staging).await;

    Ok(bytes)
}

struct ReadyFile {
    api: Api,
    cursors: Arc<Semaphore>,
    torrent: Arc<ManagedTorrent>,
    file: usize,
    geometry: FileGeometry,
    bytes_read: AtomicU64,
    seeks: AtomicU64,
}

impl ReadyFile {
    fn uri(&self) -> String {
        format!("{SCHEME}://{:?}/{}", self.torrent.info_hash(), self.file)
    }
}

#[derive(Clone)]
pub struct PreparedTorrent(Arc<ReadyFile>);

impl PreparedTorrent {
    pub fn media_source(&self) -> MediaSource {
        MediaSource::new(self.0.uri())
    }

    pub fn bytes_read(&self) -> u64 {
        self.0.bytes_read.load(Ordering::Relaxed)
    }

    pub fn seeks(&self) -> u64 {
        self.0.seeks.load(Ordering::Relaxed)
    }

    pub fn downloaded_bytes(&self) -> u64 {
        self.0.torrent.stats().progress_bytes
    }
}

impl TorrentSession {
    pub async fn start(directory: PathBuf, options: SessionOptions) -> Result<Self, TorrentError> {
        Self::start_on(&TorrentShelf::default(), directory, options).await
    }

    pub async fn start_on(
        shelf: &TorrentShelf,
        directory: PathBuf,
        mut options: SessionOptions,
    ) -> Result<Self, TorrentError> {
        let runtime = Handle::try_current().map_err(TorrentError::NoRuntime)?;

        if runtime.runtime_flavor() != RuntimeFlavor::MultiThread {
            return Err(TorrentError::SingleThreadRuntime);
        }

        let _ = rustls_rustcrypto::provider().install_default();

        options.client_name_and_version = Some(format!("Akaru/{}", env!("CARGO_PKG_VERSION")));

        if akaru_net::is_closed_off() {
            options.dht = None;
            options.disable_local_service_discovery = true;
        }

        if cfg!(target_os = "android") {
            keep_peers_in(&directory, &mut options);
        }

        let blocking_threads = options.runtime_worker_threads.unwrap_or(8).max(2);

        options.runtime_worker_threads = Some(blocking_threads);

        let session = Session::new_with_opts(directory, options)
            .await
            .map_err(TorrentError::Session)?;

        Ok(Self {
            session,
            runtime,
            ready: Arc::clone(&shelf.0),
            cursors: Arc::new(Semaphore::new(blocking_threads - 1)),
            used: None,
        })
    }

    pub fn engine(&mut self) -> TorrentEngine {
        let (used, unused) = oneshot::channel();

        self.used = Some(used);

        TorrentEngine {
            session: Arc::clone(&self.session),
            unused,
        }
    }

    pub fn listen_addr(&self) -> Option<SocketAddr> {
        self.session.listen_addr()
    }

    pub async fn add(
        &self,
        torrent: AddTorrent<'_>,
        options: AddTorrentOptions,
    ) -> Result<Id20, TorrentError> {
        let handle = self
            .session
            .add_torrent(torrent, Some(options))
            .await
            .map_err(TorrentError::Add)?
            .into_handle()
            .ok_or(TorrentError::ListOnly)?;

        Ok(handle.info_hash())
    }

    pub async fn add_file(
        &self,
        source: AddTorrent<'_>,
        file: usize,
    ) -> Result<Id20, TorrentError> {
        let sub_folder = match &source {
            AddTorrent::Url(url) => Magnet::parse(url)
                .ok()
                .and_then(|magnet| magnet.as_id20())
                .map(|hash| hash.as_string()),
            AddTorrent::TorrentFileBytes(_) => None,
        };
        let options = AddTorrentOptions {
            only_files: Some(vec![file]),
            overwrite: true,
            sub_folder,
            ..Default::default()
        };
        let response = self
            .session
            .add_torrent(source, Some(options))
            .await
            .map_err(TorrentError::Add)?;

        if let AddTorrentResponse::AlreadyManaged(_, handle) = &response
            && let Some(files) = handle.only_files()
            && !files.contains(&file)
        {
            let include = files.into_iter().chain([file]).collect::<HashSet<_>>();

            self.session
                .update_only_files(handle, &include)
                .await
                .map_err(TorrentError::Selection)?;
        }

        let torrent = response.into_handle().ok_or(TorrentError::ListOnly)?;

        self.wake(&torrent).await?;

        Ok(torrent.info_hash())
    }

    pub async fn rest(&self, film: &PreparedTorrent) -> Result<(), TorrentError> {
        let torrent = &film.0.torrent;

        if torrent.is_paused() {
            return Ok(());
        }

        self.session
            .pause(torrent)
            .await
            .map_err(TorrentError::Rest)
    }

    pub async fn resume(&self, film: &PreparedTorrent) -> Result<(), TorrentError> {
        self.wake(&film.0.torrent).await
    }

    async fn wake(&self, torrent: &Arc<ManagedTorrent>) -> Result<(), TorrentError> {
        if !torrent.is_paused() {
            return Ok(());
        }

        self.session
            .unpause(torrent)
            .await
            .map_err(TorrentError::Resume)
    }

    pub async fn files(&self, source: AddTorrent<'_>) -> Result<Vec<TorrentFile>, TorrentError> {
        let options = AddTorrentOptions {
            list_only: true,
            ..Default::default()
        };
        let response = self
            .session
            .add_torrent(source, Some(options))
            .await
            .map_err(TorrentError::Add)?;

        match response {
            AddTorrentResponse::ListOnly(details) => Ok(details
                .info
                .iter_file_details()
                .enumerate()
                .filter(|(_, file)| !file.attrs().padding)
                .map(|(index, file)| TorrentFile {
                    index,
                    path: file.filename.to_pathbuf(),
                    bytes: file.len,
                })
                .collect()),
            AddTorrentResponse::AlreadyManaged(_, handle)
            | AddTorrentResponse::Added(_, handle) => {
                let api = Api::new(Arc::clone(&self.session), None);
                let details = api
                    .api_torrent_details(TorrentIdOrHash::Hash(handle.info_hash()))
                    .map_err(|error| TorrentError::Metadata(handle.info_hash(), error))?;

                Ok(details
                    .files
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                    .filter(|(_, file)| !file.attributes.padding)
                    .map(|(index, file)| TorrentFile {
                        index,
                        path: file.components.iter().collect(),
                        bytes: file.length,
                    })
                    .collect())
            }
        }
    }

    pub async fn wait_until_complete(&self, hash: Id20) -> Result<(), TorrentError> {
        self.torrent(hash)?
            .wait_until_completed()
            .await
            .map_err(TorrentError::Completion)
    }

    pub async fn stop(&self) {
        self.session.stop().await;
    }

    pub fn share(&self, allowed: bool) {
        let limits = &self.session.ratelimits;
        let fastest = (!allowed).then_some(SLOWEST_UPLOAD);

        if limits.get_upload_bps() != fastest {
            limits.set_upload_bps(fastest);
        }
    }

    fn torrent(&self, hash: Id20) -> Result<Arc<ManagedTorrent>, TorrentError> {
        self.session
            .get(TorrentIdOrHash::Hash(hash))
            .ok_or(TorrentError::MissingTorrent(hash))
    }

    pub async fn prepare(
        &self,
        hash: Id20,
        file: usize,
        timeout: Duration,
    ) -> Result<PreparedTorrent, TorrentError> {
        let torrent = self.torrent(hash)?;

        let geometry = time::timeout(timeout, async {
            let geometry = torrent
                .with_metadata(|metadata| {
                    let info = metadata.file_infos.get(file)?;

                    Some(FileGeometry {
                        len: info.len,
                        offset: info.offset_in_torrent,
                        piece_len: u64::from(metadata.lengths().default_piece_length()),
                    })
                })
                .map_err(|source| TorrentError::Stream { hash, file, source })?
                .ok_or(TorrentError::FileMissing { hash, file })?;

            if !(12..=i64::MAX as u64).contains(&geometry.len) {
                return Err(TorrentError::Size(geometry.len));
            }

            let _reader_slot = self
                .cursors
                .acquire()
                .await
                .expect("cursor budget stays open");
            let mut reader = open_file(&torrent, file).await?;
            let _tail = if geometry.len > IMMEDIATE_BYTES {
                if let Ok(slot) = self.cursors.try_acquire() {
                    let mut tail = open_file(&torrent, file).await?;

                    tail.seek(SeekFrom::Start(geometry.len.saturating_sub(TAIL_BYTES)))
                        .await?;

                    Some((tail, slot))
                } else {
                    None
                }
            } else {
                None
            };

            await_index(&mut reader, geometry.len).await?;

            Ok::<_, TorrentError>(geometry)
        })
        .await
        .map_err(TorrentError::StartupTimeout)??;

        let mut files = self.ready.lock();

        files.retain(|_, file| file.strong_count() != 0);

        let ready = files
            .get(&(hash, file))
            .and_then(Weak::upgrade)
            .filter(|ready| Arc::ptr_eq(&ready.torrent, &torrent))
            .unwrap_or_else(|| {
                Arc::new(ReadyFile {
                    api: Api::new(Arc::clone(&self.session), None),
                    cursors: Arc::clone(&self.cursors),
                    torrent,
                    file,
                    geometry,
                    bytes_read: AtomicU64::new(0),
                    seeks: AtomicU64::new(0),
                })
            });

        files.insert((hash, file), Arc::downgrade(&ready));

        Ok(PreparedTorrent(ready))
    }

    pub fn preview_protocol(&self) -> StreamProtocol {
        peek::protocol(Arc::clone(&self.ready))
    }

    pub fn register_protocol(&self, player: &PlayerSession) -> Result<(), TorrentError> {
        let files = Arc::clone(&self.ready);
        let runtime = self.runtime.clone();
        let snapshots = player.snapshots();

        player.register_stream_protocol(SCHEME, move |uri| {
            let (hash, file) = parse_uri(uri).ok_or(io::ErrorKind::InvalidInput)?;

            let ready = files
                .lock()
                .get(&(hash, file))
                .and_then(Weak::upgrade)
                .ok_or(io::ErrorKind::NotFound)?;

            let (stream, slot) = runtime.block_on(async {
                time::timeout(IO_TIMEOUT, async {
                    let slot = Arc::clone(&ready.cursors)
                        .acquire_owned()
                        .await
                        .expect("cursor budget stays open");
                    let stream = open_file(&ready.torrent, ready.file)
                        .await
                        .map_err(io::Error::other)?;

                    Ok::<_, io::Error>((stream, slot))
                })
                .await
                .map_err(|_| io::ErrorKind::TimedOut)?
            })?;

            let size = ready.geometry.len as i64;
            let cancellation = CancellationToken::new();
            let cancel = cancellation.clone();
            let prefetch = Prefetch::new(
                runtime.clone(),
                Arc::clone(&ready),
                Arc::clone(&snapshots),
                cancellation.clone(),
            );

            let reader = Reader {
                runtime: runtime.clone(),
                stream,
                ready,
                cancellation,
                prefetch,
                _slot: slot,
            };

            Ok(ProtocolStream::new(reader, size).with_cancel(move || cancel.cancel()))
        })?;

        Ok(())
    }
}

fn parse_uri(uri: &str) -> Option<(Id20, usize)> {
    let (hash, file) = uri.strip_prefix("akaru-torrent://")?.split_once('/')?;

    Some((hash.parse().ok()?, file.parse().ok()?))
}

async fn open_file(
    torrent: &Arc<ManagedTorrent>,
    file: usize,
) -> Result<impl AsyncRead + AsyncSeek + Send + Unpin + use<>, TorrentError> {
    Arc::clone(torrent)
        .stream(file)
        .await
        .map_err(|source| TorrentError::Stream {
            hash: torrent.info_hash(),
            file,
            source,
        })
}

struct Reader<S> {
    runtime: Handle,
    stream: S,
    ready: Arc<ReadyFile>,
    cancellation: CancellationToken,
    prefetch: Prefetch,
    _slot: OwnedSemaphorePermit,
}

async fn io_until_cancelled<T>(
    cancellation: &CancellationToken,
    operation: impl Future<Output = io::Result<T>>,
) -> io::Result<T> {
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => Err(io::ErrorKind::ConnectionAborted.into()),
        result = time::timeout(IO_TIMEOUT, operation) => result
            .map_err(|_| io::ErrorKind::TimedOut)?,
    }
}

impl<S: AsyncRead + Unpin> Read for Reader<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        let bytes = self.runtime.block_on(io_until_cancelled(
            &self.cancellation,
            self.stream.read(buf),
        ))?;

        self.ready
            .bytes_read
            .fetch_add(bytes as u64, Ordering::Relaxed);
        self.prefetch.advance(bytes as u64);

        Ok(bytes)
    }
}

impl<S: AsyncSeek + Unpin> Seek for Reader<S> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let result = self.runtime.block_on(io_until_cancelled(
            &self.cancellation,
            self.stream.seek(position),
        ))?;

        self.ready.seeks.fetch_add(1, Ordering::Relaxed);
        self.prefetch.seek(result);

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_peers_lies_beside_the_torrents() {
        let mut options = SessionOptions::default();
        let mut without_peers = SessionOptions {
            dht: None,
            ..Default::default()
        };

        keep_peers_in(Path::new("/cache"), &mut options);
        keep_peers_in(Path::new("/cache"), &mut without_peers);

        let kept = options
            .dht
            .and_then(|dht| dht.persistence)
            .and_then(|peers| peers.config_filename);

        assert_eq!(kept, Some("/cache/peers.json".into()));
        assert!(without_peers.dht.is_none());
    }
}
