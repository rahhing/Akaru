use std::time::Duration;

use akaru_servers::{
    DownloadResolve, MediaKind, MediaPart, MediaRequest, MediaVersion, PlayMethod, Playback,
    PlaybackInit, PlaybackMarker, PlaybackRequest, ServerError, ServerFeature, ServerResult,
    number, scalar, segment,
};
use akaru_types::{ServerItemId, VersionId};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::{MediaBrowserClient, browse::wire_items, rows, subtitles::subtitles, ticks_duration};

fn trailer_source<'a>(row: &'a Value, parent: &str) -> Option<(&'a str, &'a Value)> {
    let valid = |id: &str| {
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    let id = row["Id"].as_str()?;
    if !valid(id) || id == parent || row["Type"] != "Trailer" || !allowed_item(row) {
        return None;
    }
    let source = rows(&row["MediaSources"]).iter().find(|source| {
        source["Protocol"] == "File"
            && source["SupportsDirectPlay"] == true
            && source["Id"].as_str().is_some_and(valid)
            && available_source(source)
    })?;
    Some((id, source))
}

#[test]
fn local_trailers_require_direct_file_video_not_remote_embeds() {
    let valid = serde_json::json!({"Id":"t1","Type":"Trailer","MediaSources":[{"Id":"s1","Protocol":"File","SupportsDirectPlay":true,"MediaStreams":[{"Type":"Video"}]}]});
    assert_eq!(trailer_source(&valid, "movie").unwrap().0, "t1");
    assert!(trailer_source(&valid, "t1").is_none());
    for (field, val) in [
        ("Protocol", serde_json::json!("Http")),
        ("IsRemote", true.into()),
        ("SupportsDirectPlay", false.into()),
        ("Id", "a?token".into()),
    ] {
        let mut row = valid.clone();
        row["MediaSources"][0][field] = val;
        assert!(trailer_source(&row, "movie").is_none());
    }
}

fn allowed_item(item: &Value) -> bool {
    ![
        "IsPlaceHolder",
        "IsPlaceholder",
        "IsMissing",
        "IsVirtualItem",
        "IsRemote",
    ]
    .iter()
    .any(|k| item[*k] == true)
        && !matches!(
            item["LocationType"].as_str(),
            Some("Virtual" | "Offline" | "Remote")
        )
        && item["CanPlay"] != false
        && (item["PlayAccess"].is_null() || item["PlayAccess"] == "Full")
}
fn available_source(source: &Value) -> bool {
    allowed_item(source)
        && source["Id"]
            .as_str()
            .is_some_and(|id| !id.trim().is_empty())
        && source["RequiresOpening"] != true
        && source["IsInfiniteStream"] != true
        && [
            "SupportsDirectPlay",
            "SupportsDirectStream",
            "SupportsTranscoding",
        ]
        .iter()
        .any(|key| source[*key] == true)
        && rows(&source["MediaStreams"])
            .iter()
            .any(|stream| stream["Type"] == "Video")
}

#[test]
fn only_a_readable_start_position_moves_a_transcoded_stream() {
    let start = |query: &str| {
        transcode_start(
            &Url::parse(&format!("https://media.example.com/master.m3u8?{query}")).unwrap(),
        )
    };

    assert_eq!(
        start("startTIMEticks=300000000"),
        Some(Duration::from_secs(30))
    );
    assert_eq!(start("StartTimeTicks=soon"), None);
    assert_eq!(start("MediaSourceId=hd"), None);
}

#[cfg(test)]
#[test]
fn availability_rejects_denied_virtual_and_unplayable_media() {
    use serde_json::json;
    let valid = json!({"Id":"movie","MediaStreams":[{"Type":"Video"}],"SupportsDirectPlay":true});
    assert!(available_source(&valid));
    for (field, val) in [
        ("PlayAccess", json!("None")),
        ("IsPlaceHolder", json!(true)),
        ("LocationType", json!("Offline")),
        ("SupportsDirectPlay", json!(false)),
        ("MediaStreams", json!([])),
    ] {
        let mut candidate = valid.clone();
        candidate[field] = val;
        assert!(!available_source(&candidate));
    }
}

fn transcode_start(stream: &Url) -> Option<Duration> {
    let (_, ticks) = stream
        .query_pairs()
        .find(|(name, _)| name.eq_ignore_ascii_case("StartTimeTicks"))?;
    let ticks = ticks.parse::<u64>().ok()?;

    Some(Duration::from_nanos(ticks.saturating_mul(100)))
}

fn audio_languages(source: &Value) -> Vec<String> {
    rows(&source["MediaStreams"])
        .iter()
        .filter(|track| track["Type"] == "Audio")
        .filter_map(|track| scalar(&track["Language"]))
        .collect()
}

#[async_trait]
impl PlaybackInit for MediaBrowserClient {
    async fn local_trailers(
        &self,
        parent: &ServerItemId,
    ) -> ServerResult<Vec<akaru_servers::LocalTrailer>> {
        let request = self
            .user_request(format!(
                "{}/Items/{}/LocalTrailers",
                self.user_path(),
                segment(parent.as_str())
            ))
            .param("Fields", "MediaSources,MediaStreams")
            .mode(akaru_servers::RequestMode::HubRead);
        let body = self.connection.json(request, "Local trailers").await?;
        let mut seen = std::collections::BTreeSet::new();
        Ok(rows(&body)
            .iter()
            .filter_map(|row| {
                let (id, source) = trailer_source(row, parent.as_str())?;
                if !seen.insert(id) {
                    return None;
                }
                let stream = MediaRequest::get(format!("/Videos/{}/stream", segment(id)))
                    .param("Static", true)
                    .param("MediaSourceId", source["Id"].as_str()?)
                    .url(&self.endpoint())
                    .ok()?;
                Some(akaru_servers::LocalTrailer {
                    item: ServerItemId::new(id),
                    title: akaru_servers::LocalTrailer::display_title(row["Name"].as_str()),
                    part: MediaPart {
                        stream,
                        duration: number(&source["RunTimeTicks"])
                            .or_else(|| number(&row["RunTimeTicks"]))
                            .map(ticks_duration),
                        offset: Duration::ZERO,
                    },
                })
            })
            .take(24)
            .collect())
    }

    async fn available_editions(
        &self,
        id: &ServerItemId,
    ) -> ServerResult<Vec<akaru_servers::AvailableEdition>> {
        let query = self
            .user_request(format!(
                "{}/Items/{}",
                self.user_path(),
                segment(id.as_str())
            ))
            .param("Fields", "MediaSources,MediaStreams,CollectionFolderId,ProviderIds")
            .mode(akaru_servers::RequestMode::HubRead);
        let body = self
            .connection
            .json(query, "MediaBrowser availability")
            .await?;
        if scalar(&body["Id"]).as_deref() != Some(id.as_str()) || !allowed_item(&body) {
            return Ok(Vec::new());
        }
        let movie = (body["Type"] == "Movie").then(|| {
            let user = &body["UserData"];
            // Played describes prior completion, not the current rewatch.
            let ticks = number(&user["PlaybackPositionTicks"]).unwrap_or(0);
            let time = if number(&body["RunTimeTicks"]).is_some_and(|d| d > 0 && ticks >= d) {
                Duration::ZERO
            } else {
                ticks_duration(ticks)
            };
            (crate::lookup::ids_from(&body, MediaKind::Movie), time)
        });
        let library = scalar(&body["CollectionFolderId"]).map(akaru_types::LibraryId::new);
        Ok(rows(&body["MediaSources"])
            .iter()
            .filter(|source| available_source(source))
            .map(|source| akaru_servers::AvailableEdition {
                movie: movie.clone(),
                version: scalar(&source["Id"]).map(akaru_types::VersionId::new),
                library: library.clone(),
                audio: audio_languages(source),
                height: rows(&source["MediaStreams"])
                    .iter()
                    .find(|track| track["Type"] == "Video")
                    .and_then(|t| number(&t["Height"]))
                    .and_then(|n| n.try_into().ok()),
            })
            .collect())
    }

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
            stream_offset: None,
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
                playback.stream_offset = parts
                    .first()
                    .filter(|_| method == PlayMethod::Transcode)
                    .and_then(|part| transcode_start(&part.stream));
                if request.kind != MediaKind::Track {
                    playback.markers = self.markers(request, source).await;
                }
            }

            playback.versions.push(MediaVersion {
                name: scalar(&source["Name"]),
                audio_languages: audio_languages(source),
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
            // Match explicit chapter labels only. "Introduction to …" and
            // "After the credits" can be ordinary scenes, not skip cues.
            let name = pair[0]["Name"].as_str()?.trim().to_ascii_lowercase();
            let kind = match name.as_str() {
                "intro" | "opening" | "opening credits" => "Intro",
                "recap" => "Recap",
                "credits" | "outro" | "ending" | "end credits" => "Outro",
                _ => return None,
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_bounded_chapter_labels_become_skip_cues() {
        let data = serde_json::json!({"Chapters":[
            {"Name":"Introduction to the city","StartPositionTicks":0},
            {"Name":" Recap ","StartPositionTicks":10000000},
            {"Name":"Opening Credits","StartPositionTicks":30000000},
            {"Name":"After the credits","StartPositionTicks":50000000},
            {"Name":"Outro","StartPositionTicks":60000000}
        ]});
        let cues = chapter_markers(&data);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].kind, "Recap");
        assert_eq!(cues[0].start, Duration::from_secs(1));
        assert_eq!(cues[0].end, Duration::from_secs(3));
        assert_eq!(cues[1].kind, "Intro");
        assert_eq!(cues[1].end, Duration::from_secs(5));
    }
}
