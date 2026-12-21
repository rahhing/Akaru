mod browse;
mod preferences;

pub use browse::{TorrentSearch, TorrentSort};

#[cfg(test)]
mod tests;

use std::{
    cmp::Reverse,
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_debrid::{
    AddMode, CacheStatus, DebridError, DebridProvider, EpisodeFileSelector, FileId, FileSelector,
    InfoHash, MediaLink, ProviderKind, TorrentFile as DebridFile, TorrentId, TorrentSource,
    TorrentState, WaitFor, wait_for_torrent,
};
use akaru_downloads::{
    DownloadItemMetadata, DownloadMediaKind, EnqueueRequest, Payload, SourceAuth, SourceKind,
    TorrentFilePayload, download_tag, episode_relative_path, movie_relative_path,
    normalize_extension,
};
use akaru_ext_seanime::{
    SeanimeProvider,
    types::{AnimeSearchOptions, AnimeSmartSearchOptions, AnimeTorrent, ProviderSettings},
};
use akaru_net::{ClientProfile, ScopedClient};
use akaru_parse::habari;
use akaru_secrets::{SecretId, SecretValue};
#[cfg(not(target_os = "ios"))]
use akaru_torrent::AddTorrent;
use akaru_torrent::TorrentFile;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt, stream};
use sha2::{Digest, Sha256};
use tokio::time::Instant as Deadline;
use uuid::Uuid;

use crate::{
    App, DebridDownloadRequest, EpisodeCard, EpisodeRef, ProfileId,
    streaming::{
        ResolvedStream, StreamingEpisode, StreamingError, StreamingProvider, StreamingSource,
        TorrentClient, debrid_kind, debrid_secret, debrid_slug, provider_kind, providers,
        video_path,
    },
};

const SEARCH_TIMEOUT: Duration = Duration::from_secs(25);
const SEARCH_TTL: Duration = Duration::from_secs(90);
const MAX_SEARCH_PAGES: usize = 128;
#[cfg(not(target_os = "ios"))]
const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_os = "ios"))]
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

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct TorrentQuery {
    /// None searches all enabled providers. Otherwise only this explicit set is used.
    pub provider: Option<String>,
    pub additional_providers: Vec<String>,
    pub smart_search: bool,
    pub best_only: bool,
    pub query: String,
    pub resolution: String,
    pub batch: BatchFilter,
    pub release_group: String,
    pub title_wide: bool,
}

impl Default for TorrentQuery {
    fn default() -> Self {
        Self {
            provider: None,
            additional_providers: Vec::new(),
            smart_search: true,
            best_only: false,
            query: String::new(),
            resolution: String::new(),
            batch: BatchFilter::Any,
            release_group: String::new(),
            title_wide: false,
        }
    }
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
    /// Provider metadata only; this does not assert availability or playback readiness.
    pub confirmed: bool,
    pub codec: String,
    pub audio: String,
    pub subtitles: String,
    resolution_height: u32,
    size_bytes: Option<u64>,
    published_at: Option<i64>,
    torrent: Arc<AnimeTorrent>,
}

impl TorrentRelease {
    pub fn download_id(&self) -> String {
        let (provider, id) = self.identity();
        let digest = Sha256::digest(format!("{provider}\0{id}"));

        format!("release:{}", URL_SAFE_NO_PAD.encode(digest))
    }
}

