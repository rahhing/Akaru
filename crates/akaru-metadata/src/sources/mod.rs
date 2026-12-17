mod ani_zip;
mod enrichment;
mod tmdb;

use akaru_net::{FetchRequest, FetchResponse, RedirectMode, ScopedClient, akaru_user_agent};
use serde::de::DeserializeOwned;
use url::Url;

use crate::MetadataError;
pub use crate::sources::{
    ani_zip::{AniZipProvider, AnimeListsProvider, TvdbAnimeMap, TvdbEpisode},
    enrichment::{AniSkipProvider, AnimeFillerListProvider},
    tmdb::{TmdbProvider, TmdbTitle},
};

#[derive(Clone, Debug)]
pub struct MetadataEndpoints {
    pub ani_zip: String,
    pub filler_list: String,
    pub ani_skip: String,
    pub tmdb: String,
}

impl Default for MetadataEndpoints {
    fn default() -> Self {
        Self {
            ani_zip: "https://api.ani.zip/".to_owned(),
            filler_list: "https://www.animefillerlist.com/shows/".to_owned(),
            ani_skip: "https://api.aniskip.com/v2/skip-times/".to_owned(),
            tmdb: "https://api.themoviedb.org/3/".to_owned(),
        }
    }
}

pub(crate) fn path(base: &str, segments: &[&str]) -> Result<Url, MetadataError> {
    let mut url = Url::parse(base)?;

    url.path_segments_mut()
        .map_err(|_| MetadataError::BaseUrl)?
        .pop_if_empty()
        .extend(segments);

    Ok(url)
}

async fn get(client: &ScopedClient, url: Url) -> Result<FetchResponse, MetadataError> {
    let mut request = FetchRequest::get(url.to_string());

    request.redirect = RedirectMode::Error;
    request
        .headers
        .push(("user-agent".to_owned(), akaru_user_agent()));

    Ok(client.fetch(request).await?)
}

fn optional_json<T: DeserializeOwned>(response: FetchResponse) -> Result<Option<T>, MetadataError> {
    match response.status {
        404 => Ok(None),
        _ if response.is_success() => Ok(Some(serde_json::from_slice(&response.body)?)),
        status => Err(MetadataError::Status(status)),
    }
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

fn title_is_placeholder(title: &str) -> bool {
    let normalized = title.trim().to_ascii_lowercase();

    normalized.is_empty()
        || normalized.parse::<u32>().is_ok()
        || normalized == "untitled"
        || ["episode ", "special ", "ep. ", "ep "]
            .into_iter()
            .any(|prefix| {
                normalized
                    .strip_prefix(prefix)
                    .is_some_and(|number| number.trim().parse::<u32>().is_ok())
            })
}
