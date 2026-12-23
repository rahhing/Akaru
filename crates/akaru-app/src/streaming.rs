pub(crate) mod clients;
mod online;
mod torrents;

use std::{collections::HashMap, fmt, sync::Arc};

pub use akaru_core::settings::{
    StreamingEpisodeMapping, StreamingSettings, StreamingSource, TitleStreamingMap,
    TitleStreamingSettings, TorrentClient, TorrentClientEndpoint,
};
pub use akaru_debrid::TorBoxLink;
use akaru_debrid::{AccountStatus, DebridError, DebridProvider, LinkPoll, ProviderKind};
pub use akaru_ext_seanime::types::Media as AnimeMedia;
use akaru_ext_seanime::{ExtensionKind, ProviderError, types::FuzzyDate};
use akaru_library::CandidateFormat;
use akaru_net::{ClientProfile, ScopedClient};
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use akaru_torrent::SessionOptions;
pub use akaru_torrent::{PreparedTorrent, TorrentError, TorrentFile, TorrentSession};
use parking_lot::Mutex;
use tokio::sync::OnceCell;
use url::Url;
use uuid::Uuid;

pub use self::{
    online::{OnlineQuery, OnlineStream, OnlineSubtitle},
    torrents::{
        BatchFilter, DebridStream, TorrentQuery, TorrentRelease, TorrentSearch, TorrentSort,
    },
};
use crate::{
    AniListId, App, CatalogError, DownloadError, EpisodeCard, EpisodeRef, ProfileError, ProfileId,
    SecretError, TitleKey,
    extensions::{ExtensionError, ExtensionsProfile},
};

