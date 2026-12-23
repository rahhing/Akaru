use std::io::Cursor;

use akaru_net::{FetchError, FetchRequest, ScopedClient};
use quick_xml::{Reader, events::Event};

use crate::Release;

#[derive(Debug, thiserror::Error)]
pub enum FeedError {
    #[error("couldn’t load the RSS feed. Check its address and your connection")]
    Network(#[source] FetchError),
    #[error("the RSS feed answered with an error. Check its address")]
    Http(u16),
    #[error("that address isn’t an RSS feed")]
    Parse(#[from] feed_rs::parser::ParseFeedError),
}

pub struct FeedRelease {
    pub release: Release,
    pub source: String,
}

pub async fn read_feed(
    http: &ScopedClient,
    id: &str,
    url: &str,
) -> Result<Vec<FeedRelease>, FeedError> {
    let response = http
        .fetch(FetchRequest::get(url))
        .await
        .map_err(FeedError::Network)?;

    if !response.is_success() {
        return Err(FeedError::Http(response.status));
    }

    parse_feed(id, &response.url, &response.body)
}

pub fn parse_feed(id: &str, base: &str, body: &[u8]) -> Result<Vec<FeedRelease>, FeedError> {
    let feed = feed_rs::parser::Builder::new()
        .base_uri(Some(base))
        .build()
        .parse(Cursor::new(body))?;
    let metadata = tracker_metadata(body);

    let aligned = metadata.len() == feed.entries.len();

    Ok(feed
        .entries
        .into_iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let custom = aligned.then(|| &metadata[index]);
            let source = entry
                .links
                .iter()
                .find(|link| link.href.starts_with("magnet:?"))
                .map(|link| link.href.clone())
                .or_else(|| custom.and_then(|item| item.magnet.clone()))
                .or_else(|| {
                    entry
                        .links
                        .iter()
                        .find(|link| {
                            link.media_type.as_deref() == Some("application/x-bittorrent")
                                || url::Url::parse(&link.href)
                                    .is_ok_and(|url| url.path().ends_with(".torrent"))
                        })
                        .map(|link| link.href.clone())
                })
                .or_else(|| {
                    entry
                        .media
                        .iter()
                        .flat_map(|media| &media.content)
                        .find_map(|content| {
                            let url = content.url.as_ref()?;
                            let torrent_type = content
                                .content_type
                                .as_ref()
                                .is_some_and(|kind| kind.as_str() == "application/x-bittorrent");

                            (url.scheme() == "magnet"
                                || torrent_type
                                || url.path().ends_with(".torrent"))
                            .then(|| url.to_string())
                        })
                })
                .or_else(|| {
                    custom
                        .and_then(|item| item.hash.as_ref())
                        .map(|hash| format!("magnet:?xt=urn:btih:{hash}"))
                })?;
            let mut release = Release::parse(id, entry.title?.content);

            release.seeders = custom.and_then(|item| item.seeders);
            release.bytes = custom.and_then(|item| item.bytes);

            Some(FeedRelease { release, source })
        })
        .collect())
}

#[derive(Default)]
struct TrackerFields {
    seeders: Option<u32>,
    bytes: Option<u64>,
    magnet: Option<String>,
    hash: Option<String>,
}

fn tracker_metadata(body: &[u8]) -> Vec<TrackerFields> {
    let mut reader = Reader::from_reader(body);
    let mut fields = Vec::new();
    let mut item = None;
    let mut field = String::new();
    let mut value = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if start.local_name().as_ref() == "item" => {
                item = Some(TrackerFields::default());
            }
            Ok(Event::Start(start)) if item.is_some() => {
                field = start.local_name().as_ref().to_owned();
                value.clear();
            }
            Ok(Event::Text(text)) if !field.is_empty() => value.push_str(text.as_ref()),
            Ok(Event::CData(text)) if !field.is_empty() => value.push_str(text.as_ref()),
            Ok(Event::GeneralRef(reference)) if reference.as_ref() == "amp" => value.push('&'),
            Ok(Event::End(end)) if end.local_name().as_ref() == "item" => {
                if let Some(item) = item.take() {
                    fields.push(item);
                }
            }
            Ok(Event::End(end)) if end.local_name().as_ref() == field => {
                if let Some(item) = item.as_mut() {
                    let value = value.trim();

                    match field.as_str() {
                        "seeders" => item.seeders = value.parse().ok(),
                        "size" => item.bytes = parse_size(value),
                        "magnetURI" | "magnet" if value.starts_with("magnet:?") => {
                            item.magnet = Some(value.to_owned());
                        }
                        "infoHash"
                            if value.len() == 40
                                && value.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
                        {
                            item.hash = Some(value.to_owned());
                        }
                        _ => {}
                    }
                }

                field.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    fields
}

fn parse_size(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();

    let amount = parts.next()?.parse::<f64>().ok()?;
    let multiplier = match parts.next().unwrap_or("B").to_ascii_lowercase().as_str() {
        "b" | "bytes" => 1.,
        "kib" => 1024.,
        "mib" => 1024. * 1024.,
        "gib" => 1024. * 1024. * 1024.,
        "kb" => 1000.,
        "mb" => 1000. * 1000.,
        "gb" => 1000. * 1000. * 1000.,
        _ => return None,
    };

    let bytes = amount * multiplier;

    (bytes.is_finite() && (0. ..=u64::MAX as f64).contains(&bytes)).then(|| bytes.round() as u64)
}