#[derive(Clone)]
pub struct DebridStream {
    pub link: MediaLink,
    pub filename: String,
    pub size: u64,
    pub account: akaru_types::DebridProvider,
    torrent: TorrentId,
    file: FileId,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct SearchKey {
    profile: ProfileId,
    providers: Vec<Uuid>,
    anilist: u32,
    movie: bool,
    episode: u32,
    query: TorrentQuery,
    preferred: String,
    resolution: String,
}

#[derive(Default)]
pub(super) struct SearchCache {
    generation: u64,
    pages: HashMap<SearchKey, (Instant, Arc<[TorrentRelease]>)>,
}

impl SearchCache {
    fn lookup(&mut self, key: &SearchKey, refresh: bool) -> (u64, Option<Arc<[TorrentRelease]>>) {
        if refresh {
            self.generation = self.generation.wrapping_add(1);
            self.pages.remove(key);
        }

        let saved = self
            .pages
            .get(key)
            .filter(|(created, _)| created.elapsed() < SEARCH_TTL)
            .map(|(_, rows)| Arc::clone(rows));
        (self.generation, saved)
    }

    fn save(&mut self, key: SearchKey, generation: u64, rows: Arc<[TorrentRelease]>) {
        // Never allow an older, overlapping request to undo an explicit refresh.
        if self.generation != generation {
            return;
        }
        if self.pages.len() >= MAX_SEARCH_PAGES {
            self.pages
                .retain(|_, (time, _)| time.elapsed() < SEARCH_TTL);
        }
        if self.pages.len() < MAX_SEARCH_PAGES {
            self.pages.insert(key, (Instant::now(), rows));
        }
    }
}

impl App {
    pub async fn search_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        query: TorrentQuery,
    ) -> Result<Vec<TorrentRelease>, StreamingError> {
        Ok(self.browse_torrent_releases(episode, query).await?.releases)
    }

