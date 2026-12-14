use akaru_servers::{
    HISTORY_PAGE_LIMIT, HISTORY_PAGE_SIZE, HistoryAccumulator, MediaKind, PlaybackHistory,
    PlayedHistory, RequestMode, ServerResult, number, scalar,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;

use crate::{MediaBrowserClient, browse, ticks_duration};

#[async_trait]
impl PlaybackHistory for MediaBrowserClient {
    async fn played_history(&self) -> ServerResult<PlayedHistory> {
        let mut history = HistoryAccumulator::default();
        let mut last_first = None;
        for page in 0..HISTORY_PAGE_LIMIT {
            let offset = page * HISTORY_PAGE_SIZE;
            let path = if self.legacy_routes() {
                format!("{}/Items", self.user_path())
            } else {
                "/Items".into()
            };
            let query = self
                .user_request(path)
                .param("Recursive", true)
                .param("Filters", "IsPlayed")
                .param("IncludeItemTypes", "Movie,Episode,Audio,Video,MusicVideo")
                .param("EnableUserData", true)
                .param("EnableImages", false)
                .param("SortBy", "DatePlayed")
                .param("SortOrder", "Descending")
                .param("StartIndex", offset)
                .param("Limit", HISTORY_PAGE_SIZE)
                .param("EnableTotalRecordCount", true)
                .mode(RequestMode::LiveRead);
            let body = match self
                .connection
                .json(query, "MediaBrowser played history")
                .await
            {
                Ok(body) => body,
                Err(error) if offset == 0 => return Err(error),
                Err(_) => break,
            };
            let page = browse::wire_items(&body);
            let first = page.first().and_then(|row| scalar(&row["Id"]));
            if first.is_some() && first == last_first {
                break;
            }
            last_first = first;
            for row in page {
                if let Some(id) = scalar(&row["Id"]) {
                    let user = &row["UserData"];
                    let plays = number(&user["PlayCount"])
                        .unwrap_or(0)
                        .max(u64::from(user["Played"] == true));
                    let kind = browse::kind(&row["Type"]);
                    if matches!(
                        kind,
                        MediaKind::Movie | MediaKind::Episode | MediaKind::Track
                    ) || matches!(row["Type"].as_str(), Some("Video" | "MusicVideo"))
                    {
                        let id = ServerItemId::new(id);
                        if history.add(
                            id.clone(),
                            kind,
                            plays,
                            number(&row["RunTimeTicks"]).map(ticks_duration),
                        ) && matches!(kind, MediaKind::Movie | MediaKind::Episode)
                            && let (Some(name), Some(date)) =
                                (scalar(&row["Name"]), user["LastPlayedDate"].as_str())
                            && let Ok(at) = time::OffsetDateTime::parse(
                                date,
                                &time::format_description::well_known::Rfc3339,
                            )
                        {
                            let label = scalar(&row["SeriesName"]).map_or_else(
                                || name.clone(),
                                |series| format!("{series} · {name}"),
                            );
                            history
                                .totals
                                .note_view(at.unix_timestamp(), id, &label, plays);
                        }
                    }
                }
            }
            if page.is_empty()
                || number(&body["TotalRecordCount"])
                    .map_or(page.len() < HISTORY_PAGE_SIZE as usize, |total| {
                        u64::from(offset) + page.len() as u64 >= total
                    })
            {
                return Ok(history.totals);
            }
        }
        history.totals.partial = true;
        Ok(history.totals)
    }
}

impl MediaBrowserClient {
    pub(crate) async fn inventory_for(
        &self,
        id: &akaru_types::LibraryId,
    ) -> ServerResult<akaru_servers::LibraryInventory> {
        use akaru_servers::InventoryAccumulator;
        let mut inventory = InventoryAccumulator::default();
        let mut last_first = None;
        for page in 0..HISTORY_PAGE_LIMIT {
            let offset = page * HISTORY_PAGE_SIZE;
            let path = if self.legacy_routes() {
                format!("{}/Items", self.user_path())
            } else {
                "/Items".into()
            };
            let query = self
                .user_request(path)
                .param("ParentId", id.as_str())
                .param("Recursive", true)
                .param("IncludeItemTypes", "Movie,Episode,Audio,Video,MusicVideo")
                .param("Fields", "MediaSources")
                .param("EnableUserData", false)
                .param("EnableImages", false)
                .param("SortBy", "SortName")
                .param("StartIndex", offset)
                .param("Limit", HISTORY_PAGE_SIZE)
                .param("EnableTotalRecordCount", true)
                .mode(RequestMode::LiveRead);
            let body = match self
                .connection
                .json(query, "MediaBrowser library sizes")
                .await
            {
                Ok(body) => body,
                Err(error) if offset == 0 => return Err(error),
                Err(_) => break,
            };
            let page = browse::wire_items(&body);
            let first = page.first().and_then(|row| scalar(&row["Id"]));
            if first.is_some() && first == last_first {
                break;
            }
            last_first = first;
            for row in page {
                let Some(id) = scalar(&row["Id"]) else {
                    continue;
                };
                let sizes = crate::rows(&row["MediaSources"])
                    .iter()
                    .enumerate()
                    .filter(|(_, file)| file["IsRemote"] != true)
                    .filter_map(|(index, file)| {
                        let bytes = number(&file["Size"])?;
                        let key = scalar(&file["Id"])
                            .map_or_else(|| format!("{id}:{index}"), |id| format!("file:{id}"));
                        Some((key, bytes))
                    });
                inventory.add(id.clone(), browse::kind(&row["Type"]), sizes);
            }
            if page.is_empty()
                || number(&body["TotalRecordCount"])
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
