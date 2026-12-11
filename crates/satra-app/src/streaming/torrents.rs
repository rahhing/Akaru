#[cfg(test)]
mod tests;

use std::{cmp::Reverse, path::Path, sync::Arc, time::Duration};

use futures_util::future::join_all;
use satra_debrid::{
    AddMode, CacheStatus, DebridError, DebridProvider, EpisodeFileSelector, FileId, FileSelector,
    InfoHash, MediaLink, ProviderKind, TorrentFile as DebridFile, TorrentId, TorrentSource,
    TorrentState, WaitFor, wait_for_torrent,
};
use satra_downloads::{
    DownloadItemMetadata, DownloadMediaKind, EnqueueRequest, Payload, SourceAuth, SourceKind,
    TorrentFilePayload, download_tag, episode_relative_path, movie_relative_path,
    normalize_extension,
};
use satra_ext_seanime::{
    SeanimeProvider,
    types::{AnimeSearchOptions, AnimeSmartSearchOptions, AnimeTorrent, ProviderSettings},
};
use satra_net::{ClientProfile, ScopedClient};
use satra_parse::habari;
use satra_secrets::{SecretId, SecretValue};
use satra_torrent::{AddTorrent, TorrentFile};
use uuid::Uuid;

use crate::{
    App, DebridDownloadRequest, EpisodeCard, EpisodeRef, ProfileId,
    streaming::{
        ResolvedStream, StreamingEpisode, StreamingError, StreamingProvider, StreamingSource,
        TorrentClient, debrid_kind, debrid_secret, debrid_slug, provider_kind, providers,
        resolution, video_path,
    },
};

