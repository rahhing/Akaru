use serde::Deserialize;

use crate::{
    MetadataError,
    lookup::{LookupMatch, LookupProvider, TitleLookup, plain, text, year},
    sources::path,
};

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<Anime>,
}

#[derive(Deserialize)]
struct Anime {
    mal_id: u64,
    url: Option<String>,
    images: Option<Formats>,
    title: Option<String>,
    title_english: Option<String>,
    title_japanese: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    year: Option<u16>,
    aired: Option<Aired>,
    synopsis: Option<String>,
    rating: Option<String>,
    #[serde(default)]
    studios: Vec<Named>,
    #[serde(default)]
    genres: Vec<Named>,
}

#[derive(Deserialize)]
struct Formats {
    jpg: Option<Images>,
    webp: Option<Images>,
}

#[derive(Deserialize)]
struct Images {
    large_image_url: Option<String>,
    image_url: Option<String>,
}

#[derive(Deserialize)]
struct Aired {
    from: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

pub(super) async fn search(
    lookup: &TitleLookup,
    query: &str,
) -> Result<Vec<LookupMatch>, MetadataError> {
    let mut url = path(&lookup.endpoints.jikan, &["anime"])?;

    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("limit", "12");

    let page: Page = lookup
        .fetch(LookupProvider::Jikan, url, "application/json")
        .await?;

    Ok(page
        .data
        .into_iter()
        .filter_map(|anime| {
            let title = text(anime.title_english.clone()).or_else(|| text(anime.title.clone()))?;
            let original = text(anime.title)
                .filter(|original| original != &title)
                .or_else(|| text(anime.title_japanese));
            let poster = anime.images.and_then(|formats| {
                [formats.jpg, formats.webp]
                    .into_iter()
                    .flatten()
                    .find_map(|images| {
                        text(images.large_image_url).or_else(|| text(images.image_url))
                    })
            });

            Some(LookupMatch {
                id: anime.mal_id.to_string(),
                title,
                original_title: original,
                year: anime
                    .year
                    .or_else(|| year(anime.aired.and_then(|aired| aired.from).as_deref())),
                overview: plain(anime.synopsis),
                poster,
                backdrop: None,
                genres: anime.genres.into_iter().map(|genre| genre.name).collect(),
                studio: anime.studios.into_iter().next().map(|studio| studio.name),
                content_rating: text(anime.rating),
                format: text(anime.kind),
                page: text(anime.url),
            })
        })
        .collect())
}
