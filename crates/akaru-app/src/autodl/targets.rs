#[cfg(not(target_os = "ios"))]
use std::time::Duration;
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use akaru_autodl::{
    ClientKind, ClientStatus, ExternalClient, Failure, MatchedEpisodes, QueueItem, QueueState,
    Repository, Target, Ticket, Transition, file_episode,
};
use akaru_debrid::{AddMode, DebridProvider, TorrentId, TorrentSource, TorrentState};
#[cfg(not(target_os = "ios"))]
use akaru_downloads::{
    DownloadItemMetadata, DownloadMediaKind, EnqueueRequest, Payload, SourceKind,
    TorrentFilePayload, download_tag, episode_relative_path, movie_relative_path,
    normalize_extension,
};
use akaru_downloads::{DownloadState, SourceAuth};
use akaru_net::{ClientProfile, FetchRequest, ScopedClient};
use akaru_secrets::{SecretId, SecretValue};
#[cfg(not(target_os = "ios"))]
use akaru_torrent::{AddTorrent, TorrentFile};
use akaru_torrent::{Magnet, magnet_from_torrent};
use akaru_types::{EpisodeRef, ProfileId, Timestamp};
use futures_util::future::join_all;

use crate::{
    App, DebridDownloadRequest,
    autodl::{AutoDownloadError, AutoDownloadEventKind},
    streaming::{TorrentClient, clients::client_secret, debrid_kind, debrid_secret, video_path},
};

impl App {
    pub(super) async fn autodl_process(
        &self,
        owner: &ProfileId,
        launch: bool,
    ) -> Result<(), AutoDownloadError> {
        self.autodl_ensure(owner)?;

        let store = self.scope.store();
        let records = Repository::new(&store, owner);
        let now = Timestamp::now();
        let queue = records.queue()?;
        let running = queue
            .iter()
            .filter(|item| matches!(item.state, QueueState::Running(_)));
        let preparing = queue
            .iter()
            .filter(|item| launch && matches!(item.state, QueueState::Preparing));

        let queued = queue
            .iter()
            .filter(|item| {
                launch && matches!(item.state, QueueState::Queued) && item.ready_at <= now
            })
            .take(4);

        for result in join_all(
            running
                .chain(preparing)
                .chain(queued)
                .map(|item| self.autodl_advance(owner, &records, item.clone())),
        )
        .await
        {
            result?;
        }

        Ok(())
    }

    async fn autodl_advance(
        &self,
        owner: &ProfileId,
        records: &Repository<'_>,
        mut item: QueueItem,
    ) -> Result<(), AutoDownloadError> {
        let now = Timestamp::now();

        if matches!(item.state, QueueState::Queued) {
            item.transition(Transition::Prepare, now)?;
            records.save_item(&item)?;
        }

        let action = match &item.state {
            QueueState::Preparing => self
                .autodl_start(owner, &item)
                .await
                .map(|ticket| Some(Transition::Start(ticket))),
            QueueState::Running(ticket) => self.autodl_track(owner, &item, ticket).await,
            _ => return Ok(()),
        };

        self.autodl_ensure(owner)?;

        let action = match action {
            Ok(Some(action)) => action,
            Ok(None) => return Ok(()),
            Err(reason) => Transition::Fail(reason),
        };
        let kind = match action {
            Transition::Start(_) => AutoDownloadEventKind::Started,
            Transition::Finish => AutoDownloadEventKind::Finished,
            Transition::Fail(error) => AutoDownloadEventKind::Failed(error),
            _ => AutoDownloadEventKind::Changed,
        };

        item.transition(action, Timestamp::now())?;
        records.save_item(&item)?;
        self.autodl_event(owner, Some(&item), kind);

        if kind == AutoDownloadEventKind::Finished
            && let Some(directory) = item.destination.root.as_ref()
            && let Some(root) = self
                .library_roots()?
                .into_iter()
                .find(|root| &root.directory == directory)
        {
            self.scan_library_root(root.id, akaru_library::ScanMode::Incremental)
                .await?;
        }

        Ok(())
    }

