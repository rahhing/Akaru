use std::time::Duration;

use akaru_servers::{
    MediaRequest, PreviewIndex, RequestMode, SeekPreviews, ServerError, ServerResult, TileSheets,
    decode_json, number, segment,
};
use akaru_types::{ServerItemId, VersionId};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::{Dialect, MediaBrowserClient};

const PREFERRED_WIDTH: u64 = 320;

fn dimension(value: &Value) -> Option<u32> {
    number(value).and_then(|value| u32::try_from(value).ok())
}

struct Trickplay {
    width: u32,
    height: u32,
    columns: u32,
    rows: u32,
    count: u32,
    interval: Duration,
}

impl Trickplay {
    fn sheets(&self) -> u32 {
        self.count.div_ceil(self.columns * self.rows)
    }
}

fn trickplay(item: &Value, version: &VersionId) -> Option<Trickplay> {
    let sources = item["Trickplay"].as_object()?;
    let widths = sources
        .get(version.as_str())
        .or_else(|| {
            (sources.len() == 1)
                .then(|| sources.values().next())
                .flatten()
        })?
        .as_object()?;
    let info = widths
        .iter()
        .filter_map(|(width, info)| Some((width.parse::<u64>().ok()?, info)))
        .min_by_key(|(width, _)| width.abs_diff(PREFERRED_WIDTH))?
        .1;

    let trickplay = Trickplay {
        width: dimension(&info["Width"])?,
        height: dimension(&info["Height"])?,
        columns: dimension(&info["TileWidth"])?,
        rows: dimension(&info["TileHeight"])?,
        count: dimension(&info["ThumbnailCount"])?,
        interval: Duration::from_millis(number(&info["Interval"])?),
    };

    (trickplay.width > 0
        && trickplay.height > 0
        && trickplay.columns > 0
        && trickplay.rows > 0
        && trickplay.count > 0
        && !trickplay.interval.is_zero())
    .then_some(trickplay)
}

impl MediaBrowserClient {
    async fn binary(&self, request: MediaRequest) -> ServerResult<Option<Vec<u8>>> {
        match self
            .connection
            .request_checked(request.mode(RequestMode::LiveRead), |_| false)
            .await
        {
            Ok(response) => Ok(Some(response.body.to_vec())),
            Err(ServerError::Status { code: 404 }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn trickplay_sheets(
        &self,
        item: &ServerItemId,
        version: &VersionId,
    ) -> ServerResult<Option<PreviewIndex>> {
        let request = self
            .user_request(format!(
                "{}/Items/{}",
                self.user_path(),
                segment(item.as_str())
            ))
            .param("Fields", "Trickplay")
            .mode(RequestMode::LiveRead);
        let body = match self.connection.request(request).await {
            Ok(response) => decode_json(&response, "MediaBrowser trickplay")?,
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(info) = trickplay(&body, version) else {
            return Ok(None);
        };
        let mut sheets = Vec::with_capacity(info.sheets() as usize);

        for index in 0..info.sheets() {
            let request = MediaRequest::get(format!(
                "/Videos/{}/Trickplay/{}/{index}.jpg",
                segment(item.as_str()),
                info.width
            ))
            .param("MediaSourceId", version);

            match self.binary(request).await? {
                Some(sheet) => sheets.push(sheet),
                None => return Ok(None),
            }
        }

        Ok(Some(PreviewIndex::Tiles(TileSheets {
            interval: info.interval,
            width: info.width,
            height: info.height,
            columns: info.columns,
            rows: info.rows,
            count: info.count,
            sheets,
        })))
    }
}

#[async_trait]
impl SeekPreviews for MediaBrowserClient {
    async fn seek_previews(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<PreviewIndex>> {
        if part != 0 {
            return Ok(None);
        }

        match self.dialect {
            Dialect::Jellyfin => self.trickplay_sheets(item, version).await,
            Dialect::Emby => {
                let request =
                    MediaRequest::get(format!("/Videos/{}/index.bif", segment(item.as_str())))
                        .param("Width", PREFERRED_WIDTH)
                        .param("MediaSourceId", version);

                Ok(self.binary(request).await?.map(PreviewIndex::Bif))
            }
        }
    }

    async fn original_file(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<Url>> {
        if part != 0 {
            return Ok(None);
        }

        MediaRequest::get(format!("/Videos/{}/stream", segment(item.as_str())))
            .param("Static", true)
            .param("DeviceId", self.client.installation_id())
            .param("MediaSourceId", version)
            .url(&self.endpoint())
            .map(Some)
    }
}