const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
const TORRENT_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const CACHED_WAIT: Duration = Duration::from_secs(25);
const TRANSFER_WAIT: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum BatchFilter {
    #[default]
    Any,
    Episodes,
    Batches,
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct TorrentQuery {
    pub provider: Option<String>,
    pub query: String,
    pub resolution: String,
    pub batch: BatchFilter,
    pub release_group: String,
    pub title_wide: bool,
}

#[derive(Clone)]
pub struct TorrentRelease {
    pub provider: StreamingProvider,
    pub name: String,
    pub resolution: String,
    pub release_group: String,
    pub episode: Option<u32>,
    pub batch: bool,
    pub seeders: i64,
    pub size: String,
    pub date: String,
    pub best_release: bool,
    torrent: AnimeTorrent,
}

#[derive(Clone)]
pub struct DebridStream {
    pub link: MediaLink,
    pub filename: String,
    pub size: u64,
    pub account: satra_types::DebridProvider,
    torrent: TorrentId,
    file: FileId,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) struct SearchKey {
    profile: ProfileId,
    providers: Vec<Uuid>,
    anilist: u32,
    episode: u32,
    query: TorrentQuery,
    preferred: String,
    resolution: String,
}

impl App {
    pub async fn search_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        query: TorrentQuery,
    ) -> Result<Vec<TorrentRelease>, StreamingError> {
        self.ensure_streaming_online()?;

        let profile = self.streaming_profile()?;
        let anilist = episode.title_id()?;
        let settings = self.settings()?.streaming;
        let extensions = self.extensions()?;
        let mut available = providers(&extensions, StreamingSource::Torrent)?;

        if available.is_empty() {
            return Err(StreamingError::NoTorrentProviders);
        }
        if let Some(selected) = &query.provider {
            available.retain(|provider| provider.id == *selected);
        }
        if available.is_empty() {
            return Err(StreamingError::ProviderUnavailable);
        }

        let key = SearchKey {
            profile: profile.clone(),
            providers: available.iter().map(|provider| provider.revision).collect(),
            anilist,
            episode: episode.number,
            query: query.clone(),
            preferred: settings.torrent_provider,
            resolution: settings.torrent_resolution,
        };

        if let Some((created, saved)) = self.streaming.torrent_results.lock().get(&key)
            && created.elapsed() < Duration::from_secs(90)
        {
            return Ok(saved.clone());
        }

        let results = join_all(available.into_iter().map(|provider| {
            let extensions = extensions.clone();
            let query = &query;

            async move {
                let extension = extensions
                    .streaming_provider(
                        &provider.id,
                        provider_kind(StreamingSource::Torrent),
                        provider.revision,
                    )
                    .await?;
                let torrents = searches(&extension, episode, query).await?;

                Ok::<_, StreamingError>(
                    torrents
                        .into_iter()
                        .map(move |torrent| release(&provider, torrent)),
                )
            }
        }))
        .await;
        let mut releases = Vec::new();
        let mut errors = Vec::new();

        for result in results {
            match result {
                Ok(found) => releases.extend(found),
                Err(error) => errors.push(error),
            }
        }

        self.ensure_streaming_profile(&profile)?;
        filter_and_rank(&mut releases, &key);

        if releases.is_empty() && errors.len() == key.providers.len() {
            return Err(errors.remove(0));
        }

        let mut cache = self.streaming.torrent_results.lock();

        if cache.len() >= 128 {
            cache.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(90));
        }
        if cache.len() < 128 {
            cache.insert(key, (std::time::Instant::now(), releases.clone()));
        }

        Ok(releases)
    }

    pub async fn torrent_files(
        &self,
        release: &TorrentRelease,
    ) -> Result<Vec<TorrentFile>, StreamingError> {
        let profile = self.streaming_profile()?;
        let magnet = self.torrent_magnet(release).await?;
        let session = self.torrent_session().await?;

        let mut files = tokio::time::timeout(
            METADATA_TIMEOUT,
            session.files(AddTorrent::from_url(magnet)),
        )
        .await
        .map_err(StreamingError::TorrentMetadataTimeout)??;

        self.ensure_streaming_profile(&profile)?;
        files.retain(|file| video_path(&file.path));

        if files.is_empty() {
            return Err(StreamingError::FilesMissing);
        }

        Ok(files)
    }

    pub(super) async fn play_torrent(
        &self,
        episode: &StreamingEpisode,
        release: &TorrentRelease,
        file: Option<usize>,
    ) -> Result<ResolvedStream, StreamingError> {
        let files = self.torrent_files(release).await?;
        let selected = match file {
            Some(file) => files.iter().find(|candidate| candidate.index == file),
            None => select_torrent_file(&files, episode.number),
        }
        .ok_or(StreamingError::FileRequired)?;
        let magnet = self.torrent_magnet(release).await?;
        let session = self.torrent_session().await?;

        let hash = tokio::time::timeout(
            METADATA_TIMEOUT,
            session.add_file(AddTorrent::from_url(magnet), selected.index),
        )
        .await
        .map_err(StreamingError::TorrentMetadataTimeout)??;
        let prepared = session
            .prepare(hash, selected.index, TORRENT_STARTUP_TIMEOUT)
            .await?;

        Ok(ResolvedStream::Torrent { session, prepared })
    }

    pub async fn resolve_debrid(
        &self,
        episode: &StreamingEpisode,
        release: &TorrentRelease,
        allow_uncached: bool,
    ) -> Result<DebridStream, StreamingError> {
        let profile = self.streaming_profile()?;
        let (account, provider) = self.debrid_provider(&profile)?;
        let magnet = self.torrent_magnet(release).await?;

        let hit = if allow_uncached || provider.kind() == ProviderKind::TorBox {
            false
        } else {
            let hash = magnet_hash(&magnet).ok_or(StreamingError::Magnet)?;
            let statuses = provider.check_cache(&[hash]).await?;

            matches!(statuses.as_slice(), [CacheStatus::Hit { .. }])
        };
        let link = convert(
            provider.as_ref(),
            account,
            &magnet,
            episode.number,
            allow_uncached,
            hit,
        )
        .await?;

        self.ensure_streaming_profile(&profile)?;

        Ok(link)
    }

    pub(super) async fn cached_debrid(
        &self,
        episode: &StreamingEpisode,
    ) -> Result<DebridStream, StreamingError> {
        let profile = self.streaming_profile()?;
        let (account, provider) = self.debrid_provider(&profile)?;
        let releases = self
            .search_torrent_releases(episode, TorrentQuery::default())
            .await?;

        if releases.is_empty() {
            return Err(StreamingError::TorrentsMissing);
        }

        let mut magnets = Vec::new();
        let mut hashes = Vec::new();

        for release in releases.iter().take(12) {
            if let Ok(magnet) = self.torrent_magnet(release).await
                && let Some(hash) = magnet_hash(&magnet)
            {
                magnets.push(magnet);
                hashes.push(hash);
            }
        }

        let statuses = provider.check_cache(&hashes).await?;

        if !statuses.is_empty()
            && statuses
                .iter()
                .all(|status| *status == CacheStatus::Unsupported)
        {
            return Err(DebridError::CachedOnlyUnsupported {
                provider: provider.kind(),
            }
            .into());
        }

        for (magnet, status) in magnets.iter().zip(statuses) {
            if let CacheStatus::Hit { .. } = status {
                match convert(
                    provider.as_ref(),
                    account,
                    magnet,
                    episode.number,
                    false,
                    true,
                )
                .await
                {
                    Ok(stream) => return Ok(stream),
                    Err(StreamingError::FilesMissing | StreamingError::FileRequired)
                    | Err(StreamingError::Debrid(DebridError::NotCached { .. })) => continue,
                    Err(error) => return Err(error),
                }
            }
        }

        Err(DebridError::NotCached {
            provider: provider.kind(),
        }
        .into())
    }

    pub async fn download_torrent_from_debrid(
        &self,
        episode: &EpisodeCard,
        series: &str,
        release: &TorrentRelease,
    ) -> Result<(), StreamingError> {
        let anime = self.streaming_episode(series, episode)?;
        let profile = self.streaming_profile()?;
        let resolved = self.resolve_debrid(&anime, release, true).await?;
        let movie = episode.reference == EpisodeRef::Movie;

        let key = format!(
            "debrid:{}/{}/{}/{}",
            profile.as_str(),
            debrid_slug(resolved.account),
            anime.media.id,
            anime.number
        );

        self.ensure_streaming_profile(&profile)?;

        let auth = SourceAuth::Debrid {
            profile: profile.clone(),
            provider: resolved.account,
            torrent: resolved.torrent.as_str().to_owned(),
            file: resolved.file.as_str().to_owned(),
        };

        self.enqueue_debrid_link(
            profile,
            DebridDownloadRequest {
                global_key: key,
                title_key: Some(episode.title_key.clone()),
                episode: Some(episode.reference.clone()),
                provider: resolved.account,
                title: episode.title.clone(),
                series_title: (!movie).then(|| series.to_owned()),
                season: (!movie).then_some(1),
                episode_number: (!movie).then_some(anime.number),
                url: String::new(),
                quality_label: Some(release.resolution.clone()).filter(|value| !value.is_empty()),
                expected_bytes: (resolved.size != 0).then_some(resolved.size),
            },
            auth,
            Some(&resolved.filename),
        )?;

        Ok(())
    }

    pub async fn download_torrent(
        &self,
        episode: &EpisodeCard,
        series: &str,
        release: &TorrentRelease,
        file: Option<usize>,
    ) -> Result<(), StreamingError> {
        let client = self.settings()?.streaming.torrent_client;

        if client != TorrentClient::BuiltIn {
            return self.submit_external_torrent(client, release).await;
        }

        let profile = self.streaming_profile()?;
        let anime = self.streaming_episode(series, episode)?;
        let magnet = self.torrent_magnet(release).await?;
        let files = self.torrent_files(release).await?;

        let selected = match file {
            Some(index) => files.iter().find(|file| file.index == index),
            None => select_torrent_file(&files, anime.number),
        }
        .ok_or(StreamingError::FileRequired)?;
        let hash = magnet_hash(&magnet).ok_or(StreamingError::Magnet)?;
        let movie = episode.reference == EpisodeRef::Movie;

        let global_key = format!(
            "torrent:{}/{}/{}/{}",
            profile.as_str(),
            anime.media.id,
            hash.as_str(),
            selected.index
        );
        let tag = download_tag(&global_key);
        let secret = SecretId::new(format!("streaming/download/{tag}"))?;
        let extension = normalize_extension(
            selected
                .path
                .extension()
                .and_then(|part| part.to_str())
                .unwrap_or("mkv"),
        );

        let relative_path = if movie {
            movie_relative_path(Some("Torrent"), series, None, &tag, &extension)
        } else {
            episode_relative_path(
                Some("Torrent"),
                series,
                Some(1),
                Some(anime.number),
                &tag,
                &extension,
            )
        };
        let request = EnqueueRequest {
            profile_id: profile.clone(),
            global_key,
            canonical_title: Some(episode.title_key.clone()),
            canonical_episode: Some(episode.reference.clone()),
            source: SourceKind::Torrent,
            metadata: DownloadItemMetadata {
                title: episode.title.clone(),
                series_title: (!movie).then(|| series.to_owned()),
                media_kind: if movie {
                    DownloadMediaKind::Movie
                } else {
                    DownloadMediaKind::Episode
                },
                season: (!movie).then_some(1),
                episode: (!movie).then_some(anime.number),
                chapter: None,
                year: None,
                duration_ms: episode.duration.map(|duration| duration.as_millis()),
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: Some("Torrent".to_owned()),
                media_source_id: None,
                quality_label: Some(release.resolution.clone()).filter(|value| !value.is_empty()),
            },
            payload: Payload::TorrentFile(TorrentFilePayload {
                secret: secret.as_str().to_owned(),
                index: selected.index,
                relative_path,
                bytes: selected.bytes,
            }),
            attachments: Vec::new(),
        };

        self.ensure_streaming_profile(&profile)?;
        self.streaming
            .secrets
            .set(&secret, &SecretValue::new(magnet.into_bytes()))?;
        self.enqueue_download(request)?;

        Ok(())
    }

    pub async fn torrent_magnet(&self, release: &TorrentRelease) -> Result<String, StreamingError> {
        self.ensure_streaming_online()?;

        let extensions = self.extensions()?;
        let provider = &release.provider;
        let available = providers(&extensions, StreamingSource::Torrent)?;

        if !available.contains(provider) {
            return Err(StreamingError::ProviderUnavailable);
        }

        if let Some(magnet) = valid_magnet(&release.torrent.magnet_link) {
            return Ok(magnet);
        }

        let extension = extensions
            .streaming_provider(
                &provider.id,
                provider_kind(StreamingSource::Torrent),
                provider.revision,
            )
            .await?;
        let magnet = extension.torrent_magnet_link(&release.torrent).await?;

        valid_magnet(&magnet).ok_or(StreamingError::Magnet)
    }

    fn debrid_provider(
        &self,
        profile: &ProfileId,
    ) -> Result<(satra_types::DebridProvider, Arc<dyn DebridProvider>), StreamingError> {
        self.ensure_streaming_online()?;

        let account = self
            .settings()?
            .streaming
            .debrid
            .ok_or(StreamingError::NoDebridAccount)?;
        let secret = debrid_secret(profile, account)?;
        let kind = debrid_kind(account);
        let mut providers = self.streaming.debrid.lock();

        if self.streaming.secrets.get(&secret)?.is_none() {
            return Err(StreamingError::NoDebridAccount);
        }

        let provider = if let Some(existing) = providers.get(&(profile.clone(), kind)) {
            existing.clone()
        } else {
            let client =
                ScopedClient::new(ClientProfile::default()).map_err(StreamingError::Network)?;
            let connected = Arc::from(satra_debrid::connect(
                kind,
                client,
                self.streaming.secrets.clone(),
                secret,
            ));

            providers.insert((profile.clone(), kind), Arc::clone(&connected));

            connected
        };

        Ok((account, provider))
    }
}

