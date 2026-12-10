use std::{future::Future, pin::Pin};

use futures_util::{StreamExt, stream};
use satra_net::ScopedClient;
use satra_types::{MalId, MediaDuration};
use scraper::{Html, Selector};
use serde::Deserialize;

use crate::{
    AnimeMetadata, AnimeQuery, EpisodeMetadataProvider, FillerKind, Marker, MarkerKind,
    MetadataError,
    sources::{get, optional_json, path},
};

pub struct AnimeFillerListProvider {
    client: ScopedClient,
    base: String,
}

impl AnimeFillerListProvider {
    pub fn new(client: ScopedClient, base: String) -> Self {
        Self { client, base }
    }
}

impl EpisodeMetadataProvider for AnimeFillerListProvider {
    fn name(&self) -> &str {
        "animefillerlist"
    }

    fn apply<'a>(
        &'a self,
        query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            if metadata.movie {
                return Ok(());
            }

            let Some(slug) = query.filler_slug.clone().or_else(|| guess_slug(metadata)) else {
                return Ok(());
            };
            let response = get(&self.client, path(&self.base, &[&slug])?).await?;

            match response.status {
                404 => Ok(()),
                _ if response.is_success() => apply_filler(
                    metadata,
                    &response.text_lossy(),
                    query.filler_slug.is_some(),
                    query.filler_offset,
                ),
                status => Err(MetadataError::Status(status)),
            }
        })
    }
}

fn guess_slug(metadata: &AnimeMetadata) -> Option<String> {
    let title = metadata
        .titles
        .get("en")
        .or_else(|| metadata.titles.get("x-jat"))?;

    let slug = title
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();

    (!slug.is_empty()).then_some(slug)
}

fn apply_filler(
    metadata: &mut AnimeMetadata,
    html: &str,
    explicit_page: bool,
    display_offset: u32,
) -> Result<(), MetadataError> {
    let document = Html::parse_document(html);
    let row = Selector::parse("tr[id^='eps-']").expect("valid row selector");
    let number = Selector::parse("td.Number").expect("valid number selector");
    let page_title = Selector::parse("h1").expect("valid heading selector");

    if !explicit_page {
        let Some(heading) = document.select(&page_title).next() else {
            return Ok(());
        };
        let heading = heading.text().collect::<String>().to_ascii_lowercase();
        let heading = heading.trim().trim_end_matches(" filler list").trim();

        if !metadata
            .titles
            .values()
            .any(|title| title.trim().eq_ignore_ascii_case(heading))
        {
            return Ok(());
        }
    }

    let mut found = false;

    for row in document.select(&row) {
        let Some(number) = row
            .select(&number)
            .next()
            .and_then(|cell| cell.text().next())
        else {
            continue;
        };
        let Ok(number) = number.trim().parse::<u32>() else {
            continue;
        };
        let filler = row.value().classes().find_map(|class| match class {
            "manga_canon" => Some(FillerKind::MangaCanon),
            "anime_canon" => Some(FillerKind::AnimeCanon),
            "mixed" => Some(FillerKind::Mixed),
            "filler" => Some(FillerKind::Filler),
            _ => None,
        });

        if let Some(filler) = filler {
            found = true;

            let code = number
                .checked_sub(display_offset)
                .map(|number| number.to_string());

            if let Some(episode) = code.and_then(|code| metadata.episodes.get_mut(&code)) {
                episode.filler = Some(filler);
            }
        }
    }

    if found {
        Ok(())
    } else {
        Err(MetadataError::FillerRowsMissing)
    }
}

pub struct AniSkipProvider {
    client: ScopedClient,
    base: String,
}

impl AniSkipProvider {
    pub fn new(client: ScopedClient, base: String) -> Self {
        Self { client, base }
    }

    pub async fn markers(&self, id: MalId, episode: u32) -> Result<Vec<Marker>, MetadataError> {
        let mut url = path(&self.base, &[&id.to_string(), &episode.to_string()])?;

        for kind in ["op", "ed", "mixed-op", "mixed-ed", "recap"] {
            url.query_pairs_mut().append_pair("types", kind);
        }
        url.query_pairs_mut().append_pair("episodeLength", "0");

        let response: Option<SkipResponse> = optional_json(get(&self.client, url).await?)?;
        let mut markers = response
            .and_then(|response| response.results)
            .unwrap_or_default()
            .into_iter()
            .filter_map(MarkerWire::marker)
            .collect::<Vec<_>>();

        markers.sort_by_key(|marker| marker.start);

        Ok(markers)
    }
}

impl EpisodeMetadataProvider for AniSkipProvider {
    fn name(&self) -> &str {
        "aniskip"
    }

    fn apply<'a>(
        &'a self,
        _query: &'a AnimeQuery,
        metadata: &'a mut AnimeMetadata,
    ) -> Pin<Box<dyn Future<Output = Result<(), MetadataError>> + Send + 'a>> {
        Box::pin(async move {
            let Some(id) = metadata.links.mal else {
                return Ok(());
            };
            let requests: Vec<_> = metadata
                .episodes
                .iter()
                .filter_map(|(code, episode)| {
                    let number = code.parse::<u32>().ok()?;
                    (number > 0 && episode.progress.is_some()).then(|| (code.clone(), number))
                })
                .collect();

            let mut responses = stream::iter(
                requests
                    .into_iter()
                    .map(|(code, number)| async move { (code, self.markers(id, number).await) }),
            )
            .buffer_unordered(6);
            let mut first_error = Ok(());

            while let Some((code, result)) = responses.next().await {
                match result {
                    Ok(markers) => {
                        metadata
                            .episodes
                            .get_mut(&code)
                            .expect("known episode")
                            .markers = markers
                    }
                    Err(error) if first_error.is_ok() => first_error = Err(error),
                    Err(_) => {}
                }
            }

            first_error
        })
    }
}

#[derive(Deserialize)]
struct SkipResponse {
    results: Option<Vec<MarkerWire>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkerWire {
    interval: Interval,
    skip_type: String,
    episode_length: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interval {
    start_time: f64,
    end_time: f64,
}

impl MarkerWire {
    fn marker(self) -> Option<Marker> {
        let kind = match self.skip_type.as_str() {
            "op" => MarkerKind::Opening,
            "ed" => MarkerKind::Ending,
            "mixed-op" => MarkerKind::MixedOpening,
            "mixed-ed" => MarkerKind::MixedEnding,
            "recap" => MarkerKind::Recap,
            _ => return None,
        };
        let start = duration(self.interval.start_time)?;
        let end = duration(self.interval.end_time)?;

        (end > start).then(|| Marker {
            kind,
            start,
            end,
            episode_length: self
                .episode_length
                .filter(|seconds| *seconds > 0.0)
                .and_then(duration),
        })
    }
}

fn duration(seconds: f64) -> Option<MediaDuration> {
    (seconds.is_finite() && seconds >= 0.0 && seconds < u64::MAX as f64 / 1000.0)
        .then(|| MediaDuration::from_millis((seconds * 1000.0).round() as u64))
}
