use std::time::Duration;

use async_trait::async_trait;
use satra_servers::{
    DownloadResolve, MediaKind, MediaPart, MediaRequest, MediaVersion, PlayMethod, Playback,
    PlaybackInit, PlaybackMarker, PlaybackRequest, ServerError, ServerFeature, ServerResult,
    number, scalar, segment,
};
use satra_types::{ServerItemId, VersionId};
use serde_json::Value;
use url::Url;

use crate::{MediaBrowserClient, browse::wire_items, rows, subtitles::subtitles, ticks_duration};

#[async_trait]
impl PlaybackInit for MediaBrowserClient {
    async fn initialize(&self, request: &PlaybackRequest) -> ServerResult<Playback> {
        let body = self
            .connection
            .json(
                self.playback_info_request(request),
                "MediaBrowser PlaybackInfo",
            )
            .await?;
        let sources = body["MediaSources"]
            .as_array()
            .ok_or(ServerError::InvalidPayload {
                resource: "MediaBrowser PlaybackInfo",
            })?;
        let mut playback = Playback {
            versions: Vec::new(),
            selected: None,
            play_session: scalar(&body["PlaySessionId"]),
            method: PlayMethod::DirectPlay,
            live_stream: None,
            markers: Vec::new(),
        };

        if sources.is_empty() {
            return Ok(playback);
        }

        let selected = match &request.version {
            Some(id) => sources
                .iter()
                .position(|source| source["Id"].as_str() == Some(id.as_str()))
                .ok_or(ServerError::MissingVersion)?,
            None => 0,
        };

        for (index, source) in sources.iter().enumerate() {
            let Some(id) = scalar(&source["Id"]).map(VersionId::new) else {
                continue;
            };
            let live = scalar(&source["LiveStreamId"]);
            let duration = number(&source["RunTimeTicks"]).map(ticks_duration);

            let choice = self.stream(
                request,
                &id,
                source,
                playback.play_session.as_deref(),
                live.as_deref(),
            );
            let mut method = PlayMethod::DirectPlay;
            let mut parts = Vec::new();

            match choice {
                Ok((stream, chosen_method)) => {
                    method = chosen_method;
                    parts.push(MediaPart {
                        stream,
                        duration,
                        offset: Duration::ZERO,
                    });
                }
                Err(error) if index == selected => {
                    if let Some(live) = &live {
                        let _ = self.close_live_stream(live).await;
                    }
                    return Err(error);
                }
                Err(_) => {}
            }

            let picture = rows(&source["MediaStreams"])
                .iter()
                .find(|row| row["Type"].as_str() == Some("Video"));
            let width = picture
                .and_then(|row| number(&row["Width"]))
                .and_then(|value| value.try_into().ok());
            let height = picture
                .and_then(|row| number(&row["Height"]))
                .and_then(|value| value.try_into().ok());

            if index == selected {
                playback.selected = Some(id.clone());
                playback.method = method;
                playback.live_stream = live;
                if request.kind != MediaKind::Track {
                    playback.markers = self.markers(request, source).await;
                }
            }

            playback.versions.push(MediaVersion {
                name: scalar(&source["Name"]),
                subtitles: subtitles(self, request, &id, source, method),
                id,
                width,
                height,
                parts,
            });
        }

        if playback.selected.is_none() {
            return Err(ServerError::InvalidPayload {
                resource: "MediaBrowser media source",
            });
        }

        Ok(playback)
    }
}

#[async_trait]
impl DownloadResolve for MediaBrowserClient {
    async fn resolve(
        &self,
        item: &ServerItemId,
        version: Option<&VersionId>,
    ) -> ServerResult<Vec<MediaPart>> {
        let mut request = PlaybackRequest::new(item.clone());

        request.version = version.cloned();

        let body = self
            .connection
            .json(
                self.playback_info_request(&request),
                "MediaBrowser PlaybackInfo",
            )
            .await?;
        let sources = body["MediaSources"]
            .as_array()
            .ok_or(ServerError::InvalidPayload {
                resource: "MediaBrowser PlaybackInfo",
            })?;

        if sources.is_empty() {
            return Err(ServerError::NoPlayableStream);
        }

        let selected = match version {
            Some(id) => sources
                .iter()
                .position(|source| source["Id"].as_str() == Some(id.as_str()))
                .ok_or(ServerError::MissingVersion)?,
            None => 0,
        };
        let source = &sources[selected];
        let id = scalar(&source["Id"])
            .map(VersionId::new)
            .ok_or(ServerError::InvalidPayload {
                resource: "MediaBrowser media source",
            })?;
        let duration = number(&source["RunTimeTicks"]).map(ticks_duration);
        let mut stream = MediaRequest::get(format!("/Videos/{}/stream", segment(item.as_str())))
            .param("Static", true)
            .param("DeviceId", self.client.installation_id())
            .param("MediaSourceId", &id);

        if let Some(container) = scalar(&source["Container"]) {
            stream = stream.param("Container", container);
        }

        Ok(vec![MediaPart {
            stream: stream.url(&self.endpoint())?,
            duration,
            offset: Duration::ZERO,
        }])
    }
}