#[derive(Debug, thiserror::Error)]
pub enum StreamingError {
    #[error(transparent)]
    Extensions(#[from] ExtensionError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Preferences(#[from] crate::ProfilePreferenceError),
    #[error("a release provider took too long to respond")]
    ProviderTimeout,
    #[error("the extension could not resolve this stream")]
    Provider(#[from] ProviderError),
    #[error("install and enable an online streaming provider in Extensions")]
    NoOnlineProviders,
    #[error("install and enable a torrent provider in Extensions")]
    NoTorrentProviders,
    #[error("the selected provider is no longer available")]
    ProviderUnavailable,
    #[error("the provider has no matching title")]
    TitleMissing,
    #[error("the provider has no matching episode")]
    EpisodeMissing,
    #[error("this release is for a different episode; select that episode first")]
    EpisodeMismatch,
    #[error("the provider returned no playable streams")]
    SourcesMissing,
    #[error("no matching torrent releases were found")]
    TorrentsMissing,
    #[error("torrent provider returned an unsupported magnet link")]
    Magnet,
    #[error("select qBittorrent or Transmission in Streaming settings to send a standalone magnet")]
    MagnetRequiresExternalClient,
    #[error("choose the file for this episode")]
    FileRequired,
    #[error("no video files were found in this torrent")]
    FilesMissing,
    #[error("streaming is unavailable in offline mode")]
    Offline,
    #[error("the active profile changed")]
    ProfileChanged,
    #[error("this episode has no AniList mapping")]
    NoAnimeMapping,
    #[error("connect a debrid account in Streaming settings")]
    NoDebridAccount,
    #[error("enter an API key")]
    EmptyDebridKey,
    #[error("the account requires an active debrid subscription")]
    DebridSubscription,
    #[error("the TorBox link code expired; start linking again")]
    LinkExpired,
    #[error("the debrid credential could not be accessed")]
    Secret(#[from] SecretError),
    #[error("the streaming network client could not be started")]
    Network(#[source] akaru_net::FetchError),
    #[error(transparent)]
    Debrid(#[from] DebridError),
    #[error(transparent)]
    Torrent(#[from] TorrentError),
    #[error("timed out while loading torrent metadata")]
    TorrentMetadataTimeout(#[source] tokio::time::error::Elapsed),
    #[error("enter an HTTP or HTTPS torrent client URL without credentials, query, or fragment")]
    TorrentClientUrl,
    #[error("configure the selected torrent client in Streaming settings")]
    TorrentClientMissing,
    #[error("the torrent client rejected the credentials")]
    TorrentClientAuthentication,
    #[error("the torrent client returned HTTP {0}")]
    TorrentClientHttp(u16),
    #[error("the torrent client rejected the torrent")]
    TorrentClientSubmission,
    #[error("the torrent client response could not be decoded")]
    TorrentClientResponse(#[source] serde_json::Error),
    #[error("Transmission did not supply a session ID")]
    TransmissionSession,
    #[error("the torrent cache directory could not be created")]
    CacheDirectory(#[source] std::io::Error),
    #[error(transparent)]
    Download(#[from] DownloadError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamingProvider {
    pub id: String,
    pub name: String,
    pub(crate) revision: Uuid,
}

#[derive(Clone, Debug)]
pub struct StreamingEpisode {
    pub media: AnimeMedia,
    pub number: u32,
}

impl StreamingEpisode {
    pub fn from_catalog(series: &str, episode: &EpisodeCard) -> Result<Self, StreamingError> {
        let TitleKey::AniList(id) = episode.title_key else {
            return Err(StreamingError::NoAnimeMapping);
        };
        let number = match episode.reference {
            EpisodeRef::Main { number } => number,
            EpisodeRef::Movie => 1,
            _ => return Err(StreamingError::NoAnimeMapping),
        };

        Ok(Self {
            media: AnimeMedia {
                id: i64::from(id.get()),
                romaji_title: series.to_owned(),
                format: if episode.reference == EpisodeRef::Movie {
                    "MOVIE".to_owned()
                } else {
                    String::new()
                },
                ..AnimeMedia::default()
            },
            number,
        })
    }

    fn title_id(&self) -> Result<u32, StreamingError> {
        u32::try_from(self.media.id)
            .ok()
            .filter(|id| *id != 0)
            .ok_or(StreamingError::NoAnimeMapping)
    }
}

#[derive(Clone)]
pub enum StreamSelection {
    Default,
    Online(OnlineStream),
    Torrent {
        release: TorrentRelease,
        file: Option<usize>,
    },
    Debrid {
        release: TorrentRelease,
        allow_uncached: bool,
    },
    Automatic(StreamingSource),
}

impl fmt::Debug for StreamSelection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => formatter.write_str("Default"),
            Self::Online(_) => formatter.write_str("Online"),
            Self::Torrent { .. } => formatter.write_str("Torrent"),
            Self::Debrid { .. } => formatter.write_str("Debrid"),
            Self::Automatic(source) => formatter.debug_tuple("Automatic").field(source).finish(),
        }
    }
}

pub enum ResolvedStream {
    Online(OnlineStream),
    Torrent {
        session: Arc<TorrentSession>,
        prepared: PreparedTorrent,
    },
    Debrid(DebridStream),
}

pub(crate) struct StreamingState {
    pub(crate) secrets: Arc<dyn SecretStore>,
    online: online::OnlineCache,
    torrent_results: Mutex<torrents::SearchCache>,
    torrent_preferences: tokio::sync::Mutex<()>,
    torrent_session: OnceCell<Arc<TorrentSession>>,
    debrid: Mutex<HashMap<(ProfileId, ProviderKind), Arc<dyn DebridProvider>>>,
}

impl StreamingState {
    pub(crate) fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            online: online::OnlineCache::default(),
            torrent_results: Mutex::default(),
            torrent_preferences: tokio::sync::Mutex::default(),
            torrent_session: OnceCell::new(),
            debrid: Mutex::default(),
        }
    }
    pub(crate) async fn stop(&self) {
        if let Some(session) = self.torrent_session.get() {
            session.stop().await;
        }
    }
}

impl App {
    pub async fn anime_streaming_episode(
        &self,
        id: AniListId,
        number: u32,
    ) -> Result<StreamingEpisode, StreamingError> {
        let title = self.catalog_title(TitleKey::AniList(id)).await?;
        let reference = if title.title.card.kind == crate::TitleKind::Movie && number == 1 {
            EpisodeRef::Movie
        } else {
            EpisodeRef::Main { number }
        };
        let episodes = title.title.episodes.snapshot();

        let episode = episodes
            .iter()
            .find(|episode| episode.reference == reference)
            .ok_or(StreamingError::EpisodeMissing)?;

        self.streaming_episode(&title.title.card.title, episode)
    }

    pub fn streaming_episode(
        &self,
        series: &str,
        episode: &EpisodeCard,
    ) -> Result<StreamingEpisode, StreamingError> {
        let mut request = StreamingEpisode::from_catalog(series, episode)?;
        let links = self.catalog_links(&episode.title_key);
        let candidate = self
            .local
            .candidates
            .read()
            .get(&episode.title_key)
            .cloned();

        request.media.id_mal = links.mal.map(|id| i64::from(id.get()));

        if let Some(candidate) = candidate {
            request.media.start_date = candidate.year.map(|year| FuzzyDate {
                year: i64::from(year),
                ..FuzzyDate::default()
            });
            request.media.episode_count = candidate.episode_count.map_or(0, i64::from);
            request.media.synonyms = candidate.aliases;
            request.media.format = match candidate.format {
                CandidateFormat::Tv => "TV",
                CandidateFormat::Ona => "ONA",
                CandidateFormat::Ova => "OVA",
                CandidateFormat::Special => "SPECIAL",
                CandidateFormat::Movie => "MOVIE",
                CandidateFormat::Music => "MUSIC",
                CandidateFormat::Unknown => &request.media.format,
            }
            .to_owned();
        }

        if let Some(mut metadata) = self.cached_anime(&episode.title_key) {
            request.media.absolute_season_offset = i64::from(metadata.offset);
            request.media.episode_count = i64::from(metadata.episode_count);
            request.media.english_title = metadata.titles.remove("en");
            if let Some(romaji) = metadata
                .titles
                .remove("romaji")
                .or_else(|| metadata.titles.remove("ja-Latn"))
            {
                request.media.romaji_title = romaji;
            }
            request.media.synonyms.extend(metadata.titles.into_values());
        }

        Ok(request)
    }

    pub fn streaming_providers(
        &self,
        source: StreamingSource,
    ) -> Result<Vec<StreamingProvider>, StreamingError> {
        providers(&self.extensions()?, source)
    }

    pub fn title_streaming_settings(&self, id: AniListId) -> TitleStreamingSettings {
        self.settings()
            .ok()
            .and_then(|settings| settings.streaming.titles.get(&id.get()).cloned())
            .unwrap_or_default()
    }

    pub async fn update_title_streaming(
        &self,
        id: AniListId,
        update: impl FnOnce(&mut TitleStreamingSettings) + Send + 'static,
    ) -> Result<(), StreamingError> {
        let profile = self.streaming_profile()?;

        self.scope
            .update_settings(profile, move |mut settings| {
                update(settings.streaming.titles.entry(id.get()).or_default());

                settings
            })
            .await?;

        Ok(())
    }

    pub async fn update_streaming(
        &self,
        update: impl FnOnce(&mut StreamingSettings) + Send + 'static,
    ) -> Result<(), StreamingError> {
        let profile = self.streaming_profile()?;

        self.scope
            .update_settings(profile, move |mut settings| {
                update(&mut settings.streaming);

                settings
            })
            .await?;

        Ok(())
    }

    pub fn has_debrid_key(&self, provider: akaru_types::DebridProvider) -> bool {
        self.streaming_profile()
            .and_then(|profile| debrid_secret(&profile, provider))
            .ok()
            .and_then(|id| self.streaming.secrets.get(&id).ok().flatten())
            .is_some()
    }

    pub async fn connect_debrid(
        &self,
        provider: akaru_types::DebridProvider,
        key: SecretValue,
    ) -> Result<AccountStatus, StreamingError> {
        self.ensure_streaming_online()?;

        if key.expose().iter().all(u8::is_ascii_whitespace) {
            return Err(StreamingError::EmptyDebridKey);
        }

        let profile = self.streaming_profile()?;
        let id = debrid_secret(&profile, provider)?;
        let temporary = Arc::new(MemorySecretStore::default());

        temporary.set(&id, &key)?;

        let client =
            ScopedClient::new(ClientProfile::default()).map_err(StreamingError::Network)?;
        let service = akaru_debrid::connect(debrid_kind(provider), client, temporary, id.clone());
        let status = service.account_status().await?;

        if !status.premium {
            return Err(StreamingError::DebridSubscription);
        }

        self.ensure_streaming_profile(&profile)?;
        self.streaming.secrets.set(&id, &key)?;
        self.scope
            .update_settings(profile, move |mut settings| {
                settings.streaming.debrid = Some(provider);

                settings
            })
            .await?;

        Ok(status)
    }

    pub async fn start_torbox_link(&self) -> Result<TorBoxLink, StreamingError> {
        self.ensure_streaming_online()?;

        let client =
            ScopedClient::new(ClientProfile::default()).map_err(StreamingError::Network)?;
        let base = Url::parse(akaru_debrid::TORBOX_API).expect("TorBox API URL");

        Ok(akaru_debrid::start_torbox_link(&client, &base, "Akaru").await?)
    }

    pub async fn finish_torbox_link(
        &self,
        link: TorBoxLink,
    ) -> Result<AccountStatus, StreamingError> {
        let client =
            ScopedClient::new(ClientProfile::default()).map_err(StreamingError::Network)?;
        let base = Url::parse(akaru_debrid::TORBOX_API).expect("TorBox API URL");
        let deadline = tokio::time::Instant::now() + link.expires_in;
        let mut wait = link.interval;

        loop {
            if tokio::time::Instant::now() + wait >= deadline {
                return Err(StreamingError::LinkExpired);
            }

            tokio::time::sleep(wait).await;
            wait = link.interval;

            match akaru_debrid::poll_torbox_link(&client, &base, &link).await {
                Ok(LinkPoll::Pending) => {}
                Ok(LinkPoll::Linked(token)) => {
                    return self
                        .connect_debrid(akaru_types::DebridProvider::TorBox, token)
                        .await;
                }
                Ok(LinkPoll::Expired) => return Err(StreamingError::LinkExpired),
                Err(DebridError::RateLimited { retry_after, .. }) => {
                    wait = retry_after.unwrap_or(link.interval) * 2;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub async fn disconnect_debrid(
        &self,
        provider: akaru_types::DebridProvider,
    ) -> Result<(), StreamingError> {
        let profile = self.streaming_profile()?;
        let id = debrid_secret(&profile, provider)?;

        self.streaming.secrets.delete(&id)?;
        self.streaming
            .debrid
            .lock()
            .remove(&(profile.clone(), debrid_kind(provider)));
        self.scope
            .update_settings(profile, move |mut settings| {
                if settings.streaming.debrid == Some(provider) {
                    settings.streaming.debrid = None;
                }

                settings
            })
            .await?;

        Ok(())
    }

    pub async fn resolve_stream(
        &self,
        episode: &StreamingEpisode,
        selection: StreamSelection,
    ) -> Result<ResolvedStream, StreamingError> {
        self.ensure_streaming_online()?;

        let profile = self.streaming_profile()?;
        let resolved = match selection {
            StreamSelection::Default => self.resolve_default_stream(episode).await?,
            StreamSelection::Online(stream) => {
                let extensions = self.extensions()?;
                let available = providers(&extensions, StreamingSource::Online)?;

                if !available.contains(&stream.provider) {
                    return Err(StreamingError::ProviderUnavailable);
                }

                ResolvedStream::Online(stream)
            }
            StreamSelection::Torrent { release, file } => {
                self.play_torrent(episode, &release, file).await?
            }
            StreamSelection::Debrid {
                release,
                allow_uncached,
            } => {
                let stream = self
                    .resolve_debrid(episode, &release, allow_uncached)
                    .await?;

                ResolvedStream::Debrid(stream)
            }
            StreamSelection::Automatic(StreamingSource::Online) => {
                let streams = self.online_streams(episode, OnlineQuery::default()).await?;
                let stream = streams
                    .into_iter()
                    .next()
                    .ok_or(StreamingError::SourcesMissing)?;

                ResolvedStream::Online(stream)
            }
            StreamSelection::Automatic(StreamingSource::Torrent) => {
                let releases = self.automatic_torrent_releases(episode, false).await?;
                let release = releases
                    .into_iter()
                    .next()
                    .ok_or(StreamingError::TorrentsMissing)?;

                self.play_torrent(episode, &release, None).await?
            }
            StreamSelection::Automatic(StreamingSource::Debrid) => {
                ResolvedStream::Debrid(self.cached_debrid(episode).await?)
            }
        };

        self.ensure_streaming_profile(&profile)?;

        Ok(resolved)
    }

    async fn resolve_default_stream(
        &self,
        episode: &StreamingEpisode,
    ) -> Result<ResolvedStream, StreamingError> {
        let settings = self.settings()?.streaming;

        if settings.debrid.is_some()
            && let Ok(stream) = self.cached_debrid(episode).await
        {
            return Ok(ResolvedStream::Debrid(stream));
        }

        if !settings.manual_torrent_selection
            && let Ok(releases) = self.automatic_torrent_releases(episode, false).await
            && let Some(release) = releases.first()
            && let Ok(stream) = self.play_torrent(episode, release, None).await
        {
            return Ok(stream);
        }

        self.online_streams(episode, OnlineQuery::default())
            .await?
            .into_iter()
            .next()
            .map(ResolvedStream::Online)
            .ok_or(StreamingError::SourcesMissing)
    }

    pub async fn warm_stream(&self, episode: &StreamingEpisode, source: StreamingSource) {
        match source {
            StreamingSource::Online => {
                let _ = self.online_streams(episode, OnlineQuery::default()).await;
            }
            StreamingSource::Torrent | StreamingSource::Debrid => {
                let _ = self
                    .automatic_torrent_releases(episode, source == StreamingSource::Debrid)
                    .await;
            }
        }
    }

    fn streaming_profile(&self) -> Result<ProfileId, StreamingError> {
        self.active_profile()
            .map(|profile| profile.id)
            .ok_or(ProfileError::NoActiveProfile.into())
    }

    fn ensure_streaming_profile(&self, expected: &ProfileId) -> Result<(), StreamingError> {
        if self.streaming_profile()? != *expected {
            return Err(StreamingError::ProfileChanged);
        }

        self.ensure_streaming_online()
    }

    fn ensure_streaming_online(&self) -> Result<(), StreamingError> {
        if self.is_offline_mode() {
            Err(StreamingError::Offline)
        } else {
            Ok(())
        }
    }

    pub(crate) async fn torrent_session(&self) -> Result<Arc<TorrentSession>, StreamingError> {
        let root = self.downloads.root().join(".stream-cache");

        self.streaming
            .torrent_session
            .get_or_try_init(|| async move {
                tokio::fs::create_dir_all(&root)
                    .await
                    .map_err(StreamingError::CacheDirectory)?;

                Ok(Arc::new(
                    TorrentSession::start(root, SessionOptions::default()).await?,
                ))
            })
            .await
            .cloned()
    }
}

fn provider_kind(source: StreamingSource) -> ExtensionKind {
    match source {
        StreamingSource::Online => ExtensionKind::OnlinestreamProvider,
        StreamingSource::Torrent | StreamingSource::Debrid => ExtensionKind::AnimeTorrentProvider,
    }
}

fn providers(
    extensions: &ExtensionsProfile,
    source: StreamingSource,
) -> Result<Vec<StreamingProvider>, StreamingError> {
    Ok(extensions
        .streaming_providers(provider_kind(source))?
        .into_iter()
        .map(|(id, name, revision)| StreamingProvider { id, name, revision })
        .collect())
}

fn web_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;

    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

pub(crate) fn debrid_kind(provider: akaru_types::DebridProvider) -> ProviderKind {
    match provider {
        akaru_types::DebridProvider::TorBox => ProviderKind::TorBox,
        akaru_types::DebridProvider::RealDebrid => ProviderKind::RealDebrid,
        akaru_types::DebridProvider::AllDebrid => ProviderKind::AllDebrid,
        akaru_types::DebridProvider::Premiumize => ProviderKind::Premiumize,
    }
}

fn debrid_slug(provider: akaru_types::DebridProvider) -> &'static str {
    match provider {
        akaru_types::DebridProvider::TorBox => "torbox",
        akaru_types::DebridProvider::RealDebrid => "real-debrid",
        akaru_types::DebridProvider::AllDebrid => "all-debrid",
        akaru_types::DebridProvider::Premiumize => "premiumize",
    }
}

pub(crate) fn debrid_secret(
    profile: &ProfileId,
    provider: akaru_types::DebridProvider,
) -> Result<SecretId, StreamingError> {
    Ok(SecretId::new(format!(
        "streaming/{}/{}",
        profile.as_str(),
        debrid_slug(provider)
    ))?)
}

pub(crate) fn video_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "avi"
                    | "m2ts"
                    | "m4v"
                    | "mkv"
                    | "mov"
                    | "mp4"
                    | "mpeg"
                    | "mpg"
                    | "ts"
                    | "webm"
                    | "wmv"
            )
        })
        && path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| {
                !stem
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|part| part.eq_ignore_ascii_case("sample"))
            })
}

fn resolution(value: &str) -> u32 {
    let value = value.trim().to_ascii_lowercase();

    match value.as_str() {
        "4k" | "uhd" => 2160,
        "fhd" => 1080,
        "hd" => 720,
        _ => value
            .strip_suffix('p')
            .unwrap_or(&value)
            .parse()
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use akaru_types::DebridProvider;

    use super::debrid_secret;
    use crate::ProfileId;

    #[test]
    fn every_debrid_key_keeps_its_secret_name() {
        let profile = ProfileId::new("profile-1");
        let names = [
            DebridProvider::TorBox,
            DebridProvider::RealDebrid,
            DebridProvider::AllDebrid,
            DebridProvider::Premiumize,
        ]
        .map(|provider| {
            debrid_secret(&profile, provider)
                .unwrap()
                .as_str()
                .to_owned()
        });

        assert_eq!(
            names,
            [
                "streaming/profile-1/torbox",
                "streaming/profile-1/real-debrid",
                "streaming/profile-1/all-debrid",
                "streaming/profile-1/premiumize",
            ]
        );
    }
}
