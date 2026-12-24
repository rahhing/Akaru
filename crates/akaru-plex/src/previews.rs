use akaru_servers::{
    MediaRequest, PreviewIndex, RequestMode, SeekPreviews, ServerError, ServerResult, scalar,
    segment,
};
use akaru_types::{ServerItemId, VersionId};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::{PlexClient, rows};

fn version_part<'a>(metadata: &'a Value, version: &VersionId, part: usize) -> Option<&'a Value> {
    rows(&metadata["Media"])
        .iter()
        .find(|media| scalar(&media["id"]).as_deref() == Some(version.as_str()))
        .and_then(|media| rows(&media["Part"]).get(part))
}

#[async_trait]
impl SeekPreviews for PlexClient {
    async fn seek_previews(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<PreviewIndex>> {
        let Some(metadata) = self.metadata(item, false).await? else {
            return Ok(None);
        };
        let indexed = version_part(&metadata, version, part)
            .filter(|row| row["indexes"].as_str() == Some("sd"))
            .and_then(|row| scalar(&row["id"]));
        let Some(id) = indexed else {
            return Ok(None);
        };
        let request = MediaRequest::get(format!("/library/parts/{}/indexes/sd", segment(&id)))
            .mode(RequestMode::LiveRead);

        match self.connection.request_checked(request, |_| false).await {
            Ok(response) => Ok(Some(PreviewIndex::Bif(response.body.to_vec()))),
            Err(ServerError::Status { code: 404 }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn original_file(
        &self,
        item: &ServerItemId,
        version: &VersionId,
        part: usize,
    ) -> ServerResult<Option<Url>> {
        let Some(metadata) = self.metadata(item, false).await? else {
            return Ok(None);
        };

        version_part(&metadata, version, part)
            .and_then(|row| row["key"].as_str())
            .map(|key| self.connection.resource_url(key))
            .transpose()
    }
}
