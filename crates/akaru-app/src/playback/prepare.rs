use std::{
    sync::{Arc, Weak, atomic::AtomicBool},
    time::Duration,
};

use akaru_downloads::{DownloadMediaKind, LocalCopy};
use akaru_servers::{
    Item, MediaKind, PlaybackRequest, PlaybackState, PlaybackUpdate, ServerFeature, ServerSession,
};
use akaru_types::IdLinks;
use tokio::sync::Mutex;

use super::{
    cues::{EpisodeLocation, aniskip_cues, merge_cues},
    model::{PlayOptions, PlaybackPart, PlaybackSource, PlaybackSubtitle, RequestHeader},
    reporting::Reporting,
    session::{LocalPlaybackTarget, PlaybackSession},
};
use crate::{
    EpisodeRef, MediaError, PlaybackIdentity, SeriesEpisode, ServerError, TitleKey,
    TitleShaderPreferences, TmdbKind,
    catalog_graph::cached_roots,
    context::{capability, media_time, scope_keys},
    little_data::smaller_version,
    media::{Media, MediaProfile},
    shader_preferences::server_title,
};

impl MediaProfile {
    pub(crate) async fn prepare_playback(
        self: &Arc<Self>,
        media: &Media,
        key: TitleKey,
        options: PlayOptions,
    ) -> Result<PlaybackSession, MediaError> {
        let profile_id = self.profile.profile().id.clone();

        if let Ok(Some(copy)) = media.downloads.local_copy(&profile_id, &key, None)
            && options
                .version
                .as_ref()
                .is_none_or(|ver| copy.metadata.media_source_id.as_deref() == Some(ver.as_str()))
        {
            let session_weak = copy
                .metadata
                .server_id
                .as_ref()
                .and_then(|server| self.session(server).ok())
                .map_or_else(Weak::new, |session| Arc::downgrade(&session));
            let tracking = media
                .tracking
                .activate(Some(self.profile.clone()))
                .and_then(|tracking| {
                    let identity = self
                        .saved_identity(media, &copy)
                        .unwrap_or_else(|| PlaybackIdentity::new(key.clone(), EpisodeRef::Movie));

                    tracking.playback(identity).ok()
                })
                .map(Arc::new);

            let shader_title = copy.canonical_title.clone().unwrap_or_else(|| key.clone());
            let shader_kind = if matches!(copy.metadata.media_kind, DownloadMediaKind::Movie) {
                TmdbKind::Movie
            } else {
                TmdbKind::Tv
            };

            let (primary, aliases) = scope_keys(
                &shader_title,
                shader_kind,
                &IdLinks::default(),
                &cached_roots(self),
                None,
            );

            let shader_preferences =
                TitleShaderPreferences::new(media.store(), profile_id.clone(), primary, aliases);

            return PlaybackSession::from_local_copy(
                &copy,
                key,
                options,
                Arc::downgrade(self),
                session_weak,
                LocalPlaybackTarget {
                    device: media.device().clone(),
                    downloads: media.downloads.clone(),
                    profile_id,
                    server_id: copy.metadata.server_id.clone(),
                    server_item_id: copy.metadata.server_item_id.clone(),
                },
                tracking,
            )
            .await
            .map(|session| session.with_shader_preferences(Some(shader_preferences)));
        }

        self.prepare_server_playback(media, key, options, None)
            .await
    }

    pub(crate) fn saved_identity(
        &self,
        media: &Media,
        copy: &LocalCopy,
    ) -> Option<PlaybackIdentity> {
        let index = media.tracking.index.read().clone();
        let items = self.items.read();
        let item = copy.metadata.server_item().and_then(|key| items.get(&key));
        let show = item.and_then(|item| {
            items.get(&TitleKey::Server {
                server: copy.metadata.server_id.clone()?,
                item: item.series.clone()?,
            })
        });

        PlaybackIdentity::for_saved_copy(copy, item, show, index.as_deref())
    }

