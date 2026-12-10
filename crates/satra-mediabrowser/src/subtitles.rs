use satra_servers::{PlayMethod, PlaybackRequest, Subtitle, scalar, segment};
use satra_types::VersionId;
use serde_json::Value;

use crate::{MediaBrowserClient, rows};

pub(crate) fn subtitles(
    client: &MediaBrowserClient,
    request: &PlaybackRequest,
    version: &VersionId,
    source: &Value,
    method: PlayMethod,
) -> Vec<Subtitle> {
    rows(&source["MediaStreams"])
        .iter()
        .filter_map(|row| {
            if row["Type"].as_str() != Some("Subtitle") {
                return None;
            }

            let index = scalar(&row["Index"])?.parse::<i32>().ok()?;
            let codec = scalar(&row["Codec"])?;
            let text_extension = match codec.as_str() {
                "srt" | "subrip" => Some("srt"),
                "vtt" | "webvtt" => Some("vtt"),
                "ass" => Some("ass"),
                "ssa" => Some("ssa"),
                _ => None,
            };
            let external = row["IsExternal"] == true;
            let burned = method == PlayMethod::Transcode
                && request.burn_subtitles
                && request
                    .subtitle_stream
                    .or_else(|| scalar(&source["DefaultSubtitleStreamIndex"])?.parse().ok())
                    == Some(index);

            let can_fetch = !burned
                && (external || (method == PlayMethod::Transcode && text_extension.is_some()));
            let external_url = can_fetch
                .then(|| {
                    row["DeliveryUrl"]
                        .as_str()
                        .and_then(|path| client.connection.resource_url(path).ok())
                        .or_else(|| {
                            let extension = text_extension?;
                            let item = segment(request.item.as_str());
                            let version = segment(version.as_str());

                            client
                                .connection
                                .resource_url(&format!(
                                    "/Videos/{item}/{version}/Subtitles/{index}/Stream.{extension}"
                                ))
                                .ok()
                        })
                })
                .flatten();

            Some(Subtitle {
                index,
                codec,
                language: scalar(&row["Language"]),
                forced: row["IsForced"] == true,
                external_url,
            })
        })
        .collect()
}
