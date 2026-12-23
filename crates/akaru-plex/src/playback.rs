use std::time::Duration;

use akaru_servers::{
    DownloadResolve, MediaPart, MediaVersion, PlayMethod, Playback, PlaybackInit, PlaybackMarker,
    PlaybackRequest, ServerError, ServerResult, number, scalar,
};
use akaru_types::VersionId;
use async_trait::async_trait;
use serde_json::Value;
use uuid::Uuid;

use crate::{PlexClient, rows, subtitles::subtitles};

fn trailer_part<'a>(row: &'a Value, parent: &str) -> Option<(String, &'a str)> {
    let id = scalar(&row["ratingKey"])?;

    if id == parent
        || !id.bytes().all(|b| b.is_ascii_digit())
        || row["type"] != "clip"
        || !(row["subtype"] == "trailer" || number(&row["extraType"]) == Some(1))
        || (!row["subtype"].is_null() && row["subtype"] != "trailer")
        || (!row["extraType"].is_null() && number(&row["extraType"]) != Some(1))
    {
        return None;
    }

    let path = rows(&row["Media"]).iter().find_map(|source| {
        let [part] = rows(&source["Part"]) else {
            return None;
        };

        if !available_parts(source) {
            return None;
        }

        let key = part["key"].as_str()?;
        let rest = key.strip_prefix("/library/parts/")?;
        let (part_id, file) = rest.split_once('/')?;
        (!part_id.is_empty()
            && part_id.bytes().all(|b| b.is_ascii_digit())
            && file.split('/').all(|s| {
                !matches!(s, "" | "." | "..")
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            }))
        .then_some(key)
    })?;
    Some((id, path))
}

#[test]
fn plex_trailers_only_accept_server_library_parts() {
    let mut row = serde_json::json!({"ratingKey":"123","type":"clip","subtype":"trailer","Media":[{"Part":[{"key":"/library/parts/5/99/file.mp4"}]}]});

    assert!(trailer_part(&row, "42").is_some());
    assert!(trailer_part(&row, "123").is_none());

    row["extraType"] = 2.into();

    assert!(trailer_part(&row, "42").is_none());

    row["extraType"] = 1.into();
    for key in [
        "https://example.invalid/file.mp4",
        "/library/parts/5/../file.mp4",
        "/library/parts/5/file.mp4?token=bad",
    ] {
        row["Media"][0]["Part"][0]["key"] = key.into();

        assert!(trailer_part(&row, "42").is_none());
    }
}

fn movie_resume(item: &Value) -> Duration {
    let offset = number(&item["viewOffset"]).unwrap_or(0);
    if number(&item["duration"]).is_some_and(|d| d > 0 && offset >= d) {
        Duration::ZERO
    } else {
        Duration::from_millis(offset)
    }
}

#[test]
fn movie_resume_keeps_rewatch_progress_but_not_end_of_file() {
    let mut movie = serde_json::json!({"viewCount":2,"viewOffset":4200,"duration":60000});

    assert_eq!(movie_resume(&movie), Duration::from_millis(4200));

    movie["viewOffset"] = 60000.into();

    assert_eq!(movie_resume(&movie), Duration::ZERO);
}

fn available_parts(source: &Value) -> bool {
    let parts = rows(&source["Part"]);
    !parts.is_empty()
        && parts.iter().all(|part| {
            part["key"]
                .as_str()
                .is_some_and(|key| !key.trim().is_empty())
                && ["exists", "accessible"].iter().all(|field| {
                    let flag = &part[*field];
                    flag.is_null() || flag == true || flag == 1 || flag == "1" || flag == "true"
                })
        })
}

#[cfg(test)]
#[test]
fn unavailable_parts_disqualify_whole_editions() {
    use serde_json::json;

    assert!(!available_parts(&json!({"Part":[]})));

    for flag in [json!(false), json!("0"), json!(0)] {
        assert!(!available_parts(
            &json!({"Part":[{"key":"a"},{"key":"b","accessible":flag}]})
        ));
    }

    assert!(available_parts(
        &json!({"Part":[{"key":"a","exists":true}]})
    ));
}

