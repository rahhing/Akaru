use serde::Deserialize;

use crate::{
    MetadataError,
    lookup::{LookupMatch, LookupProvider, TitleLookup, plain, text, year},
    sources::path,
};

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<Resource>,
}

#[derive(Deserialize)]
struct Resource {
    id: String,
    attributes: Attributes,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attributes {
    canonical_title: Option<String>,
    titles: Option<Titles>,
    synopsis: Option<String>,
    start_date: Option<String>,
    age_rating: Option<String>,
    subtype: Option<String>,
    slug: Option<String>,
    poster_image: Option<Images>,
    cover_image: Option<Images>,
}

#[derive(Deserialize)]
struct Titles {
    en: Option<String>,
    ja_jp: Option<String>,
}

#[derive(Deserialize)]
struct Images {
    large: Option<String>,
    original: Option<String>,
    medium: Option<String>,
}

pub(super) async fn search(
    lookup: &TitleLookup,
    query: &str,
) -> Result<Vec<LookupMatch>, MetadataError> {
    let mut url = path(&lookup.endpoints.kitsu, &["anime"])?;

    url.query_pairs_mut()
        .append_pair("filter[text]", query)
        .append_pair("page[limit]", "12");

    let page: Page = lookup
        .fetch(LookupProvider::Kitsu, url, "application/vnd.api+json")
        .await?;

    Ok(page
        .data
        .into_iter()
        .filter_map(|resource| {
            let attributes = resource.attributes;
            let (english, native) = attributes
                .titles
                .map_or((None, None), |titles| (text(titles.en), text(titles.ja_jp)));

            let title = text(attributes.canonical_title).or_else(|| english.clone())?;

            Some(LookupMatch {
                id: resource.id,
                original_title: native.filter(|native| native != &title),
                title,
                year: year(attributes.start_date.as_deref()),
                overview: plain(attributes.synopsis),
                poster: attributes.poster_image.and_then(|images| {
                    text(images.large)
                        .or_else(|| text(images.original))
                        .or_else(|| text(images.medium))
                }),
                backdrop: attributes
                    .cover_image
                    .and_then(|images| text(images.original).or_else(|| text(images.large))),
                genres: Vec::new(),
                studio: None,
                content_rating: text(attributes.age_rating),
                format: text(attributes.subtype),
                page: text(attributes.slug).map(|slug| format!("https://kitsu.app/anime/{slug}")),
            })
        })
        .collect())
}
