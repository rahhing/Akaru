use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, DownloadItemMetadata, DownloadMediaKind,
    EnqueueOutcome, EnqueueRequest, HttpFilePayload, HttpPartPayload, HttpSource, Payload,
    SourceAuth, SourceKind, download_tag, episode_relative_path, extension_from_url,
    media_folder_attachment_path, movie_relative_path, normalize_extension, part_relative_path,
    sidecar_relative_path,
};
use akaru_servers::{Item, MediaKind, PageRequest, PlaybackRequest, ServerFeature, ServerSession};
use akaru_types::{ServerId, ServerItemId, TitleKey, VersionId};
use serde::Serialize;

use super::model::DownloadError;
use crate::{
    App, Availability, EpisodeCard, PlaybackIdentity, ServerSeason,
    media::{Media, MediaProfile},
};

#[derive(Serialize)]
struct SavedChapterMarker {
    kind: String,
    start_ms: u64,
    end_ms: u64,
}

impl App {
    pub async fn download_episode(
        &self,
        episode: &EpisodeCard,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let (server, item, version) = episode
            .availability
            .iter()
            .find_map(|source| match source {
                Availability::ServerItem {
                    server,
                    item,
                    version,
                } => Some((server, item, version.as_ref())),
                _ => None,
            })
            .ok_or(DownloadError::NotDownloadable)?;
        let (media, media_profile) = self.media_profile()?;

        if let Some(known) = known_download(&media, &media_profile, server, item)? {
            return Ok(known);
        }

        media_profile.restore(&media).await?;

        let session = media_profile.session(server)?;

        ServerDownloads {
            media: &media,
            media_profile: &media_profile,
            session: &session,
        }
        .enqueue_item(item, version)
        .await
    }

    pub async fn download_season(
        &self,
        season: &ServerSeason,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        self.download_episodes(season.episodes.snapshot()).await
    }

    pub async fn download_title(
        &self,
        key: TitleKey,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        if let TitleKey::Server { server, item } = &key {
            let (media, media_profile) = self.media_profile()?;

            if let Some(known) = known_download(&media, &media_profile, server, item)? {
                return Ok(vec![known]);
            }

            media_profile.restore(&media).await?;

            let session = media_profile.session(server)?;

            return ServerDownloads {
                media: &media,
                media_profile: &media_profile,
                session: &session,
            }
            .enqueue_tree(item)
            .await;
        }

        let view = self.title(&key).ok_or(DownloadError::NotDownloadable)?;

        self.download_episodes(view.episodes.snapshot()).await
    }

    async fn download_episodes(
        &self,
        episodes: impl IntoIterator<Item = EpisodeCard>,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let mut queued = Queued::default();

        for episode in episodes {
            queued.add(self.download_episode(&episode).await);
        }

        queued.outcomes()
    }
}

pub(super) fn download_key(server: &ServerId, item: &ServerItemId) -> String {
    format!("{server}:{item}")
}

fn known_download(
    media: &Media,
    media_profile: &MediaProfile,
    server: &ServerId,
    item: &ServerItemId,
) -> Result<Option<EnqueueOutcome>, DownloadError> {
    let known = media.downloads.get_for_profile(
        &media_profile.profile.profile().id,
        &download_key(server, item),
    )?;

    Ok(known.map(|job| EnqueueOutcome::Deduplicated {
        existing: Box::new(job),
        added_owner: false,
    }))
}

#[derive(Default)]
struct Queued {
    outcomes: Vec<EnqueueOutcome>,
    problem: Option<DownloadError>,
}

impl Queued {
    fn add(&mut self, result: Result<EnqueueOutcome, DownloadError>) {
        match result {
            Ok(outcome) => self.outcomes.push(outcome),
            Err(error) if self.has_no_better_reason() => self.problem = Some(error),
            Err(_) => (),
        }
    }

    fn has_no_better_reason(&self) -> bool {
        matches!(self.problem, None | Some(DownloadError::NotDownloadable))
    }

    fn outcomes(self) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        if self.outcomes.is_empty() {
            return Err(self.problem.unwrap_or(DownloadError::NotDownloadable));
        }

        Ok(self.outcomes)
    }
}

pub(super) struct ServerDownloads<'a> {
    pub media: &'a Media,
    pub media_profile: &'a MediaProfile,
    pub session: &'a ServerSession,
}