    async fn autodl_start(&self, owner: &ProfileId, item: &QueueItem) -> Result<Ticket, Failure> {
        let magnet = self.autodl_magnet(item).await?;
        let hash = Magnet::parse(&magnet)
            .ok()
            .and_then(|magnet| magnet.as_id20())
            .ok_or(Failure::Source)?
            .as_string();

        self.autodl_ensure(owner).map_err(|_| Failure::Source)?;

        match item.destination.target {
            Target::BuiltIn => self.autodl_builtin(owner, item, magnet).await,
            Target::Debrid => {
                let account = self
                    .settings()
                    .map_err(|_| Failure::ClientConfiguration)?
                    .streaming
                    .debrid
                    .ok_or(Failure::ClientConfiguration)?;
                let provider = self.autodl_debrid(owner, account)?;
                let id = provider
                    .add(TorrentSource::Magnet(&magnet), AddMode::AllowUncached)
                    .await
                    .map_err(|_| Failure::Client)?;

                Ok(Ticket::Debrid {
                    account,
                    torrent: id.as_str().to_owned(),
                })
            }
            Target::QBittorrent | Target::Transmission => {
                let mut client = self.autodl_external(owner, item.destination.target).await?;
                let (_, directory) = external_directory(item)?;

                client
                    .submit(&magnet, Some(&directory))
                    .await
                    .map_err(|_| Failure::Client)?;

                Ok(Ticket::External { hash })
            }
        }
    }

    async fn autodl_magnet(&self, item: &QueueItem) -> Result<String, Failure> {
        let key = SecretId::new(item.source_secret.clone()).map_err(|_| Failure::Source)?;
        let secret = self
            .streaming
            .secrets
            .get(&key)
            .map_err(|_| Failure::Source)?
            .ok_or(Failure::Source)?;
        let source = std::str::from_utf8(secret.expose()).map_err(|_| Failure::Source)?;

        if source.starts_with("magnet:?") {
            return Ok(source.to_owned());
        }

        let http = ScopedClient::new(ClientProfile {
            max_body_bytes: 8 * 1024 * 1024,
            ..ClientProfile::default()
        })
        .map_err(|_| Failure::Source)?;
        let response = http
            .fetch(FetchRequest::get(source))
            .await
            .map_err(|_| Failure::Source)?;

        if !response.is_success() {
            return Err(Failure::Source);
        }

        let magnet = magnet_from_torrent(&response.body).ok_or(Failure::Metadata)?;

        self.streaming
            .secrets
            .set(&key, &SecretValue::new(magnet.as_bytes().to_vec()))
            .map_err(|_| Failure::Source)?;

        Ok(magnet)
    }

    #[cfg(target_os = "ios")]
    async fn autodl_builtin(
        &self,
        _owner: &ProfileId,
        _item: &QueueItem,
        _magnet: String,
    ) -> Result<Ticket, Failure> {
        Err(Failure::ClientConfiguration)
    }

    #[cfg(not(target_os = "ios"))]
    async fn autodl_builtin(
        &self,
        owner: &ProfileId,
        item: &QueueItem,
        magnet: String,
    ) -> Result<Ticket, Failure> {
        let session = self
            .torrent_session()
            .await
            .map_err(|_| Failure::Metadata)?;
        let files = tokio::time::timeout(
            Duration::from_secs(45),
            session.files(AddTorrent::from_url(magnet)),
        )
        .await
        .map_err(|_| Failure::Metadata)?
        .map_err(|_| Failure::Metadata)?;
        let selected = match_files(
            &item.hint.episodes,
            files.iter().map(|file| (file.path.as_path(), file)),
        );

        self.autodl_ensure(owner).map_err(|_| Failure::Source)?;

        let mut keys = Vec::new();

        for (file, episode) in selected {
            let key = download_key(owner, item.id, file.index);
            let request = torrent_request(owner, item, file, episode, key.clone());

            self.downloads
                .enqueue(request)
                .map_err(|_| Failure::Download)?;
            keys.push(key);
        }

        if keys.is_empty() {
            return Err(Failure::NoFiles);
        }

        Ok(Ticket::Downloads(keys))
    }