async fn searches(
    extension: &SeanimeProvider,
    episode: &StreamingEpisode,
    query: &TorrentQuery,
) -> Result<Vec<AnimeTorrent>, StreamingError> {
    let title = if query.query.trim().is_empty() {
        &episode.media.romaji_title
    } else {
        &query.query
    };
    let settings = extension.settings().await?;

    if let ProviderSettings::AnimeTorrentProvider(settings) = settings
        && settings.can_smart_search
        && !query.title_wide
    {
        let mut request = AnimeSmartSearchOptions {
            media: episode.media.clone(),
            query: query.query.clone(),
            episode_number: i64::from(episode.number),
            resolution: query.resolution.clone(),
            ..AnimeSmartSearchOptions::default()
        };

        if query.batch == BatchFilter::Episodes {
            return Ok(extension.smart_search_torrents(&request).await?);
        }
        if query.batch == BatchFilter::Batches {
            request.batch = true;
            return Ok(extension.smart_search_torrents(&request).await?);
        }

        let mut batch = request.clone();

        batch.batch = true;

        let (episodes, batches) = tokio::join!(
            extension.smart_search_torrents(&request),
            extension.smart_search_torrents(&batch),
        );

        return match (episodes, batches) {
            (Ok(mut episodes), Ok(batches)) => {
                episodes.extend(batches);

                Ok(episodes)
            }
            (Ok(releases), Err(_)) | (Err(_), Ok(releases)) => Ok(releases),
            (Err(error), Err(_)) => Err(error.into()),
        };
    }

    Ok(extension
        .search_torrents(&AnimeSearchOptions {
            media: episode.media.clone(),
            query: title.to_owned(),
        })
        .await?)
}

