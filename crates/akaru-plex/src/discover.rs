use std::{collections::BTreeSet, future::Future};

use akaru_servers::{MediaRequest, ServerResult, scalar};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub(crate) const PROVIDER: &str = "https://discover.provider.plex.tv";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DiscoverHub {
    pub name: String,
    pub titles: Vec<DiscoverTitle>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DiscoverTitle {
    pub title: String,
    pub detail: String,
    pub summary: String,
    pub posters: Vec<String>,
    pub backdrops: Vec<String>,
    pub link: Url,
}

fn objects(value: &Value) -> &[Value] {
    match value {
        Value::Array(values) => values,
        Value::Object(_) => std::slice::from_ref(value),
        _ => &[],
    }
}

fn feed_container(value: &Value) -> &Value {
    objects(&value["MediaContainer"]).first().unwrap_or(value)
}

fn make_hub(name: String, data: &[Value]) -> Option<DiscoverHub> {
    let titles: Vec<_> = data.iter().filter_map(title).take(24).collect();
    (!titles.is_empty()).then_some(DiscoverHub { name, titles })
}

fn decode_shelf(name: String, value: &Value) -> Option<DiscoverHub> {
    let source = feed_container(value);
    let mut metadata = objects(&source["Metadata"]);
    if metadata.is_empty()
        && let Some(hub) = objects(&source["Hub"]).first()
    {
        metadata = objects(&hub["Metadata"]);
    }
    make_hub(name, metadata)
}

fn shelf_request(key: &str) -> Option<MediaRequest> {
    // Hub keys can carry filters. Honor them, but never let a response
    // change the host, request credentials, or the size of the next fetch.
    let (path, query) = key.split_once('?').unwrap_or((key, ""));
    if !path.starts_with("/hubs/")
        || path.contains("//")
        || path.split('/').any(|part| matches!(part, "." | ".."))
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_' | b'.' | b'~'))
        || query.contains('#')
    {
        return None;
    }
    let mut request = MediaRequest::get(path)
        .param("limit", 24)
        .param("includeMeta", 1)
        .param("includeGuids", 1)
        .param("includeUserState", 1)
        .param("excludeElements", "Media");
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if !name.to_ascii_lowercase().starts_with("x-plex-")
            && !request
                .query
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(&name))
        {
            request = request.param(name, value);
        }
    }
    Some(request)
}

