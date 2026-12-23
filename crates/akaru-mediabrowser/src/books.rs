use akaru_servers::{Books, MediaRequest, ServerResult, segment};
use akaru_types::ServerItemId;
use url::Url;

use crate::MediaBrowserClient;

impl Books for MediaBrowserClient {
    fn book_url(&self, item: &ServerItemId) -> ServerResult<Url> {
        MediaRequest::get(format!("/Items/{}/Download", segment(item.as_str())))
            .url(&self.endpoint())
    }
}
