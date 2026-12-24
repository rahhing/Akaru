#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_ext_seanime::{
    SeanimeProvider,
    types::{
        EpisodeDetails, OnlinestreamSearchOptions, OnlinestreamSearchResult, ProviderSettings,
    },
};
use futures_util::future::join_all;
use parking_lot::Mutex;
use url::Url;
use uuid::Uuid;

use crate::{
    AniListId, App, ProfileId, little_data,
    streaming::{
        StreamingEpisode, StreamingEpisodeMapping, StreamingError, StreamingProvider,
        StreamingSource, TitleStreamingSettings, provider_kind, providers, resolution, web_url,
    },
};

const EPISODE_TTL: Duration = Duration::from_secs(86_400);
const STREAM_TTL: Duration = Duration::from_secs(900);
const CACHE_SIZE: usize = 128;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlineQuery {
    pub provider: Option<String>,
    pub dub: Option<bool>,
}

#[derive(Clone)]
pub struct OnlineStream {
    pub provider: StreamingProvider,
    pub server: String,
    pub quality: String,
    pub dub: bool,
    pub hls: bool,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub subtitles: Vec<OnlineSubtitle>,
}

#[derive(Clone)]
pub struct OnlineSubtitle {
    pub url: Url,
    pub language: String,
    pub preferred: bool,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct EpisodeKey {
    profile: ProfileId,
    provider: Uuid,
    title: u32,
    dub: bool,
    series_override: Option<String>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct StreamKey {
    series: EpisodeKey,
    episode: u32,
}

impl StreamKey {
    fn for_episode(
        profile: ProfileId,
        title: u32,
        number: u32,
        provider: &StreamingProvider,
        dub: bool,
        settings: &TitleStreamingSettings,
    ) -> Option<Self> {
        let mapping = settings
            .mappings
            .iter()
            .find(|mapping| mapping.provider == provider.id && mapping.dub == dub);
        Some(Self {
            series: EpisodeKey {
                profile,
                provider: provider.revision,
                title,
                dub,
                series_override: mapping
                    .filter(|mapping| !mapping.series_id.is_empty())
                    .map(|mapping| mapping.series_id.clone()),
            },
            episode: mapped_episode(number, mapping)?,
        })
    }
}

type Entries<K, V> = Mutex<HashMap<K, (Instant, Arc<V>)>>;

#[derive(Default)]
pub(super) struct OnlineCache {
    episodes: Entries<EpisodeKey, Vec<EpisodeDetails>>,
    streams: Entries<StreamKey, Vec<OnlineStream>>,
}

impl App {
    /// A failed signed URL must not be handed back to the picker for another
    /// fifteen minutes. Preserve episode lists and unrelated streams.
    pub fn forget_online_streams(
        &self,
        title: AniListId,
        number: u32,
        provider: &StreamingProvider,
        dub: bool,
    ) {
        let Ok(profile) = self.streaming_profile() else {
            return;
        };
        if let Some(key) = StreamKey::for_episode(
            profile,
            title.get(),
            number,
            provider,
            dub,
            &self.title_streaming_settings(title),
        ) {
            self.streaming.online.streams.lock().remove(&key);
        }
    }

    pub async fn online_streams(
        &self,
        episode: &StreamingEpisode,
        query: OnlineQuery,
    ) -> Result<Vec<OnlineStream>, StreamingError> {
        self.ensure_streaming_online()?;

        let title = episode.title_id()?;
        let profile = self.streaming_profile()?;
        let settings = self.settings()?.streaming;

        let title_settings = settings.titles.get(&title).cloned().unwrap_or_default();
        let dub = query.dub.or(title_settings.dub).unwrap_or(settings.dub);
        let extensions = self.extensions()?;
        let mut available = providers(&extensions, StreamingSource::Online)?;

        if available.is_empty() {
            return Err(StreamingError::NoOnlineProviders);
        }

        if let Some(selected) = query.provider {
            available.retain(|provider| provider.id == selected);
        }
        if available.is_empty() {
            return Err(StreamingError::ProviderUnavailable);
        }

        let results = join_all(available.into_iter().map(|provider| {
            let extensions = extensions.clone();
            let key = StreamKey::for_episode(
                profile.clone(),
                title,
                episode.number,
                &provider,
                dub,
                &title_settings,
            );

            async move {
                let key = key.ok_or(StreamingError::EpisodeMissing)?;

                if let Some(streams) = cached(&self.streaming.online.streams, &key, STREAM_TTL) {
                    return Ok(streams);
                }

                let extension = extensions
                    .streaming_provider(
                        &provider.id,
                        provider_kind(StreamingSource::Online),
                        provider.revision,
                    )
                    .await?;

                self.streaming
                    .online
                    .resolve(&extension, provider, episode, key)
                    .await
            }
        }))
        .await;
        let mut streams = Vec::new();
        let mut error = None;

        for result in results {
            match result {
                Ok(found) => streams.extend(found.iter().cloned()),
                Err(failure) => {
                    error.get_or_insert(failure);
                }
            }
        }

        self.ensure_streaming_profile(&profile)?;

        if streams.is_empty() {
            return Err(error.unwrap_or(StreamingError::SourcesMissing));
        }

        let preferred = if title_settings.online_provider.is_empty() {
            &settings.online_provider
        } else {
            &title_settings.online_provider
        };

        let spares_data = title_settings.online_quality.is_empty()
            && self.device.condition().prefers_small_streams();

        streams.sort_by_key(|stream| {
            let height = resolution(&stream.quality);

            std::cmp::Reverse((
                stream.provider.id == *preferred,
                stream.server == title_settings.online_server,
                stream.quality == title_settings.online_quality,
                if spares_data {
                    little_data::rank(height)
                } else {
                    (0, i64::from(height))
                },
            ))
        });

        Ok(streams)
    }
}

impl OnlineCache {
    async fn resolve(
        &self,
        extension: &SeanimeProvider,
        provider: StreamingProvider,
        episode: &StreamingEpisode,
        key: StreamKey,
    ) -> Result<Arc<Vec<OnlineStream>>, StreamingError> {
        let ProviderSettings::OnlinestreamProvider(settings) = extension.settings().await? else {
            return Err(StreamingError::ProviderUnavailable);
        };

        if key.series.dub && !settings.supports_dub {
            return Err(StreamingError::SourcesMissing);
        }

        let episodes = if let Some(episodes) = cached(&self.episodes, &key.series, EPISODE_TTL) {
            episodes
        } else {
            let id = find_series(extension, episode, &key.series).await?;
            let found = extension.find_episodes(&id).await?;

            store(&self.episodes, key.series.clone(), found)
        };
        let found = episodes
            .iter()
            .find(|episode| episode.number == i64::from(key.episode))
            .ok_or(StreamingError::EpisodeMissing)?;
        let results = join_all(settings.episode_servers.iter().map(|server| {
            let provider = provider.clone();

            async move {
                let result = extension.find_episode_server(found, server).await?;
                let headers: Vec<_> = result
                    .headers
                    .into_iter()
                    .filter_map(|(name, value)| {
                        if name.eq_ignore_ascii_case("user-agent") {
                            return None;
                        }

                        let valid = !name.is_empty()
                            && name
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                            && !value.contains(['\r', '\n', '\0']);

                        valid.then_some((name, value))
                    })
                    .chain(std::iter::once((
                        "User-Agent".to_owned(),
                        akaru_net::akaru_user_agent(),
                    )))
                    .collect();

                let streams = result
                    .video_sources
                    .into_iter()
                    .filter_map(|video| {
                        Some(OnlineStream {
                            provider: provider.clone(),
                            server: server.clone(),
                            quality: if video.quality.is_empty() {
                                video.label
                            } else {
                                video.quality
                            },
                            dub: key.series.dub,
                            hls: video.source_type.eq_ignore_ascii_case("hls")
                                || video.source_type.eq_ignore_ascii_case("m3u8"),
                            url: web_url(&video.url)?,
                            headers: headers.clone(),
                            subtitles: video
                                .subtitles
                                .into_iter()
                                .filter_map(|subtitle| {
                                    Some(OnlineSubtitle {
                                        url: web_url(&subtitle.url)?,
                                        language: subtitle.language,
                                        preferred: subtitle.is_default,
                                    })
                                })
                                .collect(),
                        })
                    })
                    .collect::<Vec<_>>();

                Ok::<_, StreamingError>(streams)
            }
        }))
        .await;
        let mut streams = Vec::new();
        let mut error = None;

        for result in results {
            match result {
                Ok(found) => streams.extend(found),
                Err(failure) => {
                    error.get_or_insert(failure);
                }
            }
        }
        if streams.is_empty() {
            return Err(error.unwrap_or(StreamingError::SourcesMissing));
        }

        Ok(store(&self.streams, key, streams))
    }
}

async fn find_series(
    provider: &SeanimeProvider,
    episode: &StreamingEpisode,
    key: &EpisodeKey,
) -> Result<String, StreamingError> {
    if let Some(id) = &key.series_override {
        return Ok(id.clone());
    }

    let media = &episode.media;
    let mut titles = vec![media.romaji_title.as_str()];

    titles.extend(media.english_title.as_deref());
    titles.extend(media.synonyms.iter().map(String::as_str));
    titles.retain(|title| !title.trim().is_empty());
    titles.dedup();

    for title in &titles {
        let request = OnlinestreamSearchOptions {
            media: media.clone(),
            query: (*title).to_owned(),
            dub: key.dub,
            year: media.start_date.as_ref().map_or(0, |date| date.year),
        };
        let results = provider.search_streams(&request).await?;

        if let Some(found) = best_series(&results, &titles, key.dub) {
            return Ok(found.id.clone());
        }
    }

    Err(StreamingError::TitleMissing)
}

pub(super) fn best_series<'a>(
    results: &'a [OnlinestreamSearchResult],
    names: &[&str],
    dub: bool,
) -> Option<&'a OnlinestreamSearchResult> {
    let names = names
        .iter()
        .map(|name| normalized(name))
        .collect::<Vec<_>>();
    let language = if dub { "dub" } else { "sub" };

