use std::sync::Arc;

use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, DownloadEngine, DownloadItemMetadata,
    DownloadMediaKind, EnqueueOutcome, EnqueueRequest, HttpFilePayload, HttpPartPayload,
    HttpSource, Payload, SourceAuth, SourceKind, download_tag, episode_relative_path,
    extension_from_url, media_folder_attachment_path, movie_relative_path, normalize_extension,
    part_relative_path, sidecar_relative_path,
};
use akaru_servers::{Item, MediaKind, PageRequest, PlaybackRequest, ServerFeature, ServerSession};
use akaru_types::{EpisodeRef, ProfileId, ServerItemId, TitleKey, VersionId};
use serde::Serialize;

use super::model::DownloadError;
use crate::{App, Availability, EpisodeCard, ServerError, ServerSeason, media::MediaProfile};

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
        _series_title: Option<&str>,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let canonical_title = Some(episode.title_key.clone());
        let canonical_episode = Some(episode.reference.clone());

        if let Some((server, item, version)) = episode.availability.iter().find_map(|avail| {
            if let Availability::ServerItem {
                server,
                item,
                version,
            } = avail
            {
                Some((server.clone(), item.clone(), version.clone()))
            } else {
                None
            }
        }) {
            let (media, media_profile) = self.media_profile()?;

            media_profile.restore(&media).await?;

            let session = media_profile.session(&server)?;

            return enqueue_server_single_item(
                &self.downloads,
                &media_profile,
                &profile.id,
                &session,
                &item,
                version.as_ref(),
                canonical_title,
                canonical_episode,
            )
            .await;
        }

        Err(DownloadError::NotDownloadable)
    }

    pub async fn download_season(
        &self,
        show_key: &TitleKey,
        season: &ServerSeason,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let episodes = season.episodes.snapshot();
        let mut outcomes = Vec::new();

        for mut episode in episodes {
            episode.title_key = show_key.clone();

            if let Ok(outcome) = self.download_episode(&episode, None).await {
                outcomes.push(outcome);
            }
        }

        if outcomes.is_empty() {
            return Err(DownloadError::NotDownloadable);
        }

        Ok(outcomes)
    }

    pub async fn download_title(
        &self,
        key: TitleKey,
    ) -> Result<Vec<EnqueueOutcome>, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;

        if let TitleKey::Server { server, item } = &key {
            let (media, media_profile) = self.media_profile()?;

            media_profile.restore(&media).await?;

            let session = media_profile.session(server)?;

            return enqueue_server_tree(
                &self.downloads,
                &media_profile,
                &profile.id,
                &session,
                item,
                None,
                Some(key.clone()),
            )
            .await;
        }

        if let Some(view) = self.title(&key) {
            let episodes = view.episodes.snapshot();
            let mut outcomes = Vec::new();

            for episode in &episodes {
                if let Ok(outcome) = self.download_episode(episode, Some(&view.card.title)).await {
                    outcomes.push(outcome);
                }
            }

            if !outcomes.is_empty() {
                return Ok(outcomes);
            }
        }

        Err(DownloadError::NotDownloadable)
    }
}

async fn enqueue_server_tree(
    downloads: &Arc<DownloadEngine>,
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item_id: &ServerItemId,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
) -> Result<Vec<EnqueueOutcome>, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let root_item = browse
        .item(item_id)
        .await?
        .ok_or(DownloadError::NotDownloadable)?;

    match root_item.kind {
        MediaKind::Movie | MediaKind::Episode => {
            let ep_ref = episode_ref_for_item(&root_item);
            let outcome = enqueue_server_single_item(
                downloads,
                media_profile,
                profile_id,
                session,
                &root_item.id,
                version,
                canonical_title,
                ep_ref,
            )
            .await?;

            Ok(vec![outcome])
        }
        MediaKind::Season | MediaKind::Series => {
            let episodes = collect_children_episodes(browse, &root_item.id, root_item.kind).await?;
            let mut outcomes = Vec::new();

            for ep in episodes {
                let ep_ref = episode_ref_for_item(&ep);

                if let Ok(outcome) = enqueue_server_single_item(
                    downloads,
                    media_profile,
                    profile_id,
                    session,
                    &ep.id,
                    None,
                    canonical_title.clone(),
                    ep_ref,
                )
                .await
                {
                    outcomes.push(outcome);
                }
            }

            if outcomes.is_empty() {
                return Err(DownloadError::NotDownloadable);
            }

            Ok(outcomes)
        }
        _ => Err(DownloadError::NotDownloadable),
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn enqueue_server_single_item(
    downloads: &Arc<DownloadEngine>,
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item_id: &ServerItemId,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
    canonical_episode: Option<EpisodeRef>,
) -> Result<EnqueueOutcome, DownloadError> {
    let browse = session
        .source
        .browse()
        .ok_or(DownloadError::NotDownloadable)?;
    let item = browse
        .item(item_id)
        .await?
        .ok_or(DownloadError::NotDownloadable)?;
    let request = prepare_server_item(
        media_profile,
        profile_id,
        session,
        &item,
        version,
        canonical_title,
        canonical_episode,
        true,
    )
    .await?;
    Ok(downloads.enqueue(request)?)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_server_item(
    media_profile: &MediaProfile,
    profile_id: &ProfileId,
    session: &ServerSession,
    item: &Item,
    version: Option<&VersionId>,
    canonical_title: Option<TitleKey>,
    canonical_episode: Option<EpisodeRef>,
    include_extras: bool,
) -> Result<EnqueueRequest, DownloadError> {
    let resolver = session
        .source
        .download_resolve()
        .ok_or(DownloadError::NotDownloadable)?;

    let parts = resolver.resolve(&item.id, version).await?;

    if parts.is_empty() {
        return Err(DownloadError::NoDownloadableParts);
    }

    let global_key = format!("{}:{}", session.id, item.id);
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

    if include_extras
        && let Some(poster) = &item.artwork.poster
        && let Ok(url) = session.source.endpoint().map_or_else(
            || Err(ServerError::NoEndpoint),
            |base| {
                base.join(poster.trim_start_matches('/'))
                    .map_err(|_| ServerError::InvalidInput {
                        field: "poster URL",
                    })
            },
        )
    {
        attachments.push(Attachment {
            kind: AttachmentKind::Poster,
            relative_path: media_folder_attachment_path(&primary_rel, "poster", "jpg"),
            source: AttachmentSource::Http(HttpSource {
                auth: SourceAuth::Server(session.id.clone()),
                url: url.to_string(),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            }),
        });
    }

    Ok(EnqueueRequest {
        profile_id: profile_id.clone(),
        global_key,
        canonical_title: canonical_title.or_else(|| Some(item.key.clone())),
        canonical_episode,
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

pub(super) fn episode_ref_for_item(item: &Item) -> Option<EpisodeRef> {
    match item.kind {
        MediaKind::Movie => Some(EpisodeRef::Movie),
        MediaKind::Episode => match (item.season, item.episode) {
            (Some(0), Some(num)) => Some(EpisodeRef::Special {
                code: akaru_types::SpecialCode::new(format!("s00e{num}")),
            }),
            (_, Some(num)) => Some(EpisodeRef::Main { number: num }),
            _ => None,
        },
        _ => None,
    }
}
