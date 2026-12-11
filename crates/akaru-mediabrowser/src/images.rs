use akaru_servers::{Artwork, ServerResult, scalar, segment};
use akaru_types::ServerItemId;
use serde_json::Value;
use url::Url;

use crate::MediaBrowserClient;

pub(crate) fn artwork(id: &ServerItemId, row: &Value) -> Artwork {
    let path = format!("/Items/{}/Images", segment(id.as_str()));

    Artwork {
        poster: scalar(&row["ImageTags"]["Primary"])
            .map(|tag| {
                let tag: String = url::form_urlencoded::byte_serialize(tag.as_bytes()).collect();

                format!("{path}/Primary?tag={tag}")
            })
            .or_else(|| {
                let album = scalar(&row["AlbumId"])?;
                let tag = scalar(&row["AlbumPrimaryImageTag"])?;
                let tag: String = url::form_urlencoded::byte_serialize(tag.as_bytes()).collect();

                Some(format!(
                    "/Items/{}/Images/Primary?tag={tag}",
                    segment(&album)
                ))
            }),
        backdrop: backdrop(id.as_str(), &row["BackdropImageTags"]).or_else(|| {
            backdrop(
                scalar(&row["ParentBackdropItemId"])?.as_str(),
                &row["ParentBackdropImageTags"],
            )
        }),
        logo: None,
    }
}

fn backdrop(owner: &str, tags: &Value) -> Option<String> {
    let tag = tags.as_array()?.first().and_then(scalar)?;
    let tag: String = url::form_urlencoded::byte_serialize(tag.as_bytes()).collect();

    Some(format!(
        "/Items/{}/Images/Backdrop/0?tag={tag}",
        segment(owner)
    ))
}

impl MediaBrowserClient {
    pub fn thumbnail_url(
        &self,
        path: &str,
        width: Option<u32>,
        height: Option<u32>,
    ) -> ServerResult<Url> {
        let mut url = self.connection.resource_url(path)?;

        if let Some(width) = width {
            url.query_pairs_mut()
                .append_pair("maxWidth", &width.to_string());
        }
        if let Some(height) = height {
            url.query_pairs_mut()
                .append_pair("maxHeight", &height.to_string());
        }

        Ok(url)
    }
}