    results
        .iter()
        .filter(|entry| !entry.id.is_empty())
        .filter_map(|entry| {
            let name = normalized(&entry.title);
            let tracks = entry.sub_or_dub.to_ascii_lowercase();

            if !tracks.is_empty() && tracks != language && tracks != "both" {
                return None;
            }

            let index = names
                .iter()
                .position(|title| !title.is_empty() && *title == name)?;

            Some(((index, tracks != language), entry))
        })
        .min_by_key(|(score, _)| *score)
        .map(|(_, entry)| entry)
}

pub(super) fn mapped_episode(
    number: u32,
    mapping: Option<&StreamingEpisodeMapping>,
) -> Option<u32> {
    number
        .checked_add_signed(mapping.map_or(0, |mapping| mapping.episode_offset))
        .filter(|number| *number > 0)
}

fn cached<K: Eq + std::hash::Hash, V>(
    cache: &Entries<K, V>,
    key: &K,
    ttl: Duration,
) -> Option<Arc<V>> {
    let entries = cache.lock();
    let (created, value) = entries.get(key)?;

    (created.elapsed() < ttl).then(|| value.clone())
}

fn store<K: Eq + std::hash::Hash + Clone, V>(cache: &Entries<K, V>, key: K, value: V) -> Arc<V> {
    let value = Arc::new(value);
    let mut entries = cache.lock();

    if entries.len() >= CACHE_SIZE
        && let Some(oldest) = entries
            .iter()
            .min_by_key(|(_, (stamp, _))| *stamp)
            .map(|(key, _)| key.clone())
    {
        entries.remove(&oldest);
    }

    entries.insert(key, (Instant::now(), value.clone()));

    value
}

fn normalized(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
