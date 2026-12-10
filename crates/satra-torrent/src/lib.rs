mod index;
mod priority;

use std::{
    collections::HashMap,
    io::{self, Read, Seek, SeekFrom},
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub use librqbit::{AddTorrent, AddTorrentOptions, SessionOptions};
use librqbit::{Api, ManagedTorrent, Session, api::TorrentIdOrHash};
pub use librqbit_core::Id20;
use parking_lot::Mutex;
pub use reqwest::Url;
use satra_player::{MediaSource, PlayerError, PlayerSession, ProtocolStream};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt},
    runtime::{Handle, RuntimeFlavor, TryCurrentError},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{self, error::Elapsed},
};
use tokio_util::sync::CancellationToken;

use crate::{
    index::await_index,
    priority::{FileGeometry, Prefetch},
};

const SCHEME: &str = "satra-torrent";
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
    #[error("could not wait for torrent completion")]
    Completion(#[source] anyhow::Error),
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

type ReadyFiles = Arc<Mutex<HashMap<(Id20, usize), Weak<ReadyFile>>>>;

pub struct TorrentSession {
    session: Arc<Session>,
    runtime: Handle,
    ready: ReadyFiles,
    cursors: Arc<Semaphore>,
}

struct ReadyFile {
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
    pub async fn start(
        directory: PathBuf,
        mut options: SessionOptions,
    ) -> Result<Self, TorrentError> {
        let runtime = Handle::try_current().map_err(TorrentError::NoRuntime)?;

        if runtime.runtime_flavor() != RuntimeFlavor::MultiThread {
            return Err(TorrentError::SingleThreadRuntime);
        }

        let _ = rustls_rustcrypto::provider().install_default();

        options.client_name_and_version = Some(format!("Satra {}", env!("CARGO_PKG_VERSION")));

        let blocking_threads = options.runtime_worker_threads.unwrap_or(8).max(2);

        options.runtime_worker_threads = Some(blocking_threads);

        let session = Session::new_with_opts(directory, options)
            .await
            .map_err(TorrentError::Session)?;

        Ok(Self {
            session,
            runtime,
            ready: Arc::default(),
            cursors: Arc::new(Semaphore::new(blocking_threads - 1)),
        })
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

    pub async fn wait_until_complete(&self, hash: Id20) -> Result<(), TorrentError> {
        self.torrent(hash)?
            .wait_until_completed()
            .await
            .map_err(TorrentError::Completion)
    }

    pub async fn stop(&self) {
        self.session.stop().await;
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
            .unwrap_or_else(|| {
                Arc::new(ReadyFile {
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

    pub fn register_protocol(&self, player: &PlayerSession) -> Result<(), TorrentError> {
        let files = Arc::clone(&self.ready);
        let runtime = self.runtime.clone();
        let api = Api::new(Arc::clone(&self.session), None);
        let cursors = Arc::clone(&self.cursors);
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
                    let slot = Arc::clone(&cursors)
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
                api.clone(),
                Arc::clone(&ready),
                Arc::clone(&snapshots),
                Arc::clone(&cursors),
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
    let (hash, file) = uri.strip_prefix("satra-torrent://")?.split_once('/')?;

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