pub(super) fn release(provider: &StreamingProvider, torrent: AnimeTorrent) -> TorrentRelease {
    let parsed = habari::parse(&torrent.name);
    let batch = torrent.is_batch || parsed.episode_number.len() > 1;
    let episode = u32::try_from(torrent.episode_number)
        .ok()
        .filter(|number| *number > 0)
        .or_else(|| {
            parsed
                .episode_number
                .first()
                .and_then(|number| number.parse().ok())
        });

    TorrentRelease {
        provider: provider.clone(),
        name: torrent.name.clone(),
        resolution: if torrent.resolution.is_empty() {
            parsed.video_resolution
        } else {
            torrent.resolution.clone()
        },
        release_group: if torrent.release_group.is_empty() {
            parsed.release_group
        } else {
            torrent.release_group.clone()
        },
        episode,
        batch,
        seeders: torrent.seeders,
        size: torrent.formatted_size.clone(),
        date: torrent.date.clone(),
        best_release: torrent.is_best_release,
        torrent,
    }
}

pub(super) fn filter_and_rank(releases: &mut Vec<TorrentRelease>, key: &SearchKey) {
    let requested = resolution(&key.query.resolution);
    let preferred = resolution(&key.resolution);
    let group = key.query.release_group.trim();
    let mut duplicates = std::collections::HashSet::new();

    releases.retain(|release| {
        (key.query.title_wide
            || release.batch
            || release.episode == Some(key.episode)
            || (release.episode.is_none() && key.episode == 1))
            && match key.query.batch {
                BatchFilter::Any => true,
                BatchFilter::Episodes => !release.batch,
                BatchFilter::Batches => release.batch,
            }
            && (requested == 0 || resolution(&release.resolution) == requested)
            && (group.is_empty() || release.release_group.eq_ignore_ascii_case(group))
            && duplicates.insert((release.provider.id.clone(), release.name.clone()))
    });
    releases.sort_by_key(|release| {
        let size = resolution(&release.resolution);

        Reverse((
            release.seeders > 0,
            release.provider.id == key.preferred,
            preferred != 0 && size == preferred,
            !release.batch && release.episode == Some(key.episode),
            release.best_release,
            size,
            release.seeders,
        ))
    });
}