    async fn autodl_track(
        &self,
        owner: &ProfileId,
        item: &QueueItem,
        ticket: &Ticket,
    ) -> Result<Option<Transition>, Failure> {
        match ticket {
            Ticket::Downloads(keys) => self.autodl_check_downloads(owner, item, keys),
            Ticket::External { hash } => {
                let mut client = self.autodl_external(owner, item.destination.target).await?;
                let (local, remote) = external_directory(item)?;

                let status = client
                    .status(hash, &remote)
                    .await
                    .map_err(|_| Failure::Client)?;

                match status {
                    ClientStatus::Missing if stale(item) => Err(Failure::Transfer),
                    ClientStatus::Missing | ClientStatus::Transferring => Ok(None),
                    ClientStatus::Failed => Err(Failure::Transfer),
                    ClientStatus::Finished(paths) => {
                        self.autodl_ensure(owner).map_err(|_| Failure::Library)?;
                        self.autodl_finish_external(item, &local, &paths)
                    }
                }
            }
            Ticket::Debrid { account, torrent } => {
                let provider = self.autodl_debrid(owner, *account)?;
                let id = TorrentId::new(provider.kind(), torrent).map_err(|_| Failure::Source)?;

                let torrent = provider.poll(&id).await.map_err(|_| Failure::Client)?;

                if torrent.state == TorrentState::Failed {
                    return Err(Failure::Transfer);
                }
                if !matches!(
                    torrent.state,
                    TorrentState::Ready | TorrentState::AwaitingFileSelection
                ) {
                    return Ok(None);
                }

                let selected = match_files(
                    &item.hint.episodes,
                    torrent
                        .files
                        .iter()
                        .map(|file| (Path::new(&file.path), file)),
                );

                if torrent.state == TorrentState::AwaitingFileSelection {
                    let files: Vec<_> = selected
                        .into_iter()
                        .map(|(file, _)| file.id.clone())
                        .collect();

                    if files.is_empty() {
                        return Err(Failure::NoFiles);
                    }

                    provider
                        .select_files(&torrent, &files)
                        .await
                        .map_err(|_| Failure::Client)?;

                    return Ok(None);
                }

                self.autodl_ensure(owner).map_err(|_| Failure::Source)?;

                let mut keys = Vec::new();

                for (index, (file, episode)) in selected.into_iter().enumerate() {
                    let number = episode_number(&episode);
                    let key = download_key(owner, item.id, index);
                    let auth = SourceAuth::Debrid {
                        profile: owner.clone(),
                        provider: *account,
                        torrent: id.as_str().to_owned(),
                        file: file.id.as_str().to_owned(),
                    };

                    if file.selected == Some(false) {
                        continue;
                    }

                    self.enqueue_debrid_link(
                        owner.clone(),
                        DebridDownloadRequest {
                            global_key: key.clone(),
                            title_key: Some(item.hint.title.clone()),
                            episode: Some(episode),
                            provider: *account,
                            title: item.title.clone(),
                            series_title: number.map(|_| item.title.clone()),
                            season: number.map(|_| 1),
                            episode_number: number,
                            url: String::new(),
                            quality_label: item.resolution.map(|value| format!("{value}p")),
                            expected_bytes: (file.size != 0).then_some(file.size),
                        },
                        auth,
                        Some(&file.path),
                        None,
                    )
                    .map_err(|_| Failure::Download)?;

                    keys.push(key);
                }

                if keys.is_empty() {
                    return Err(Failure::NoFiles);
                }

                Ok(Some(Transition::Track(Ticket::Downloads(keys))))
            }
        }
    }

