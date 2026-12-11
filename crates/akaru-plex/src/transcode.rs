use akaru_servers::{
    ClientIdentity, MediaPart, MediaRequest, PlaybackRequest, RequestMode, ServerFeature,
    ServerResult, number, segment,
};
use serde_json::Value;

use crate::{PlexClient, container, rows};

impl PlexClient {
    pub(crate) async fn transcode(
        &self,
        request: &PlaybackRequest,
        index: usize,
        media: &Value,
        burn: bool,
        parts: &mut [MediaPart],
    ) -> ServerResult<Option<String>> {
        if parts.is_empty() {
            return Ok(None);
        }

        let part_index = parts
            .iter()
            .rposition(|part| part.offset <= request.start)
            .unwrap_or_default();
        let session = ClientIdentity::generate().installation_id();

        if burn {
            if let Some((id, track)) = rows(&media["Part"])
                .get(part_index)
                .and_then(|part| number(&part["id"]))
                .zip(request.subtitle_stream)
            {
                let select = MediaRequest::write("PUT", format!("/library/parts/{id}"))
                    .param("subtitleStreamID", track)
                    .param("allParts", 0);

                if self.connection.request(select).await.is_err() {
                    return Ok(None);
                }
            } else {
                return Ok(None);
            }
        }

        for container_name in ["mp4", "mpegts"] {
            let want_av1 = self.profile.supports(ServerFeature::Av1Transcode);
            let decision = decision_request(
                request,
                index,
                part_index,
                burn,
                &session,
                container_name,
                want_av1,
            );
            let result = self
                .connection
                .json(decision, "Plex transcode decision")
                .await;

            let Ok(response) = result else {
                return Ok(None);
            };

            let selected = rows(&container(&response)["Metadata"])
                .first()
                .and_then(|row| rows(&row["Media"]).first());

            if !selected
                .is_some_and(|selected| selected["container"].as_str() == Some(container_name))
            {
                continue;
            }

            let mut start = decision_request(
                request,
                index,
                part_index,
                burn,
                &session,
                container_name,
                want_av1,
            );

            start.path = "/video/:/transcode/universal/start.m3u8".to_owned();
            parts[part_index].stream = start.url(&self.endpoint())?;

            return Ok(Some(session));
        }

        Ok(None)
    }
}

fn decision_request(
    request: &PlaybackRequest,
    index: usize,
    part_index: usize,
    burn: bool,
    session: &str,
    container: &str,
    av1: bool,
) -> MediaRequest {
    let codecs = match (container, av1) {
        ("mp4", true) => "hevc%2Ch264%2Cav1",
        ("mp4", false) => "hevc%2Ch264",
        _ => "h264",
    };
    let mut profile = "add-settings(DirectPlayStreamSelection=true)".to_owned();
    let mut decision = MediaRequest::get("/video/:/transcode/universal/decision")
        .mode(RequestMode::Report)
        .param(
            "path",
            format!("/library/metadata/{}", segment(request.item.as_str())),
        )
        .param("mediaIndex", index)
        .param("partIndex", part_index)
        .param("hasMDE", 1)
        .param("protocol", "hls")
        .param("directPlay", 0)
        .param("fastSeek", 1)
        .param("directStream", u8::from(request.max_bitrate.is_none()))
        .param("directStreamAudio", 1)
        .param("subtitleSize", 100)
        .param("audioBoost", 100)
        .param("subtitles", if burn { "burn" } else { "none" })
        .param("session", session)
        .param("X-Plex-Session-Identifier", session)
        .param("X-Plex-Client-Profile-Name", "Generic")
        .param("X-Plex-Incomplete-Segments", 1)
        .param("Accept-Language", "en");

    if let Some(bitrate) = request.max_bitrate {
        let kbps = (bitrate / 1000).max(1);

        profile.push_str(&format!("+add-limitation(scope=videoCodec&scopeName=*&type=upperBound&name=video.bitrate&value={kbps}&replace=true)"));
        decision = decision.param("maxVideoBitrate", kbps);
    }

    if let Some(audio) = request.audio_stream {
        decision = decision.param("audioStreamID", audio);
    }

    profile.push_str(&format!("+add-transcode-target(type=videoProfile&context=streaming&protocol=hls&container={container}&videoCodec={codecs}&audioCodec=aac%2Cac3%2Ceac3%2Cmp3)"));
    profile.push_str("+add-transcode-target(type=subtitleProfile&context=streaming&protocol=hls&container=webvtt&subtitleCodec=webvtt)");

    decision.param("X-Plex-Client-Profile-Extra", profile)
}