fn audio_languages(source: &Value) -> Vec<String> {
    rows(&source["Part"])
        .iter()
        .flat_map(|part| rows(&part["Stream"]))
        .filter(|track| number(&track["streamType"]) == Some(2))
        .filter_map(|track| scalar(&track["languageCode"]).or_else(|| scalar(&track["language"])))
        .collect()
}

#[async_trait]
impl PlaybackInit for PlexClient {
    async fn local_trailers(
        &self,
        parent: &akaru_types::ServerItemId,
    ) -> ServerResult<Vec<akaru_servers::LocalTrailer>> {
        let request = crate::browse::metadata_request(parent)
            .param("includeExtras", 1)
            .mode(akaru_servers::RequestMode::HubRead);
        let body = self.connection.json(request, "Plex extras").await?;
        let Some(root) = rows(&crate::container(&body)["Metadata"])
            .iter()
            .find(|row| scalar(&row["ratingKey"]).as_deref() == Some(parent.as_str()))
        else {
            return Ok(Vec::new());
        };
        let mut seen = std::collections::BTreeSet::new();
        Ok(rows(&root["Extras"]["Metadata"])
            .iter()
            .filter_map(|row| {
                let (id, path) = trailer_part(row, parent.as_str())?;

                if !seen.insert(id.clone()) {
                    return None;
                }
                Some(akaru_servers::LocalTrailer {
                    item: akaru_types::ServerItemId::new(id),
                    title: akaru_servers::LocalTrailer::display_title(row["title"].as_str()),
                    part: MediaPart {
                        stream: self.connection.resource_url(path).ok()?,
                        duration: number(&row["duration"]).map(Duration::from_millis),
                        offset: Duration::ZERO,
                    },
                })
            })
            .take(24)
            .collect())
    }

    async fn available_editions(
        &self,
        id: &akaru_types::ServerItemId,
    ) -> ServerResult<Vec<akaru_servers::AvailableEdition>> {
        let query = crate::browse::metadata_request(id)
            .param("includeStreams", 1)
            .mode(akaru_servers::RequestMode::HubRead);
        let body = self.connection.json(query, "Plex availability").await?;
        let container = crate::container(&body);
        let Some(item) = rows(&container["Metadata"])
            .iter()
            .find(|row| scalar(&row["ratingKey"]).as_deref() == Some(id.as_str()))
        else {
            return Ok(Vec::new());
        };

        let movie =
            (item["type"] == "movie" && rows(&container["Metadata"]).len() == 1).then(|| {
                (
                    crate::lookup::ids_from(item, akaru_servers::MediaKind::Movie),
                    movie_resume(item),
                )
            });
        let library = scalar(&item["librarySectionID"])
            .or_else(|| scalar(&container["librarySectionID"]))
            .map(akaru_types::LibraryId::new);
        Ok(rows(&item["Media"])
            .iter()
            .filter(|source| {
                available_parts(source)
                    && rows(&source["Part"]).iter().all(|part| {
                        part["key"]
                            .as_str()
                            .is_some_and(|path| self.connection.resource_url(path).is_ok())
                    })
            })
            .map(|source| akaru_servers::AvailableEdition {
                movie: movie.clone(),
                version: scalar(&source["id"]).map(akaru_types::VersionId::new),
                library: library.clone(),
                audio: audio_languages(source),
                height: number(&source["height"]).and_then(|n| n.try_into().ok()),
            })
            .collect())
    }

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
            stream_offset: None,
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

        playback
            .play_session
            .get_or_insert_with(|| Uuid::new_v4().to_string());

        Ok(playback)
    }
}

#[async_trait]
impl DownloadResolve for PlexClient {
    async fn resolve(
        &self,
        item: &akaru_types::ServerItemId,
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
        audio_languages: audio_languages(source),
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