    fn autodl_check_downloads(
        &self,
        owner: &ProfileId,
        item: &QueueItem,
        keys: &[String],
    ) -> Result<Option<Transition>, Failure> {
        let mut copies = Vec::new();

        for key in keys {
            let job = self
                .downloads
                .get(key)
                .map_err(|_| Failure::Download)?
                .ok_or(Failure::Download)?;

            match job.state {
                DownloadState::Completed => {
                    let copy = self
                        .downloads
                        .local_copy_by_key(owner, key)
                        .map_err(|_| Failure::Library)?
                        .ok_or(Failure::Library)?;

                    copies.push(copy);
                }
                DownloadState::Failed {
                    next_retry_at: None,
                    ..
                } => return Err(Failure::Download),
                _ => {}
            }
        }

        if copies.len() != keys.len() {
            return Ok(None);
        }

        for copy in copies {
            let episode = copy.canonical_episode.ok_or(Failure::Library)?;

            self.local
                .downloaded_file(&copy.primary_path, item.hint.title.clone(), episode)
                .map_err(|_| Failure::Library)?;
        }

        Ok(Some(Transition::Finish))
    }

    fn autodl_finish_external(
        &self,
        item: &QueueItem,
        directory: &Path,
        paths: &[String],
    ) -> Result<Option<Transition>, Failure> {
        let selected: Vec<_> = match_files(
            &item.hint.episodes,
            paths.iter().map(|path| (Path::new(path), path)),
        )
        .collect();

        if selected.is_empty() {
            return Err(Failure::NoFiles);
        }

        let root = directory.canonicalize();

        if root.is_err() && !stale(item) {
            return Ok(None);
        }

        let root = root.map_err(|_| Failure::Library)?;
        let configured = item
            .destination
            .root
            .as_deref()
            .ok_or(Failure::Library)?
            .canonicalize()
            .map_err(|_| Failure::Library)?;

        if !root.starts_with(configured) {
            return Err(Failure::Library);
        }

        for (relative, episode) in selected {
            let relative = Path::new(relative);

            if !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err(Failure::Library);
            }

            let path = root.join(relative).canonicalize();

            if path.is_err() && !stale(item) {
                return Ok(None);
            }

            let path = path.map_err(|_| Failure::Library)?;

            if !path.starts_with(&root) || !path.is_file() {
                return Err(Failure::Library);
            }

            self.local
                .downloaded_file(&path, item.hint.title.clone(), episode)
                .map_err(|_| Failure::Library)?;
        }

        Ok(Some(Transition::Finish))
    }

    async fn autodl_external(
        &self,
        owner: &ProfileId,
        target: Target,
    ) -> Result<ExternalClient, Failure> {
        self.autodl_ensure(owner)
            .map_err(|_| Failure::ClientConfiguration)?;

        let settings = self
            .settings()
            .map_err(|_| Failure::ClientConfiguration)?
            .streaming;
        let (endpoint, client, kind) = match target {
            Target::QBittorrent => (
                settings.qbittorrent,
                TorrentClient::QBittorrent,
                ClientKind::QBittorrent,
            ),
            Target::Transmission => (
                settings.transmission,
                TorrentClient::Transmission,
                ClientKind::Transmission,
            ),
            _ => return Err(Failure::ClientConfiguration),
        };
        let endpoint = endpoint.ok_or(Failure::ClientConfiguration)?;
        let key = client_secret(owner, client).map_err(|_| Failure::ClientConfiguration)?;
        let secret = self
            .streaming
            .secrets
            .get(&key)
            .map_err(|_| Failure::ClientConfiguration)?;
        let password = secret
            .as_ref()
            .map(|secret| std::str::from_utf8(secret.expose()))
            .transpose()
            .map_err(|_| Failure::ClientConfiguration)?
            .unwrap_or_default();

        ExternalClient::connect(kind, &endpoint.url, &endpoint.username, password)
            .await
            .map_err(|_| Failure::Client)
    }

    fn autodl_debrid(
        &self,
        owner: &ProfileId,
        account: akaru_types::DebridProvider,
    ) -> Result<Arc<dyn DebridProvider>, Failure> {
        let key = debrid_secret(owner, account).map_err(|_| Failure::ClientConfiguration)?;
        let client = ScopedClient::new(ClientProfile::default()).map_err(|_| Failure::Client)?;

        if self
            .streaming
            .secrets
            .get(&key)
            .map_err(|_| Failure::ClientConfiguration)?
            .is_none()
        {
            return Err(Failure::ClientConfiguration);
        }

        Ok(Arc::from(akaru_debrid::connect(
            debrid_kind(account),
            client,
            self.streaming.secrets.clone(),
            key,
        )))
    }
}