    /// Keep successful results visible when an additional provider or batch search fails.
    pub async fn browse_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        query: TorrentQuery,
    ) -> Result<TorrentSearch, StreamingError> {
        self.load_torrent_releases(episode, query, false).await
    }

    /// Explicit refresh bypasses only this search's saved results.
    pub async fn refresh_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        query: TorrentQuery,
    ) -> Result<TorrentSearch, StreamingError> {
        self.load_torrent_releases(episode, query, true).await
    }

    async fn load_torrent_releases(
        &self,
        episode: &StreamingEpisode,
        mut query: TorrentQuery,
        refresh: bool,
    ) -> Result<TorrentSearch, StreamingError> {
        self.ensure_streaming_online()?;

        let profile = self.streaming_profile()?;
        let anilist = episode.title_id()?;
        let settings = self.settings()?.streaming;
        let extensions = self.extensions()?;
        let mut available = providers(&extensions, StreamingSource::Torrent)?;

        let mut failed_providers = query.select_providers(&mut available)?;

        let searched = available.len() + failed_providers.len();
        let preferred = query.provider.clone().unwrap_or(settings.torrent_provider);
        let key = SearchKey {
            profile: profile.clone(),
            providers: available.iter().map(|provider| provider.revision).collect(),
            anilist,
            movie: episode.media.format.eq_ignore_ascii_case("MOVIE"),
            episode: episode.number,
            query,
            preferred,
            resolution: settings.torrent_resolution,
        };

        let (generation, saved) = self.streaming.torrent_results.lock().lookup(&key, refresh);

        if let Some(saved) = saved {
            self.ensure_streaming_profile(&profile)?;
            return Ok(TorrentSearch {
                releases: saved.to_vec(),
                failed_providers,
                searched,
            });
        }

        // Fill freed slots even if the first provider stalls. One deadline covers
        // all selected providers; sort back into stable provider order for ties.
        let deadline = Deadline::now() + SEARCH_TIMEOUT;
        let mut results =
            stream::iter(available.into_iter().enumerate().map(|(index, provider)| {
                let extensions = &extensions;
                let query = &key.query;
                async move {
                    let result = async {
                        let extension = provider_call(
                            deadline,
                            extensions.streaming_provider(
                                &provider.id,
                                provider_kind(StreamingSource::Torrent),
                                provider.revision,
                            ),
                        )
                        .await?;
                        searches(&extension, episode, query, deadline).await
                    }
                    .await;
                    (index, provider, result)
                }
            }))
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;

        results.sort_unstable_by_key(|(index, _, _)| *index);

        self.ensure_streaming_profile(&profile)?;

        let current = providers(&extensions, StreamingSource::Torrent)?;
        let mut releases = Vec::new();
        let mut failure = None;
        let mut responded = false;

        for (_, provider, result) in results {
            if !current.contains(&provider) {
                failed_providers.push(provider.name.clone());
                failure.get_or_insert(StreamingError::ProviderUnavailable);
                continue;
            }
            match result {
                Ok(found) => {
                    responded = true;
                    if found.partial {
                        failed_providers.push(provider.name.clone());
                    }
                    releases.extend(found.rows.into_iter().map(|item| {
                        let mut row = release(&provider, item);
                        // A number in a film title is not an episode identifier.
                        if key.movie && row.torrent.episode_number <= 0 {
                            row.episode = None;
                        }
                        row
                    }));
                }
                Err(error) => {
                    failed_providers.push(provider.name.clone());
                    failure.get_or_insert(error);
                }
            }
        }
        if !responded {
            return Err(failure.unwrap_or(StreamingError::ProviderUnavailable));
        }
        filter_and_rank(&mut releases, &key);

        // A retry must reach a failed source immediately, not replay an incomplete page.
        self.ensure_streaming_profile(&profile)?;
        if failed_providers.is_empty() && browse::cacheable(&releases) {
            // Clone display fields outside the shared lock. The provider payloads
            // are immutable and may contain large links, so share them with the UI.
            let snapshot = Arc::from(releases.as_slice());

            self.streaming
                .torrent_results
                .lock()
                .save(key, generation, snapshot);
        }

        Ok(TorrentSearch {
            releases,
            failed_providers,
            searched,
        })
    }

    #[cfg(target_os = "ios")]
    pub async fn torrent_files(
        &self,
        release: &TorrentRelease,
    ) -> Result<Vec<TorrentFile>, StreamingError> {
        let _ = self.streaming_profile()?;
        let _ = self.torrent_magnet(release).await?;

        Err(akaru_torrent::TorrentError::PlatformUnsupported.into())
    }

    #[cfg(not(target_os = "ios"))]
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

    #[cfg(target_os = "ios")]
    pub(super) async fn play_torrent(
        &self,
        _episode: &StreamingEpisode,
        _release: &TorrentRelease,
        _file: Option<usize>,
    ) -> Result<ResolvedStream, StreamingError> {
        Err(akaru_torrent::TorrentError::PlatformUnsupported.into())
    }

    #[cfg(not(target_os = "ios"))]
    pub(super) async fn play_torrent(
        &self,
        episode: &StreamingEpisode,
        release: &TorrentRelease,
        file: Option<usize>,
    ) -> Result<ResolvedStream, StreamingError> {
        release.check_episode(episode.number)?;

        let files = self.torrent_files(release).await?;
        let selected = choose_file(&files, episode, file)?;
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
        release.check_episode(episode.number)?;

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
            episode,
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
        let releases = self.automatic_torrent_releases(episode, true).await?;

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
                match convert(provider.as_ref(), account, magnet, episode, false, true).await {
                    Ok(stream) => return Ok(stream),
                    Err(
                        StreamingError::FilesMissing
                        | StreamingError::FileRequired
                        | StreamingError::EpisodeMismatch,
                    )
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
            Some(release.download_id()),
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
        let anime = self.streaming_episode(series, episode)?;

        release.check_episode(anime.number)?;

        let client = self.settings()?.streaming.torrent_client;

        if client != TorrentClient::BuiltIn {
            return self.submit_external_torrent(client, release).await;
        }

        let profile = self.streaming_profile()?;
        let magnet = self.torrent_magnet(release).await?;
        let files = self.torrent_files(release).await?;

        let selected = choose_file(&files, &anime, file)?;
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
                media_source_id: Some(release.download_id()),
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
    ) -> Result<(akaru_types::DebridProvider, Arc<dyn DebridProvider>), StreamingError> {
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
            let connected = Arc::from(akaru_debrid::connect(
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

struct ProviderPage {
    rows: Vec<AnimeTorrent>,
    partial: bool,
}

impl From<Vec<AnimeTorrent>> for ProviderPage {
    fn from(rows: Vec<AnimeTorrent>) -> Self {
        Self {
            rows,
            partial: false,
        }
    }
}

impl ProviderPage {
    fn merge(
        episodes: Result<Vec<AnimeTorrent>, StreamingError>,
        batches: Result<Vec<AnimeTorrent>, StreamingError>,
    ) -> Result<Self, StreamingError> {
        match (episodes, batches) {
            (Ok(mut episodes), Ok(batches)) => {
                episodes.extend(batches);
                Ok(episodes.into())
            }
            (Ok(rows), Err(_)) | (Err(_), Ok(rows)) => Ok(Self {
                rows,
                partial: true,
            }),
            (Err(error), Err(_)) => Err(error),
        }
    }
}

async fn provider_call<T, E: Into<StreamingError>>(
    deadline: Deadline,
    call: impl Future<Output = Result<T, E>>,
) -> Result<T, StreamingError> {
    if Deadline::now() >= deadline {
        return Err(StreamingError::ProviderTimeout);
    }
    tokio::time::timeout_at(deadline, call)
        .await
        .map_err(|_| StreamingError::ProviderTimeout)?
        .map_err(Into::into)
}

async fn searches(
    extension: &SeanimeProvider,
    episode: &StreamingEpisode,
    query: &TorrentQuery,
    deadline: Deadline,
) -> Result<ProviderPage, StreamingError> {
    if query.smart_search
        && !query.title_wide
        && let ProviderSettings::AnimeTorrentProvider(settings) =
            provider_call(deadline, extension.settings()).await?
        && settings.can_smart_search
    {
        let request = AnimeSmartSearchOptions {
            media: episode.media.clone(),
            query: query.query.clone(),
            episode_number: i64::from(episode.number),
            resolution: query.resolution.clone(),
            best_releases: query.best_only,
            batch: query.batch == BatchFilter::Batches,
            ..AnimeSmartSearchOptions::default()
        };

        if query.batch != BatchFilter::Any {
            return Ok(
                provider_call(deadline, extension.smart_search_torrents(&request))
                    .await?
                    .into(),
            );
        }

        let batch = AnimeSmartSearchOptions {
            batch: true,
            ..request.clone()
        };
        // Isolate both calls: even a timed-out batch lookup must not discard
        // successfully returned episode matches (or vice versa).
        let (episodes, batches) = tokio::join!(
            provider_call(deadline, extension.smart_search_torrents(&request)),
            provider_call(deadline, extension.smart_search_torrents(&batch)),
        );

        return ProviderPage::merge(episodes, batches);
    }

    let request = AnimeSearchOptions {
        media: episode.media.clone(),
        query: if query.query.is_empty() {
            episode.media.romaji_title.clone()
        } else {
            query.query.clone()
        },
    };
    Ok(provider_call(deadline, extension.search_torrents(&request))
        .await?
        .into())
}

pub(super) fn release(provider: &StreamingProvider, torrent: AnimeTorrent) -> TorrentRelease {
    let parsed = habari::parse(&torrent.name);
    let batch = torrent.is_batch
        || parsed.episode_number.len() > 1
        || parsed
            .release_information
            .iter()
            .any(|term| term.eq_ignore_ascii_case("batch"));
    let episode = u32::try_from(torrent.episode_number)
        .ok()
        .filter(|number| *number > 0)
        .or_else(|| {
            parsed
                .episode_number
                .first()
                .and_then(|number| number.parse().ok())
        });

    let (codec, audio, subtitles) = browse::release_badges(&parsed);
    let resolution = browse::first_label(&torrent.resolution, parsed.video_resolution);
    let resolution_height = browse::resolution_height(&resolution);
    let (size, size_bytes) = browse::release_size(&torrent);
    let (date, published_at) = browse::release_date(&torrent.date);
    TorrentRelease {
        provider: provider.clone(),
        name: torrent.name.trim().to_owned(),
        resolution,
        resolution_height,
        release_group: browse::first_label(&torrent.release_group, parsed.release_group),
        episode,
        batch,
        seeders: torrent.seeders,
        size,
        size_bytes,
        date,
        published_at,
        best_release: torrent.is_best_release,
        confirmed: torrent.confirmed,
        codec,
        audio,
        subtitles,
        torrent: Arc::new(torrent),
    }
}

fn filter_and_rank(releases: &mut Vec<TorrentRelease>, key: &SearchKey) {
    let requested = browse::resolution_height(&key.query.resolution);
    let preferred = browse::resolution_height(&key.resolution);
    let group = key.query.release_group.trim();
    let mut duplicates = std::collections::HashSet::new();

    releases.retain(|release| {
        !release.name.is_empty()
            && (!key.query.best_only || release.best_release)
            && (key.query.title_wide
                || release.batch
                || release.episode == Some(key.episode)
                || (release.episode.is_none() && key.episode == 1))
            && match key.query.batch {
                BatchFilter::Any => true,
                BatchFilter::Episodes => !release.batch,
                BatchFilter::Batches => release.batch,
            }
            && (requested == 0 || release.resolution_height == requested)
            && (group.is_empty() || release.release_group.eq_ignore_ascii_case(group))
            && duplicates.insert(release.identity())
    });
    releases.sort_by_key(|release| {
        let size = release.resolution_height;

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

fn choose_file<'a>(
    files: &'a [TorrentFile],
    episode: &StreamingEpisode,
    index: Option<usize>,
) -> Result<&'a TorrentFile, StreamingError> {
    let candidate = match index {
        Some(index) => files.iter().find(|item| item.index == index),
        None if files.len() == 1 => files.first(),
        None => {
            return select_torrent_file(files, episode.number).ok_or(StreamingError::FileRequired);
        }
    }
    .ok_or(StreamingError::FileRequired)?;

    check_file_episode(&candidate.path.to_string_lossy(), episode)?;
    Ok(candidate)
}

// Explicit and single-file selection bypass the multi-file selector. Refuse an
// identified different episode before attributing progress to this one, but do
// not guess an episode from a movie title, year, checksum or resolution.
fn check_file_episode(path: &str, episode: &StreamingEpisode) -> Result<(), StreamingError> {
    if episode.media.format.eq_ignore_ascii_case("MOVIE") {
        return Ok(());
    }

    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let parsed = habari::parse(name);
    let mut numbers = parsed
        .episode_number
        .iter()
        .chain(&parsed.episode_number_alt)
        .filter_map(|value| value.parse::<u32>().ok())
        .peekable();

    if numbers.peek().is_some() && !numbers.any(|n| n == episode.number) {
        return Err(StreamingError::EpisodeMismatch);
    }
    Ok(())
}

pub(super) fn select_torrent_file(files: &[TorrentFile], episode: u32) -> Option<&TorrentFile> {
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
    account: akaru_types::DebridProvider,
    magnet: &str,
    episode: &StreamingEpisode,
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
        episode: episode.number,
    };
    let files = torrent
        .files
        .iter()
        .filter(|file| video_path(Path::new(&file.path)))
        .cloned()
        .collect::<Vec<_>>();
    let file = match files.as_slice() {
        [] => return Err(StreamingError::FilesMissing),
        [file] => {
            check_file_episode(&file.path, episode)?;
            file
        }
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

    let magnet = akaru_torrent::Magnet::parse(value).ok()?;
    let hash = magnet.as_id20()?;

    InfoHash::new(&hash.as_string()).ok()
}