    pub(crate) async fn prepare_server_playback(
        self: &Arc<Self>,
        media: &Media,
        key: TitleKey,
        options: PlayOptions,
        expected: Option<Arc<ServerSession>>,
    ) -> Result<PlaybackSession, MediaError> {
        if media.downloads.is_offline_mode() {
            return Err(MediaError::UnknownTitle(key));
        }

        self.restore(media).await?;

        let (session, id) = self.target(&key)?;

        if expected.as_ref().is_some_and(|s| !Arc::ptr_eq(s, &session)) {
            return Err(MediaError::ConnectionChanged);
        }

        let init = session
            .source
            .playback_init()
            .ok_or_else(|| capability(&session, "playback"))?;

        let mut item = self
            .playback_item(&session, &id, &key, options.start.is_none())
            .await?;
        let index = media.tracking.index.read().clone();
        let tracking = (item.kind != MediaKind::Track)
            .then(|| media.tracking.activate(Some(self.profile.clone())))
            .flatten();
        let resolver = media.tracking.server_anime.read().clone();

        let client = (item.kind == MediaKind::Episode && resolver.is_some())
            .then(|| tracking.as_ref()?.anilist().ok())
            .flatten()
            .filter(|client| {
                matches!(
                    client.auth_state(),
                    crate::AniListAuthState::SignedIn { .. }
                )
            });
        let show = self
            .playback_show(&session, &mut item, client.is_some())
            .await;
        let tracking = if let Some(tracking) = tracking {
            let identity = PlaybackIdentity::for_server(&item, show.as_ref(), index.as_deref());
            let target = match (&identity.anilist, resolver, client, show.as_ref()) {
                (None, Some(resolver), Some(client), Some(show)) => {
                    resolver.target(&tracking, &client, show, &item).await
                }
                _ => None,
            };
            tracking
                .playback_with_target(identity, target)
                .ok()
                .map(Arc::new)
        } else {
            None
        };
        let shader_preferences =
            server_title(&session.id, &item, show.as_ref()).map(|(title, links)| {
                let roots = if item.kind == MediaKind::Track {
                    Vec::new()
                } else {
                    cached_roots(self)
                };
                let kind = if item.kind == MediaKind::Movie {
                    TmdbKind::Movie
                } else {
                    TmdbKind::Tv
                };

                let (primary, aliases) = scope_keys(&title, kind, &links, &roots, index.as_deref());

                TitleShaderPreferences::new(
                    media.store(),
                    self.profile.profile().id.clone(),
                    primary,
                    aliases,
                )
            });
        let resume = tracking
            .as_ref()
            .and_then(|run| run.resume().ok())
            .and_then(|state| state.resume);
        let start = options
            .start
            .or_else(|| resume.map(|resume| resume.position))
            .map_or(item.progress, Duration::from);

        let start = item.duration.map_or(start, |duration| start.min(duration));
        let spares_data = options.version.is_none()
            && options.max_bitrate.is_none()
            && media.device().condition().prefers_small_streams();
        let mut request = PlaybackRequest {
            item: id.clone(),
            kind: item.kind,
            version: options.version,
            max_bitrate: options.max_bitrate,
            audio_stream: options.audio_stream,
            subtitle_stream: options.subtitle_stream,
            burn_subtitles: options.burn_subtitles,
            start,
        };

        let (playback, enrichment) =
            tokio::join!(init.initialize(&request), aniskip_cues(self, &item));
        let mut playback = playback?;

        let mut selected = playback
            .selected
            .clone()
            .ok_or(ServerError::NoPlayableStream)?;

        if spares_data && let Some(smaller) = smaller_version(&playback.versions, &selected) {
            request.version = Some(smaller.clone());

            if let Ok(found) = init.initialize(&request).await
                && found.selected.as_ref() == Some(&smaller)
            {
                playback = found;
                selected = smaller;
            }
        }

        let version = playback
            .versions
            .iter()
            .find(|version| version.id == selected)
            .ok_or(ServerError::MissingVersion)?;
        let initial_part = version
            .parts
            .iter()
            .rposition(|part| part.offset <= start)
            .unwrap_or_default();

        let first = version
            .parts
            .get(initial_part)
            .ok_or(ServerError::NoPlayableStream)?;
        let stream_offset = playback.stream_offset.unwrap_or(first.offset);

        let parts = version
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| -> Result<_, ServerError> {
                let timeline_offset = if index == initial_part {
                    stream_offset
                } else {
                    part.offset
                };

                Ok(PlaybackPart {
                    url: part.stream.to_string(),
                    headers: headers(&session, &part.stream, playback.play_session.as_deref())?,
                    duration: part.duration.map(media_time),
                    timeline_offset: media_time(timeline_offset),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let subtitles = version
            .subtitles
            .iter()
            .map(|subtitle| -> Result<_, ServerError> {
                let headers = subtitle
                    .external_url
                    .as_ref()
                    .map(|url| headers(&session, url, None))
                    .transpose()?
                    .unwrap_or_default();

                Ok(PlaybackSubtitle {
                    index: subtitle.index,
                    codec: subtitle.codec.clone(),
                    language: subtitle.language.clone(),
                    forced: subtitle.forced,
                    url: subtitle.external_url.as_ref().map(ToString::to_string),
                    headers,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let duration = item.duration.or_else(|| {
            let last = version.parts.last()?;

            Some(last.offset.saturating_add(last.duration?))
        });
        let cues = merge_cues(playback.markers, enrichment, duration);
        let episode_location = EpisodeLocation::from(&item);
        let episode = (item.kind == MediaKind::Episode).then(|| SeriesEpisode {
            series: item.series_title.clone(),
            season: item.season,
            number: item.episode,
        });
        let audio_artist = (item.kind == MediaKind::Track)
            .then_some(item.series_title)
            .flatten();

        let plex_threshold = if session.supports(ServerFeature::ServerDecidesWatched)
            && item.kind != MediaKind::Track
        {
            Some(self.plex_watch_threshold(&session.id, Some(&session)).await)
        } else {
            None
        };

        Ok(PlaybackSession {
            plex_threshold,
            source: PlaybackSource {
                title: item.title,
                parts,
                initial_part: initial_part.try_into().unwrap_or(u32::MAX),
                start_in_part: media_time(start.saturating_sub(stream_offset)),
                version: selected.clone(),
                available_versions: playback
                    .versions
                    .into_iter()
                    .map(|version| version.id)
                    .collect(),
                method: playback.method,
                subtitles,
                cues,
                audio_stream: options.audio_stream,
                subtitle_stream: options.subtitle_stream,
            },
            profile: Arc::downgrade(self),
            session: Arc::downgrade(&session),
            key,
            episode_location,
            episode,
            artwork: item.artwork,
            audio_artist,
            update: PlaybackUpdate {
                item: id,
                state: PlaybackState::Started,
                position: start,
                duration,
                play_session: playback.play_session,
                live_stream: playback.live_stream,
                version: Some(selected),
                method: playback.method,
                audio_stream: options.audio_stream,
                subtitle_stream: options.subtitle_stream,
            },
            reporting: Arc::new(Mutex::new(Reporting::new(media.device(), playback.method))),
            loading: AtomicBool::new(false),
            tracking,
            shader_preferences,
            local_target: None,
        })
    }

    pub(crate) async fn playback_show(
        &self,
        session: &ServerSession,
        item: &mut Item,
        need_tvdb: bool,
    ) -> Option<Item> {
        if item.kind != MediaKind::Episode {
            return None;
        }

        let series = if let Some(series) = item.series.as_ref().filter(|series| *series != &item.id)
        {
            series.clone()
        } else {
            let parent = item.parent.as_ref()?;
            let browse = session.source.browse()?;

            let parent = browse.item(parent).await.ok().flatten()?;

            match parent.kind {
                MediaKind::Series => {
                    item.series = Some(parent.id.clone());
                    self.items
                        .write()
                        .insert(parent.key.clone(), parent.clone());
                    return Some(parent);
                }
                MediaKind::Season => parent.series.or(parent.parent)?,
                _ => return None,
            }
        };

        if series == item.id {
            return None;
        }

        item.series = Some(series.clone());

        let key = TitleKey::Server {
            server: session.id.clone(),
            item: series.clone(),
        };
        let cached = self.items.read().get(&key).cloned();

        if cached
            .as_ref()
            .is_some_and(|show| !need_tvdb || show.ids.tvdb.is_some() || show.ids.anilist.is_some())
        {
            return cached;
        }

        let show = session
            .source
            .browse()?
            .item(&series)
            .await
            .ok()
            .flatten()
            .filter(|show| show.kind == MediaKind::Series)
            .or(cached)?;

        self.items.write().insert(key, show.clone());
        Some(show)
    }

    async fn playback_item(
        &self,
        session: &ServerSession,
        id: &crate::ServerItemId,
        key: &TitleKey,
        resume: bool,
    ) -> Result<Item, MediaError> {
        let cached = if resume {
            None
        } else {
            self.items.read().get(key).cloned()
        };

        let mut item = if let Some(cached) = cached {
            cached
        } else {
            let browse = session
                .source
                .browse()
                .ok_or_else(|| capability(session, "playback metadata"))?;

            browse
                .item(id)
                .await?
                .ok_or_else(|| MediaError::UnknownTitle(key.clone()))?
        };

        if !matches!(
            item.kind,
            MediaKind::Movie | MediaKind::Episode | MediaKind::Track
        ) {
            return Err(MediaError::NotPlayable);
        }

        if self.profile.server_resume_cleared(key) {
            item.progress = Duration::ZERO;
        }

        Ok(item)
    }
}

pub(super) fn headers(
    session: &ServerSession,
    url: &url::Url,
    play_session: Option<&str>,
) -> Result<Vec<RequestHeader>, ServerError> {
    Ok(session
        .source
        .playback_headers(url, play_session)?
        .into_iter()
        .map(|(name, value)| RequestHeader { name, value })
        .collect())
}
