use akaru_servers::{FetchResponse, MediaRequest, RequestMode, ServerResult};
use url::{Position, Url};

use crate::PlexClient;

impl PlexClient {
    pub fn thumbnail_url(
        &self,
        path: &str,
        width: Option<u32>,
        height: Option<u32>,
        cover: bool,
    ) -> ServerResult<Url> {
        let artwork = self.connection.resource_url(path)?;

        if width.is_none() && height.is_none() {
            return Ok(artwork);
        }

        thumbnail_request(&artwork, width, height, cover).url(&self.endpoint())
    }

    pub async fn fetch_thumbnail(
        &self,
        path: &str,
        width: Option<u32>,
        height: Option<u32>,
        cover: bool,
    ) -> ServerResult<FetchResponse> {
        let mut artwork = self.connection.resource_url(path)?;

        let headers = self.stream_headers(&artwork)?;

        if let Some((_, token)) = headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("X-Plex-Token"))
        {
            artwork.query_pairs_mut().append_pair("X-Plex-Token", token);
        }

        self.connection
            .request(thumbnail_request(&artwork, width, height, cover).mode(RequestMode::Report))
            .await
    }
}

fn thumbnail_request(
    artwork: &Url,
    width: Option<u32>,
    height: Option<u32>,
    cover: bool,
) -> MediaRequest {
    let mut request = MediaRequest::get("/photo/:/transcode")
        .param("url", &artwork[Position::BeforePath..])
        .param("minSize", u8::from(cover))
        .param("upscale", 0);

    if let Some(width) = width {
        request = request.param("width", width);
    }
    if let Some(height) = height {
        request = request.param("height", height);
    }

    request
}