impl MediaBrowserClient {
    fn stream(
        &self,
        request: &PlaybackRequest,
        id: &VersionId,
        source: &Value,
        session: Option<&str>,
        live: Option<&str>,
    ) -> ServerResult<(Url, PlayMethod)> {
        let direct = if request.burn_subtitles {
            Some(false)
        } else {
            source["SupportsDirectPlay"].as_bool()
        };
        let direct_stream = if request.burn_subtitles {
            Some(false)
        } else {
            source["SupportsDirectStream"].as_bool()
        };

        if direct != Some(true)
            && direct_stream == Some(true)
            && let Some(url) = source["DirectStreamUrl"].as_str()
        {
            return Ok((self.connection.resource_url(url)?, PlayMethod::DirectStream));
        }

        if direct != Some(true)
            && let Some(url) = source["TranscodingUrl"]
                .as_str()
                .filter(|url| !url.is_empty())
        {
            return Ok((self.connection.resource_url(url)?, PlayMethod::Transcode));
        }

        if direct == Some(false) && direct_stream != Some(true) {
            return Err(ServerError::NoPlayableStream);
        }

        let media = if request.kind == MediaKind::Track {
            "Audio"
        } else {
            "Videos"
        };
        let mut stream = MediaRequest::get(format!(
            "/{media}/{}/stream",
            segment(request.item.as_str())
        ))
        .param("Static", true)
        .param("DeviceId", self.client.installation_id())
        .param("MediaSourceId", id);

        if let Some(container) = scalar(&source["Container"]) {
            stream = stream.param("Container", container);
        }
        if let Some(session) = session {
            stream = stream.param("PlaySessionId", session);
        }
        if let Some(live) = live {
            stream = stream.param("LiveStreamId", live);
        }
        if let Some(audio) = request.audio_stream {
            stream = stream.param("AudioStreamIndex", audio);
        }

        let decision = if direct == Some(false) {
            PlayMethod::DirectStream
        } else {
            PlayMethod::DirectPlay
        };

        Ok((stream.url(&self.endpoint())?, decision))
    }

    async fn markers(&self, request: &PlaybackRequest, source: &Value) -> Vec<PlaybackMarker> {
        if self.profile.supports(ServerFeature::MediaSegments) {
            let segments =
                self.user_request(format!("/MediaSegments/{}", segment(request.item.as_str())));

            if let Ok(body) = self
                .connection
                .json(segments, "MediaBrowser media segments")
                .await
            {
                let markers: Vec<_> = wire_items(&body)
                    .iter()
                    .filter_map(|row| {
                        let start = ticks_duration(number(&row["StartTicks"])?);
                        let end = ticks_duration(number(&row["EndTicks"])?);

                        (end > start).then_some(PlaybackMarker {
                            kind: scalar(&row["Type"])?,
                            start,
                            end,
                        })
                    })
                    .collect();

                if !markers.is_empty() {
                    return markers;
                }
            }
        }

        chapter_markers(source)
    }
}

fn chapter_markers(source: &Value) -> Vec<PlaybackMarker> {
    rows(&source["Chapters"])
        .windows(2)
        .filter_map(|pair| {
            let name = pair[0]["Name"].as_str()?.to_ascii_lowercase();
            let kind = if name.contains("intro") {
                "Intro"
            } else if name.contains("credits") || name.contains("outro") {
                "Outro"
            } else {
                return None;
            };
            let start = ticks_duration(number(&pair[0]["StartPositionTicks"])?);
            let end = ticks_duration(number(&pair[1]["StartPositionTicks"])?);

            (end > start).then_some(PlaybackMarker {
                kind: kind.to_owned(),
                start,
                end,
            })
        })
        .collect()
}