pub(crate) async fn home_feed<F, Fut>(fetch: F) -> ServerResult<Vec<DiscoverHub>>
where
    F: Fn(MediaRequest) -> Fut,
    Fut: Future<Output = ServerResult<Value>>,
{
    // Discover's home index advertises shelves, often without any titles.
    // Hydrate their keys separately, keeping their published order.
    let home = MediaRequest::get("/hubs/sections/home").param("includeMeta", 1);
    let watchlist = MediaRequest::get("/library/sections/watchlist/all")
        .param("X-Plex-Container-Start", 0)
        .param("X-Plex-Container-Size", 24)
        .param("includeMeta", 1);
    let (home, watchlist) = tokio::join!(fetch(home), fetch(watchlist));
    let home = home?;
    let mut seen = BTreeSet::new();
    let pending = objects(&feed_container(&home)["Hub"])
        .iter()
        .filter_map(|hub| {
            if matches!(hub["type"].as_str(), Some("directory" | "clip")) {
                return None;
            }
            let name = scalar(&hub["title"]).filter(|name| !name.trim().is_empty())?;
            let key = scalar(&hub["key"]).or_else(|| scalar(&hub["hubKey"]));
            let id = scalar(&hub["hubIdentifier"])
                .or_else(|| key.clone())
                .unwrap_or_else(|| name.clone());
            if !seen.insert(id) {
                return None;
            }
            if let Some(full) = make_hub(name.clone(), objects(&hub["Metadata"])) {
                return Some((name, Some(full), None));
            }
            let request = shelf_request(&key?)?;
            Some((name, None, Some(request)))
        })
        .take(20)
        .collect::<Vec<_>>();
    let requested = pending.len();
    let results = stream::iter(pending)
        .map(|(name, full, request)| {
            let fetch = &fetch;
            async move {
                match request {
                    None => Ok(full),
                    Some(request) => fetch(request)
                        .await
                        .map(|response| decode_shelf(name, &response)),
                }
            }
        })
        .buffered(6)
        .collect::<Vec<_>>()
        .await;
    let mut feed = watchlist
        .ok()
        .and_then(|value| decode_shelf("Your Plex Watchlist".to_owned(), &value))
        .into_iter()
        .collect::<Vec<_>>();
    let mut first_error = None;
    let mut succeeded = 0;
    for result in results {
        match result {
            Ok(hub) => {
                feed.extend(hub);
                succeeded += 1;
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    if requested > 0
        && succeeded == 0
        && feed.is_empty()
        && let Some(error) = first_error
    {
        return Err(error);
    }
    Ok(feed)
}

fn title(value: &Value) -> Option<DiscoverTitle> {
    let kind = scalar(&value["type"])?;
    if !matches!(kind.as_str(), "movie" | "show") {
        return None;
    }
    let id = scalar(&value["ratingKey"])
        .filter(|id| {
            id.len() <= 100
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
        .filter(|id| !id.is_empty())?;
    let mut link = Url::parse("https://app.plex.tv/desktop/").ok()?;
    let key = format!("/library/metadata/{id}");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("key", &key)
        .finish();
    link.set_fragment(Some(&format!(
        "!/provider/tv.plex.provider.discover/details?{query}"
    )));
    let detail = [
        if kind == "movie" {
            "Film".to_owned()
        } else {
            "Series".to_owned()
        },
        scalar(&value["year"]).unwrap_or_default(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    Some(DiscoverTitle {
        title: scalar(&value["title"])?,
        detail,
        summary: scalar(&value["summary"]).unwrap_or_default(),
        posters: artwork_candidates(value, &["thumb"], &["coverPoster", "coverArt"]),
        backdrops: artwork_candidates(value, &["art", "banner"], &["background", "banner"]),
        link,
    })
}

fn artwork_candidates(value: &Value, fields: &[&str], kinds: &[&str]) -> Vec<String> {
    let mut result = Vec::new();
    for candidate in fields
        .iter()
        .filter_map(|field| scalar(&value[field]))
        .chain(objects(&value["Image"]).iter().filter_map(|image| {
            let kind = image["type"].as_str()?;
            kinds
                .contains(&kind)
                .then(|| scalar(&image["url"]))
                .flatten()
        }))
    {
        if artwork_url(&candidate).is_some() && !result.contains(&candidate) {
            result.push(candidate);
        }
    }
    result
}

pub(crate) fn artwork_url(path: &str) -> Option<(Url, bool)> {
    let provider = Url::parse(PROVIDER).ok()?;
    if path.contains('\\') || path.chars().any(char::is_control) || path.contains("..") {
        return None;
    }
    let url = if path.starts_with('/') && !path.starts_with("//") {
        provider.join(path).ok()?
    } else {
        Url::parse(path).ok()?
    };
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url
            .query_pairs()
            .any(|(key, _)| key.to_ascii_lowercase().starts_with("x-plex-"))
    {
        return None;
    }
    match url.host_str()? {
        "discover.provider.plex.tv" if url.path().starts_with("/library/metadata/") => {
            Some((url, true))
        }
        "metadata-static.plex.tv"
        | "images.plex.tv"
        | "image.tmdb.org"
        | "artworks.thetvdb.com" => Some((url, false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plex_discover_accepts_feed_cards_without_reusing_untrusted_navigation_links() {
        let feed = json!({"MediaContainer":{"Hub":[{"title":"Trending","Metadata":[
            {"type":"movie","title":"A Film","year":2024,"ratingKey":"abc-1","thumb":"/library/metadata/abc-1/thumb/123"},
            {"type":"show","title":"Bad Key","ratingKey":"https://external.example/bad"},
            {"type":"person","title":"Not a title","ratingKey":"2"}
        ]}]}});
        let hub = decode_shelf("Trending".into(), &feed).unwrap();
        assert_eq!(hub.name, "Trending");
        assert_eq!(hub.titles.len(), 1);
        assert_eq!(hub.titles[0].link.host_str(), Some("app.plex.tv"));
        assert!(hub.titles[0].link.fragment().unwrap().contains("abc-1"));
        assert!(artwork_url("/library/metadata/../hubs/secret").is_none());
        assert!(artwork_url("https://external.example/image").is_none());
        assert_eq!(
            artwork_url("https://metadata-static.plex.tv/covers/title.jpg")
                .unwrap()
                .1,
            false
        );
        assert!(artwork_url("//metadata-static.plex.tv/covers/title.jpg").is_none());
        assert!(artwork_url("/library/metadata/abc/thumb/1").unwrap().1);
    }
    #[test]
    fn public_artwork_and_image_variants_are_kept_without_external_auth() {
        let item = json!({
            "type": "show", "ratingKey": "series-1", "title": "A Series",
            "thumb": "https://metadata-static.plex.tv/posters/series.jpg",
            "Image": [
                {"type": "coverPoster", "url": "https://metadata-static.plex.tv/posters/series.jpg"},
                {"type": "coverArt", "url": "https://unrelated.example/image.jpg"},
                {"type": "background", "url": "https://metadata-static.plex.tv/backgrounds/series.jpg"}
            ]
        });
        let card = title(&item).unwrap();
        assert_eq!(card.posters.len(), 1);
        assert_eq!(card.backdrops.len(), 1);
        assert!(!artwork_url(&card.posters[0]).unwrap().1);
        assert!(
            artwork_url("https://metadata-static.plex.tv/x.jpg?X-Plex-Token=not-valid").is_none()
        );
    }

    #[tokio::test]
    async fn home_index_hydrates_shelves_in_order_even_if_one_fails() {
        let feed = home_feed(|request| async move {
            use akaru_servers::ServerError;
            match request.path.as_str() {
                "/hubs/sections/home" => Ok(json!({"MediaContainer":{"Hub":[
                    {"title":"Browse links","key":"/hubs/links","type":"directory"},
                    {"title":"Invalid","key":"https://external.example/hubs/pick"},
                    {"title":"Trending","key":"/hubs/sections/home/trending-plex?type=1&limit=999&X-Plex-Token=not-valid","hubIdentifier":"trending","placeholder":true},
                    {"title":"Duplicate","key":"/hubs/duplicate","hubIdentifier":"trending"},
                    {"title":"Retired","key":"/hubs/retired"},
                    {"title":"New TV","hubKey":"/hubs/new-tv"}
                ]}})),
                "/library/sections/watchlist/all" => Ok(json!({"MediaContainer":{"Metadata":{"type":"movie","title":"Saved","ratingKey":"saved"}}})),
                "/hubs/sections/home/trending-plex" => {
                    let query = request.query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>();
                    assert!(query.contains(&("type", "1")));
                    assert!(query.contains(&("limit", "24")));
                    assert!(!query.iter().any(|(key, value)| key.eq_ignore_ascii_case("x-plex-token") || *value == "999"));
                    Ok(json!({"MediaContainer":[{"Metadata":[{"type":"movie","title":"A Film","ratingKey":"a1"}]}]}))
                },
                "/hubs/retired" => Err(ServerError::Status { code: 404 }),
                "/hubs/new-tv" => Ok(json!({"MediaContainer":{"Hub":{"Metadata":[{"type":"show","title":"A Series","ratingKey":"s1"}]}}})),
                path => panic!("unexpected fetch: {path}"),
            }
        }).await.unwrap();
        assert_eq!(
            feed.iter().map(|hub| hub.name.as_str()).collect::<Vec<_>>(),
            ["Your Plex Watchlist", "Trending", "New TV"]
        );
        assert_eq!(feed[2].titles[0].title, "A Series");
        assert!(shelf_request("/hubs/%2e%2e/library").is_none());
    }
}