pub(super) fn select_torrent_file(files: &[TorrentFile], episode: u32) -> Option<&TorrentFile> {
    if files.len() == 1 {
        return files.first();
    }

    let selector = EpisodeFileSelector {
        season: None,
        episode,
    };
    let entries = files
        .iter()
        .map(|file| DebridFile {
            id: FileId::new(file.index.to_string()),
            path: file.path.to_string_lossy().into_owned(),
            size: file.bytes,
            selected: None,
        })
        .collect::<Vec<_>>();

    let index = selector
        .select(&entries)?
        .id
        .as_str()
        .parse::<usize>()
        .ok()?;

    files.iter().find(|file| file.index == index)
}

pub(super) async fn convert(
    provider: &dyn DebridProvider,
    account: satra_types::DebridProvider,
    magnet: &str,
    episode: u32,
    allow_uncached: bool,
    confirmed_cached: bool,
) -> Result<DebridStream, StreamingError> {
    let mode = if allow_uncached {
        AddMode::AllowUncached
    } else if provider.kind() == ProviderKind::TorBox {
        AddMode::CachedOnly
    } else if confirmed_cached {
        AddMode::AllowUncached
    } else {
        return Err(DebridError::NotCached {
            provider: provider.kind(),
        }
        .into());
    };
    let deadline = if allow_uncached {
        TRANSFER_WAIT
    } else {
        CACHED_WAIT
    };
    let id = provider.add(TorrentSource::Magnet(magnet), mode).await?;

    let torrent = wait_for_torrent(provider, &id, WaitFor::Files, deadline).await?;
    let selector = EpisodeFileSelector {
        season: None,
        episode,
    };
    let files = torrent
        .files
        .iter()
        .filter(|file| video_path(Path::new(&file.path)))
        .cloned()
        .collect::<Vec<_>>();
    let file = match files.as_slice() {
        [] => return Err(StreamingError::FilesMissing),
        [file] => file,
        files => selector.select(files).ok_or(StreamingError::FileRequired)?,
    };

    if torrent.state != TorrentState::Ready {
        if torrent.state == TorrentState::AwaitingFileSelection {
            let files = if provider.kind() == ProviderKind::RealDebrid {
                files.iter().map(|file| file.id.clone()).collect::<Vec<_>>()
            } else {
                vec![file.id.clone()]
            };

            provider.select_files(&torrent, &files).await?;
        }

        wait_for_torrent(provider, &id, WaitFor::Ready, deadline).await?;
    }

    let link = provider.file_link(&id, &file.id).await?;

    Ok(DebridStream {
        link,
        filename: file.path.clone(),
        size: file.size,
        account,
        torrent: id,
        file: file.id.clone(),
    })
}

pub(super) fn valid_magnet(value: &str) -> Option<String> {
    let value = value.trim();

    magnet_hash(value).map(|_| value.to_owned())
}

fn magnet_hash(value: &str) -> Option<InfoHash> {
    if !value.starts_with("magnet:?") {
        return None;
    }

    let magnet = satra_torrent::Magnet::parse(value).ok()?;
    let hash = magnet.as_id20()?;

    InfoHash::new(&hash.as_string()).ok()
}
