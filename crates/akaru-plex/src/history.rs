use std::time::Duration;

use akaru_servers::{
    Browse, HISTORY_PAGE_LIMIT, HISTORY_PAGE_SIZE, HistoryAccumulator, MediaKind, MediaRequest,
    PlaybackHistory, PlayedHistory, RequestMode, ServerResult, number, scalar, segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;

use crate::{PlexClient, browse, container, rows};

#[async_trait]
impl PlaybackHistory for PlexClient {
    async fn played_history(&self) -> ServerResult<PlayedHistory> {
        let mut history = HistoryAccumulator::default();
        let mut successful = false;
        let mut error = None;
        for library in self.libraries().await? {
            let (kind, kind_id) = match library.kind {
                MediaKind::Movie => (MediaKind::Movie, 1),
                MediaKind::Series => (MediaKind::Episode, 4),
                MediaKind::Artist => (MediaKind::Track, 10),
                _ => continue,
            };
            let mut last_first = None;
            let mut exhausted = false;
            for page in 0..HISTORY_PAGE_LIMIT {
                let offset = page * HISTORY_PAGE_SIZE;
                let query = MediaRequest::get(format!(
                    "/library/sections/{}/all",
                    segment(library.id.as_str())
                ))
                .param("type", kind_id)
                .param("unwatched", 0)
                .param("X-Plex-Container-Start", offset)
                .param("X-Plex-Container-Size", HISTORY_PAGE_SIZE)
                .mode(RequestMode::LiveRead);
                let body = match self.connection.json(query, "Plex played history").await {
                    Ok(body) => body,
                    Err(failure) => {
                        error = Some(failure);
                        break;
                    }
                };
                successful = true;
                let body = container(&body);
                let page = rows(&body["Metadata"]);
                let first = page.first().and_then(|row| scalar(&row["ratingKey"]));
                if first.is_some() && first == last_first {
                    break;
                }
                last_first = first;
                for row in page {
                    if let Some(id) = scalar(&row["ratingKey"]) {
                        let found_kind = browse::kind(&row["type"]);
                        let kind = if found_kind == MediaKind::Unknown {
                            kind
                        } else {
                            found_kind
                        };
                        let plays = number(&row["viewCount"]).unwrap_or(0);
                        if history.add(
                            ServerItemId::new(id),
                            kind,
                            plays,
                            number(&row["duration"]).map(Duration::from_millis),
                        ) {
                            record_breakdown(&mut history.totals, &library.name, row, kind, plays);
                        }
                    }
                }
                if page.is_empty()
                    || number(&body["totalSize"])
                        .map_or(page.len() < HISTORY_PAGE_SIZE as usize, |total| {
                            u64::from(offset) + page.len() as u64 >= total
                        })
                {
                    exhausted = true;
                    break;
                }
            }
            history.totals.partial |= !exhausted;
        }
        if !successful && let Some(error) = error {
            return Err(error);
        }
        Ok(history.totals)
    }
}

fn record_breakdown(
    data: &mut PlayedHistory,
    library: &str,
    row: &serde_json::Value,
    kind: MediaKind,
    plays: u64,
) {
    fn increment(map: &mut std::collections::BTreeMap<String, u64>, name: &str, plays: u64) {
        let name = name.trim();
        if !name.is_empty() {
            let count = map.entry(name.to_owned()).or_default();
            *count = count.saturating_add(plays);
        }
    }

    increment(&mut data.plays_by_library, library, plays);
    if let Some(timestamp) = number(&row["lastViewedAt"]).filter(|timestamp| *timestamp > 0) {
        if matches!(kind, MediaKind::Movie | MediaKind::Episode)
            && let (Some(id), Some(name), Ok(at)) = (
                scalar(&row["ratingKey"]),
                scalar(&row["title"]),
                i64::try_from(timestamp),
            )
        {
            let label = scalar(&row["grandparentTitle"])
                .map_or_else(|| name.clone(), |series| format!("{series} · {name}"));
            data.note_view(at, ServerItemId::new(id), &label, plays);
        }
        // Each item contributes exactly once even if Plex reports more than one play.
        let day = timestamp / 86_400;
        let count = data.last_viewed_days.entry(day).or_default();
        *count = count.saturating_add(1);
    }
    if kind == MediaKind::Episode {
        if let Some(title) = scalar(&row["grandparentTitle"]) {
            increment(&mut data.plays_by_series, &title, plays);
        }
    } else if kind == MediaKind::Movie
        && let Some(title) = scalar(&row["title"])
    {
        let label = if let Some(year) = number(&row["year"]) {
            format!("{title} ({year})")
        } else {
            title
        };
        increment(&mut data.plays_by_movie, &label, plays);
    }
}

impl PlexClient {
    pub(crate) async fn inventory_for(
        &self,
        id: &akaru_types::LibraryId,
        kind: MediaKind,
    ) -> ServerResult<akaru_servers::LibraryInventory> {
        use akaru_servers::InventoryAccumulator;
        let mut inventory = InventoryAccumulator::default();
        let wanted = match kind {
            MediaKind::Series => MediaKind::Episode,
            MediaKind::Artist => MediaKind::Track,
            kind => kind,
        };
        let mut last_first = None;
        for page in 0..HISTORY_PAGE_LIMIT {
            let offset = page * HISTORY_PAGE_SIZE;
            let mut query =
                MediaRequest::get(format!("/library/sections/{}/all", segment(id.as_str())))
                    .param("X-Plex-Container-Start", offset)
                    .param("X-Plex-Container-Size", HISTORY_PAGE_SIZE)
                    .mode(RequestMode::LiveRead);
            if let Some(kind) = browse::type_id(wanted) {
                query = query.param("type", kind);
            }
            let body = match self.connection.json(query, "Plex library sizes").await {
                Ok(body) => body,
                Err(error) if offset == 0 => return Err(error),
                Err(_) => break,
            };
            let body = container(&body);
            let page = rows(&body["Metadata"]);
            let first = page.first().and_then(|row| scalar(&row["ratingKey"]));
            if first.is_some() && first == last_first {
                break;
            }
            last_first = first;
            for row in page {
                let Some(id) = scalar(&row["ratingKey"]) else {
                    continue;
                };
                let actual = browse::kind(&row["type"]);
                if matches!(
                    actual,
                    MediaKind::Series
                        | MediaKind::Season
                        | MediaKind::Album
                        | MediaKind::Artist
                        | MediaKind::Folder
                ) {
                    continue;
                }
                let actual = if actual == MediaKind::Unknown {
                    wanted
                } else {
                    actual
                };
                let sizes = rows(&row["Media"])
                    .iter()
                    .flat_map(|media| rows(&media["Part"]).iter().map(move |part| (media, part)))
                    .enumerate()
                    .filter_map(|(index, (media, part))| {
                        let bytes = number(&part["size"])?;
                        let key = scalar(&part["id"])
                            .map_or_else(|| format!("{id}:{index}"), |id| format!("part:{id}"));
                        Some(akaru_servers::InventoryPart {
                            key,
                            bytes,
                            resolution: Some(resolution_label(media)),
                            codec: Some(codec_label(media)),
                        })
                    });
                let title = match actual {
                    MediaKind::Episode => scalar(&row["grandparentTitle"]),
                    MediaKind::Movie => scalar(&row["title"]).map(|title| {
                        number(&row["year"])
                            .map_or_else(|| title.clone(), |year| format!("{title} ({year})"))
                    }),
                    _ => None,
                };
                inventory.add_detailed(id.clone(), actual, sizes, title, number(&row["duration"]));
            }
            if page.is_empty()
                || number(&body["totalSize"])
                    .map_or(page.len() < HISTORY_PAGE_SIZE as usize, |total| {
                        u64::from(offset) + page.len() as u64 >= total
                    })
            {
                return Ok(inventory.totals);
            }
        }
        inventory.totals.partial = true;
        Ok(inventory.totals)
    }
}

fn resolution_label(media: &serde_json::Value) -> String {
    let from_height = || {
        number(&media["height"]).map(|height| match height {
            1700.. => "4K+",
            1200..=1699 => "1440p",
            810..=1199 => "1080p",
            600..=809 => "720p",
            _ => "SD",
        })
    };
    let text = scalar(&media["videoResolution"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    match text.as_str() {
        "4k" | "2160" | "2160p" | "8k" => "4K+",
        "1440" | "1440p" | "2k" => "1440p",
        "1080" | "1080p" | "1080i" => "1080p",
        "720" | "720p" => "720p",
        "480" | "480p" | "576" | "576p" | "sd" => "SD",
        _ => from_height().unwrap_or("Unknown"),
    }
    .into()
}

fn codec_label(media: &serde_json::Value) -> String {
    match scalar(&media["videoCodec"])
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "hevc" | "h265" | "h.265" => "H.265 / HEVC".into(),
        "h264" | "avc" | "h.264" => "H.264 / AVC".into(),
        "av1" => "AV1".into(),
        "vp8" => "VP8".into(),
        "vp9" => "VP9".into(),
        "mpeg2video" | "mpeg2" => "MPEG-2".into(),
        "mpeg4" => "MPEG-4".into(),
        "vc1" => "VC-1".into(),
        _ => "Other / unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akaru_servers::{InventoryAccumulator, InventoryPart};
    use serde_json::json;

    #[test]
    fn current_profile_plays_and_latest_view_are_not_double_counted() {
        let mut totals = PlayedHistory::default();
        record_breakdown(
            &mut totals,
            "Shows",
            &json!({"grandparentTitle": "Northern Signal", "lastViewedAt": 86_405}),
            MediaKind::Episode,
            5,
        );
        record_breakdown(
            &mut totals,
            "Shows",
            &json!({"grandparentTitle": "Northern Signal", "lastViewedAt": 86_410}),
            MediaKind::Episode,
            2,
        );
        assert_eq!(totals.plays_by_series["Northern Signal"], 7);
        assert_eq!(totals.plays_by_library["Shows"], 7);
        assert_eq!(totals.last_viewed_days[&1], 2);
    }

    #[test]
    fn alternate_files_count_once_in_each_storage_breakdown() {
        let mut inventory = InventoryAccumulator::default();
        let make = |key: &str, bytes, media| InventoryPart {
            key: key.into(),
            bytes,
            resolution: Some(resolution_label(&media)),
            codec: Some(codec_label(&media)),
        };
        let input = || {
            [
                make(
                    "file-1",
                    310,
                    json!({"videoResolution": "4k", "videoCodec": "hevc"}),
                ),
                make("file-2", 140, json!({"height": 1080, "videoCodec": "h264"})),
            ]
        };
        inventory.add_detailed(
            "ep-1".into(),
            MediaKind::Episode,
            input(),
            Some("Northern Signal".into()),
            Some(1000),
        );
        inventory.add_detailed(
            "ep-1".into(),
            MediaKind::Episode,
            input(),
            Some("Northern Signal".into()),
            Some(1000),
        );
        let data = inventory.totals;
        assert_eq!(data.file_count, 2);
        assert_eq!(data.known_bytes, 450);
        assert_eq!(data.bytes_by_resolution["4K+"], 310);
        assert_eq!(data.bytes_by_codec["H.264 / AVC"], 140);
        assert_eq!(data.bytes_by_title["Northern Signal"], 450);
        assert_eq!(data.video_runtime_ms, 1000);
    }
}