impl ServerDownloads<'_> {
    async fn enqueue_tree(
        &self,
        root: &ServerItemId,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let browse = self
            .session
            .source
            .browse()
            .ok_or(DownloadError::NotDownloadable)?;
        let root = browse
            .item(root)
            .await?
            .ok_or(DownloadError::NotDownloadable)?;

        match root.kind {
            MediaKind::Movie | MediaKind::Episode => {
                let request = self.prepare(root, None, true).await?;

                Ok(vec![self.media.downloads.enqueue(request)?])
            }
            MediaKind::Season | MediaKind::Series => {
                let episodes = collect_children_episodes(browse, &root.id, root.kind).await?;
                let mut queued = Queued::default();

                for episode in episodes {
                    queued.add(self.enqueue_new(&episode.id).await);
                }

                queued.outcomes()
            }
            _ => Err(DownloadError::NotDownloadable),
        }
    }

    async fn enqueue_new(&self, item: &ServerItemId) -> Result<EnqueueOutcome, DownloadError> {
        match known_download(self.media, self.media_profile, &self.session.id, item)? {
            Some(known) => Ok(known),
            None => self.enqueue_item(item, None).await,
        }
    }

    pub async fn enqueue_item(
        &self,
        item: &ServerItemId,
        version: Option<&VersionId>,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let item = self
            .session
            .source
            .browse()
            .ok_or(DownloadError::NotDownloadable)?
            .item(item)
            .await?
            .ok_or(DownloadError::NotDownloadable)?;
        let request = self.prepare(item, version, true).await?;

        Ok(self.media.downloads.enqueue(request)?)
    }

    fn pictures(&self, item: &Item, show: Option<&Item>, video: &str) -> Vec<Attachment> {
        let is_episode = item.kind == MediaKind::Episode;
        let title = if is_episode { show } else { Some(item) };
        let poster = title.and_then(|title| title.artwork.poster.as_deref());
        let backdrop = title.and_then(|title| title.artwork.backdrop.as_deref());
        let still = item.artwork.poster.as_deref().filter(|_| is_episode);
        let beside = if is_episode {
            video.rsplit_once('/').map_or(video, |(season, _)| season)
        } else {
            video
        };

        [
            (
                AttachmentKind::Poster,
                poster,
                media_folder_attachment_path(beside, "poster", "jpg"),
            ),
            (
                AttachmentKind::Backdrop,
                backdrop,
                media_folder_attachment_path(beside, "backdrop", "jpg"),
            ),
            (
                AttachmentKind::Thumb,
                still,
                sidecar_relative_path(video, "thumb", "jpg"),
            ),
        ]
        .into_iter()
        .filter_map(|(kind, path, relative_path)| {
            let url = self.session.source.artwork_url(path?).ok()?;

            Some(Attachment {
                kind,
                relative_path,
                source: AttachmentSource::Http(HttpSource {
                    auth: SourceAuth::Server(self.session.id.clone()),
                    url: url.into(),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                }),
            })
        })
        .collect()
    }

    pub async fn prepare(
        &self,
        mut item: Item,
        version: Option<&VersionId>,
        include_extras: bool,
    ) -> Result<EnqueueRequest, DownloadError> {
        let Self {
            media_profile,
            session,
            ..
        } = *self;
        let resolver = session
            .source
            .download_resolve()
            .ok_or(DownloadError::NotDownloadable)?;

        let parts = resolver.resolve(&item.id, version).await?;

        if parts.is_empty() {
            return Err(DownloadError::NoDownloadableParts);
        }

        let show = media_profile.playback_show(session, &mut item, false).await;
        let index = self.media.tracking.index.read().clone();

        let identity = PlaybackIdentity::for_server(&item, show.as_ref(), index.as_deref());
        let global_key = download_key(&session.id, &item.id);
        let tag = download_tag(&global_key);
        let server_name = media_profile
            .summaries()
            .into_iter()
            .find(|summary| summary.id == session.id)
            .map(|summary| summary.name)
            .unwrap_or_else(|| session.id.to_string());
        let backend = session.source.profile().backend;

        if session.supports(ServerFeature::ServerDecidesWatched) {
            media_profile
                .plex_watch_threshold(&session.id, Some(session))
                .await;
        }

        let first_ext = extension_from_url(parts[0].stream.as_ref(), "mkv");

        let primary_rel = match item.kind {
            MediaKind::Movie => movie_relative_path(None, &item.title, item.year, &tag, &first_ext),
            _ => episode_relative_path(
                None,
                item.series_title.as_deref().unwrap_or(&item.title),
                item.season,
                item.episode,
                &tag,
                &first_ext,
            ),
        };
        let mut part_payloads = Vec::with_capacity(parts.len());

        for (idx, part) in parts.iter().enumerate() {
            let ext = extension_from_url(part.stream.as_ref(), &first_ext);
            let relative_path = if idx == 0 {
                primary_rel.clone()
            } else {
                part_relative_path(&primary_rel, idx, &tag, &ext)
            };

            part_payloads.push(HttpPartPayload {
                source: HttpSource {
                    auth: SourceAuth::Server(session.id.clone()),
                    url: part.stream.to_string(),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                relative_path,
                duration_ms: part
                    .duration
                    .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
                offset_ms: u64::try_from(part.offset.as_millis()).unwrap_or(u64::MAX),
            });
        }

        let mut additional_parts = part_payloads.split_off(1);
        let primary = part_payloads.remove(0);
        let mut attachments = Vec::new();
        let mut quality_label = None;

        if include_extras
            && let Some(init) = session.source.playback_init()
            && let Ok(playback) = init
                .initialize(&PlaybackRequest {
                    item: item.id.clone(),
                    version: version.cloned(),
                    ..PlaybackRequest::new(item.id.clone())
                })
                .await
        {
            if let Some(selected_ver) = playback
                .selected
                .as_ref()
                .and_then(|id| playback.versions.iter().find(|v| &v.id == id))
            {
                let res = selected_ver.height.map(|h| format!("{h}p"));

                quality_label = match (res, &selected_ver.name) {
                    (Some(r), Some(n)) => Some(format!("{r} · {n}")),
                    (Some(r), None) => Some(r),
                    (None, Some(n)) => Some(n.clone()),
                    (None, None) => None,
                };

                for sub in &selected_ver.subtitles {
                    let Some(url) = &sub.external_url else {
                        continue;
                    };
                    let lang = sub.language.clone().unwrap_or_else(|| "und".to_owned());
                    let sub_ext = normalize_extension(&sub.codec);

                    attachments.push(Attachment {
                        kind: AttachmentKind::Subtitle {
                            index: sub.index,
                            language: sub.language.clone(),
                            codec: sub.codec.clone(),
                            forced: sub.forced,
                        },
                        relative_path: sidecar_relative_path(
                            &primary_rel,
                            &format!("{lang}.{}", sub.index),
                            &sub_ext,
                        ),
                        source: AttachmentSource::Http(HttpSource {
                            auth: SourceAuth::Server(session.id.clone()),
                            url: url.to_string(),
                            headers: Vec::new(),
                            expected_bytes: None,
                            checksum: None,
                        }),
                    });
                }
            }

            if !playback.markers.is_empty() {
                let markers: Vec<_> = playback
                    .markers
                    .iter()
                    .map(|m| SavedChapterMarker {
                        kind: m.kind.clone(),
                        start_ms: u64::try_from(m.start.as_millis()).unwrap_or(u64::MAX),
                        end_ms: u64::try_from(m.end.as_millis()).unwrap_or(u64::MAX),
                    })
                    .collect();

                if let Ok(json_bytes) = serde_json::to_vec(&markers) {
                    attachments.push(Attachment {
                        kind: AttachmentKind::Chapters,
                        relative_path: sidecar_relative_path(&primary_rel, "chapters", "json"),
                        source: AttachmentSource::InlineBytes(json_bytes),
                    });
                }
            }
        }

        if include_extras {
            attachments.extend(self.pictures(&item, show.as_ref(), &primary_rel));
        }

        Ok(EnqueueRequest {
            profile_id: media_profile.profile.profile().id.clone(),
            global_key,
            canonical_title: Some(identity.title),
            canonical_episode: Some(identity.episode),
            source: SourceKind::MediaServer {
                server_id: session.id.clone(),
                backend,
                server_name,
            },
            metadata: DownloadItemMetadata {
                title: item.title.clone(),
                series_title: item.series_title.clone(),
                media_kind: if item.kind == MediaKind::Movie {
                    DownloadMediaKind::Movie
                } else {
                    DownloadMediaKind::Episode
                },
                season: item.season,
                episode: item.episode,
                chapter: None,
                year: item.year,
                duration_ms: item
                    .duration
                    .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
                server_id: Some(session.id.clone()),
                server_item_id: Some(item.id.clone()),
                library_id: item.library.as_ref().map(|id| id.to_string()),
                library_title: None,
                media_source_id: version.map(|id| id.to_string()),
                quality_label,
            },
            payload: Payload::HttpFile(HttpFilePayload {
                primary,
                additional_parts: std::mem::take(&mut additional_parts),
            }),
            attachments,
        })
    }
}

