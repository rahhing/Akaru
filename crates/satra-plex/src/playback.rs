use std::time::Duration;

use async_trait::async_trait;
use satra_servers::{
    DownloadResolve, MediaPart, MediaVersion, PlayMethod, Playback, PlaybackInit, PlaybackMarker,
    PlaybackRequest, ServerError, ServerResult, number, scalar,
};
use satra_types::VersionId;
use serde_json::Value;

use crate::{PlexClient, rows, subtitles::subtitles};

#[async_trait]
impl PlaybackInit for PlexClient {
    async fn initialize(&self, request: &PlaybackRequest) -> ServerResult<Playback> {
        let item = self
            .metadata(&request.item, true)
            .await?
            .ok_or(ServerError::NoPlayableStream)?;
        let media = rows(&item["Media"]);
        let variants = media
            .iter()
            .enumerate()
            .map(|(index, source)| version(self, index, source))
            .collect::<Vec<_>>();

        let mut playback = Playback {
            versions: variants,
            selected: None,
            method: PlayMethod::DirectPlay,
            play_session: None,
            live_stream: None,
            markers: markers(&item),
        };

        let selected = match &request.version {
            Some(id) => playback
                .versions
                .iter()
                .position(|version| &version.id == id)
                .ok_or(ServerError::MissingVersion)?,
            None => playback
                .versions
                .iter()
                .position(|version| !version.parts.is_empty())
                .unwrap_or_default(),
        };

        let Some(version) = playback.versions.get_mut(selected) else {
            return Err(ServerError::NoPlayableStream);
        };

        playback.selected = Some(version.id.clone());

        let subtitle = request.subtitle_stream.and_then(|id| {
            version
                .subtitles
                .iter()
                .find(|subtitle| subtitle.index == id)
        });
        let burn = request.burn_subtitles
            && subtitle.is_some_and(|subtitle| subtitle.external_url.is_none());
        let exceeds_bitrate = request.max_bitrate.is_some_and(|limit| {
            number(&media[selected]["bitrate"])
                .is_none_or(|bitrate| bitrate.saturating_mul(1000) > u64::from(limit))
        });

        if burn || exceeds_bitrate {
            let session = self
                .transcode(
                    request,
                    selected,
                    &media[selected],
                    burn,
                    &mut version.parts,
                )
                .await?;

            if let Some(session) = session {
                playback.method = PlayMethod::Transcode;
                playback.play_session = Some(session);
            }
        }

        if version.parts.is_empty() {
            return Err(ServerError::NoPlayableStream);
        }

        Ok(playback)
    }
}

#[async_trait]
impl DownloadResolve for PlexClient {
    async fn resolve(
        &self,
        item: &satra_types::ServerItemId,
        version_id: Option<&VersionId>,
    ) -> ServerResult<Vec<MediaPart>> {
        let metadata = self
            .metadata(item, true)
            .await?
            .ok_or(ServerError::NoPlayableStream)?;
        let media = rows(&metadata["Media"]);
        let versions = media
            .iter()
            .enumerate()
            .map(|(index, source)| version(self, index, source))
            .collect::<Vec<_>>();
        let selected = match version_id {
            Some(id) => versions
                .iter()
                .position(|entry| &entry.id == id)
                .ok_or(ServerError::MissingVersion)?,
            None => versions
                .iter()
                .position(|entry| !entry.parts.is_empty())
                .ok_or(ServerError::NoPlayableStream)?,
        };

        let mut parts = versions
            .into_iter()
            .nth(selected)
            .ok_or(ServerError::NoPlayableStream)?
            .parts;

        for part in &mut parts {
            if !part.stream.query_pairs().any(|(key, _)| key == "download") {
                part.stream.query_pairs_mut().append_pair("download", "1");
            }
        }

        if parts.is_empty() {
            return Err(ServerError::NoPlayableStream);
        }

        Ok(parts)
    }
}

fn version(client: &PlexClient, index: usize, source: &Value) -> MediaVersion {
    let mut parts = Vec::new();
    let mut tracks = Vec::new();
    let mut offset = Duration::ZERO;

    for part in rows(&source["Part"]) {
        let duration = number(&part["duration"]).map(Duration::from_millis);

        if let Some(stream) = part["key"]
            .as_str()
            .and_then(|path| client.connection.resource_url(path).ok())
        {
            parts.push(MediaPart {
                stream,
                duration,
                offset,
            });
            tracks.extend(subtitles(client, part));
        }

        offset = offset.saturating_add(duration.unwrap_or_default());
    }

    MediaVersion {
        id: VersionId::new(scalar(&source["id"]).unwrap_or_else(|| index.to_string())),
        name: scalar(&source["videoResolution"]),
        width: number(&source["width"]).and_then(|value| value.try_into().ok()),
        height: number(&source["height"]).and_then(|value| value.try_into().ok()),
        parts,
        subtitles: tracks,
    }
}

fn markers(item: &Value) -> Vec<PlaybackMarker> {
    rows(&item["Marker"])
        .iter()
        .filter_map(|row| {
            let start = Duration::from_millis(number(&row["startTimeOffset"])?);
            let end = Duration::from_millis(number(&row["endTimeOffset"])?);

            (end > start).then_some(PlaybackMarker {
                kind: scalar(&row["type"])?,
                start,
                end,
            })
        })
        .collect()
}
