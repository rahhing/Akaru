use serde::Deserialize;

use crate::{
    MetadataError,
    lookup::{LookupMatch, LookupProvider, TitleLookup, plain, text, year},
    sources::path,
};

#[derive(Deserialize)]
struct Hit {
    show: Show,
}

#[derive(Deserialize)]
struct Show {
    id: u64,
    name: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    premiered: Option<String>,
    network: Option<Named>,
    #[serde(rename = "webChannel")]
    web_channel: Option<Named>,
    image: Option<Image>,
    summary: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Image {
    medium: Option<String>,
    original: Option<String>,
}

pub(super) async fn search(
    lookup: &TitleLookup,
    query: &str,
) -> Result<Vec<LookupMatch>, MetadataError> {
    let mut url = path(&lookup.endpoints.tvmaze, &["search", "shows"])?;

    url.query_pairs_mut().append_pair("q", query);

    let hits: Vec<Hit> = lookup
        .fetch(LookupProvider::TvMaze, url, "application/json")
        .await?;

    Ok(hits
        .into_iter()
        .map(|Hit { show }| LookupMatch {
            id: show.id.to_string(),
            title: show.name,
            original_title: None,
            year: year(show.premiered.as_deref()),
            overview: plain(show.summary),
            poster: show
                .image
                .and_then(|image| text(image.original).or_else(|| text(image.medium))),
            backdrop: None,
            genres: show.genres,
            studio: show
                .network
                .or(show.web_channel)
                .and_then(|channel| text(channel.name)),
            content_rating: None,
            format: text(show.kind),
            page: text(show.url),
        })
        .collect())
}

pub(super) async fn artwork(
    lookup: &TitleLookup,
    id: u64,
    landscape: bool,
) -> Result<Vec<String>, MetadataError> {
    #[derive(Deserialize)]
    struct Variant {
        #[serde(rename = "type")]
        kind: String,
        resolutions: Resolutions,
    }
    #[derive(Deserialize)]
    struct Resolutions {
        original: Option<Source>,
        medium: Option<Source>,
    }
    #[derive(Deserialize)]
    struct Source {
        url: String,
    }

    let url = path(
        &lookup.endpoints.tvmaze,
        &["shows", &id.to_string(), "images"],
    )?;
    let choices: Vec<Variant> = lookup
        .fetch(LookupProvider::TvMaze, url, "application/json")
        .await?;
    Ok(choices
        .into_iter()
        .filter(|image| {
            if landscape {
                image.kind == "background"
            } else {
                image.kind == "poster"
            }
        })
        .filter_map(|image| {
            image
                .resolutions
                .original
                .or(image.resolutions.medium)
                .map(|source| source.url)
        })
        .take(12)
        .collect())
}