pub(super) async fn collect_children_episodes(
    browse: &dyn akaru_servers::Browse,
    parent_id: &ServerItemId,
    parent_kind: MediaKind,
) -> Result<Vec<Item>, DownloadError> {
    let first_page = browse
        .children(
            parent_id,
            PageRequest {
                offset: 0,
                limit: 500,
            },
        )
        .await?;

    if parent_kind == MediaKind::Season {
        return Ok(first_page
            .items
            .into_iter()
            .filter(|item| item.kind == MediaKind::Episode)
            .collect());
    }

    let mut episodes = Vec::new();

    for child in first_page.items {
        match child.kind {
            MediaKind::Episode => episodes.push(child),
            MediaKind::Season => {
                let season_eps = browse
                    .children(
                        &child.id,
                        PageRequest {
                            offset: 0,
                            limit: 500,
                        },
                    )
                    .await?;

                episodes.extend(
                    season_eps
                        .items
                        .into_iter()
                        .filter(|item| item.kind == MediaKind::Episode),
                );
            }
            _ => {}
        }
    }

    Ok(episodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_season_that_was_not_queued_says_the_first_real_reason() {
        let mut queued = Queued::default();

        queued.add(Err(DownloadError::NotDownloadable));
        queued.add(Err(DownloadError::NoDownloadableParts));
        queued.add(Err(DownloadError::ProfileRequired));

        assert!(matches!(
            queued.outcomes(),
            Err(DownloadError::NoDownloadableParts)
        ));
        assert!(matches!(
            Queued::default().outcomes(),
            Err(DownloadError::NotDownloadable)
        ));
    }
}