fn external_directory(item: &QueueItem) -> Result<(PathBuf, String), Failure> {
    let subdir = format!("Auto Downloader/{}", item.id);
    let local = item
        .destination
        .root
        .as_ref()
        .ok_or(Failure::Library)?
        .join(&subdir);
    let client = item.destination.client_directory.trim();

    let remote = if client.is_empty() {
        local.to_str().ok_or(Failure::Library)?.to_owned()
    } else {
        format!("{}/{subdir}", client.trim_end_matches(['/', '\\']))
    };

    Ok((local, remote))
}

fn stale(item: &QueueItem) -> bool {
    Timestamp::now()
        .unix_millis()
        .saturating_sub(item.updated_at.unix_millis())
        >= 180_000
}

fn match_files<'a, T: 'a>(
    episodes: &MatchedEpisodes,
    files: impl Iterator<Item = (&'a Path, &'a T)>,
) -> impl Iterator<Item = (&'a T, EpisodeRef)> {
    let entries: Vec<_> = files.filter(|(path, _)| video_path(path)).collect();
    let only = entries.len() == 1;
    let mut matched = HashSet::new();

    entries.into_iter().filter_map(move |(path, file)| {
        let episode = file_episode(episodes, path.file_name()?.to_str()?, only)?;

        matched.insert(episode.clone()).then_some((file, episode))
    })
}

fn download_key(owner: &ProfileId, id: u64, index: usize) -> String {
    format!("autodl:{}/{id}/{index}", owner.as_str())
}

fn episode_number(episode: &EpisodeRef) -> Option<u32> {
    match episode {
        EpisodeRef::Main { number } => Some(*number),
        _ => None,
    }
}

#[cfg(not(target_os = "ios"))]
fn torrent_request(
    owner: &ProfileId,
    item: &QueueItem,
    file: &TorrentFile,
    episode: EpisodeRef,
    key: String,
) -> EnqueueRequest {
    let tag = download_tag(&key);
    let extension = normalize_extension(
        file.path
            .extension()
            .and_then(|part| part.to_str())
            .unwrap_or("mkv"),
    );
    let number = episode_number(&episode);
    let section = Some("Auto Downloader");

    let relative_path = if let Some(number) = number {
        episode_relative_path(
            section,
            &item.title,
            Some(1),
            Some(number),
            &tag,
            &extension,
        )
    } else {
        movie_relative_path(section, &item.title, None, &tag, &extension)
    };

    EnqueueRequest {
        profile_id: owner.clone(),
        global_key: key,
        canonical_title: Some(item.hint.title.clone()),
        canonical_episode: Some(episode),
        source: SourceKind::Torrent,
        metadata: DownloadItemMetadata {
            title: item.title.clone(),
            series_title: number.map(|_| item.title.clone()),
            media_kind: if number.is_some() {
                DownloadMediaKind::Episode
            } else {
                DownloadMediaKind::Movie
            },
            season: number.map(|_| 1),
            episode: number,
            chapter: None,
            year: None,
            duration_ms: None,
            server_id: None,
            server_item_id: None,
            library_id: None,
            library_title: Some("Auto Downloader".into()),
            media_source_id: None,
            quality_label: item.resolution.map(|value| format!("{value}p")),
        },
        payload: Payload::TorrentFile(TorrentFilePayload {
            secret: item.source_secret.clone(),
            index: file.index,
            relative_path,
            bytes: file.bytes,
        }),
        attachments: Vec::new(),
    }
}
