use akaru_servers::{Subtitle, number, scalar};
use serde_json::Value;

use crate::{PlexClient, rows};

pub(crate) fn subtitles(client: &PlexClient, part: &Value) -> Vec<Subtitle> {
    rows(&part["Stream"])
        .iter()
        .filter_map(|row| {
            if number(&row["streamType"]) != Some(3) {
                return None;
            }

            let index =
                i32::try_from(number(&row["id"]).or_else(|| number(&row["index"]))?).ok()?;
            let codec = scalar(&row["codec"]).unwrap_or_else(|| "srt".to_owned());
            let extension = match codec.as_str() {
                "subrip" => "srt",
                "webvtt" => "vtt",
                "mov_text" => "srt",
                "ass" | "ssa" | "srt" | "smi" | "vtt" | "sub" | "sup" => codec.as_str(),
                _ => "srt",
            };
            let external_url = row["key"]
                .as_str()
                .filter(|key| !key.is_empty() && !key.contains('?'))
                .and_then(|key| {
                    client
                        .connection
                        .resource_url(&format!("{key}.{extension}?encoding=utf-8"))
                        .ok()
                });

            Some(Subtitle {
                index,
                codec,
                language: scalar(&row["languageCode"]).or_else(|| scalar(&row["language"])),
                forced: row["forced"]
                    .as_bool()
                    .unwrap_or_else(|| number(&row["forced"]) == Some(1)),
                external_url,
            })
        })
        .collect()
}
