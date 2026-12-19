use std::collections::BTreeMap;

use akaru_servers::{
    Endpoint, MediaRequest, ServerError, ServerResult, Token, decode_json, number, scalar,
};
use akaru_types::{IdLinks, SeasonMetadata, TmdbKind};
use serde_json::Value;

use crate::{
    PlexAuth, container,
    discover::artwork_url,
    headers,
    lookup::{show_key, valid_show_key},
    rows,
};

impl PlexAuth {
    pub fn with_metadata_provider(mut self, endpoint: Endpoint) -> Self {
        self.metadata_api = endpoint;
        self
    }

    async fn provider_metadata(&self, token: &Token, request: MediaRequest) -> ServerResult<Value> {
        let response = self
            .http
            .configured_service(
                &self.metadata_api,
                &request,
                headers(&self.client, Some(token)),
            )
            .await?;

        decode_json(&response, "Plex provider metadata")
    }

    pub async fn resolve_show(&self, token: &Token, ids: &IdLinks) -> ServerResult<Option<String>> {
        if ids.tmdb.is_some_and(|key| key.kind == TmdbKind::Movie) {
            return Ok(None);
        }
        if let Some(key) = ids
            .plex_show_key
            .as_deref()
            .filter(|key| valid_show_key(key))
        {
            return Ok(Some(key.to_owned()));
        }

        let external = [
            ("tmdb", ids.tmdb.map(|key| key.id.to_string())),
            ("tvdb", ids.tvdb.map(|id| id.to_string())),
            ("imdb", ids.imdb.as_ref().map(ToString::to_string)),
        ];

        for (scheme, id) in &external {
            let Some(id) = id else {
                continue;
            };
            let guid = format!("{scheme}://{id}");
            let request = MediaRequest::get("/library/metadata/matches")
                .param("type", 2)
                .param("guid", &guid)
                .param("includeGuids", 1);
            let response = self.provider_metadata(token, request).await?;
            let candidates = rows(&container(&response)["Metadata"]);

            if let [candidate] = candidates
                && let Some(key) = verified_show(candidate, &guid, &external)
            {
                return Ok(Some(key.to_owned()));
            }
        }

        Ok(None)
    }

    pub async fn show_seasons(
        &self,
        token: &Token,
        key: &str,
    ) -> ServerResult<BTreeMap<u32, SeasonMetadata>> {
        if !valid_show_key(key) {
            return Err(ServerError::InvalidInput {
                field: "Plex show rating key",
            });
        }

        let mut seasons = BTreeMap::new();
        let mut offset = 0;

        loop {
            let request = MediaRequest::get(format!("/library/metadata/{key}/children"))
                .header("X-Plex-Container-Start", offset.to_string())
                .header("X-Plex-Container-Size", "100");
            let response = self.provider_metadata(token, request).await?;
            let data = container(&response);
            let items = rows(&data["Metadata"]);

            for item in items {
                if let Some((index, season)) = provider_season(item, token) {
                    seasons.entry(index).or_insert(season);
                }
            }

            offset += items.len() as u64;
            if items.is_empty() || number(&data["totalSize"]).is_none_or(|total| offset >= total) {
                return Ok(seasons);
            }
        }
    }
}

fn verified_show<'a>(
    item: &'a Value,
    requested: &str,
    known: &[(&str, Option<String>)],
) -> Option<&'a str> {
    let key = show_key(item["guid"].as_str()?)?;

    if item["type"].as_str().is_some_and(|kind| kind != "show")
        || item["ratingKey"].as_str().is_some_and(|id| id != key)
    {
        return None;
    }

    let mut matched = false;

    for guid in rows(&item["Guid"])
        .iter()
        .filter_map(|row| row["id"].as_str())
    {
        matched |= guid == requested;
        if let Some((scheme, value)) = guid.split_once("://")
            && known.iter().any(|(source, id)| {
                *source == scheme && id.as_deref().is_some_and(|id| id != value)
            })
        {
            return None;
        }
    }

    matched.then_some(key)
}

fn provider_season(row: &Value, token: &Token) -> Option<(u32, SeasonMetadata)> {
    if row["type"] != "season" {
        return None;
    }

    let index = u32::try_from(number(&row["index"])?).ok()?;
    let text = |field: &str| {
        scalar(&row[field])
            .filter(|value| !value.trim().is_empty() && !value.contains(token.reveal()))
    };
    let artwork = |field: &str| {
        let (url, authenticated) = artwork_url(&text(field)?)?;

        (!authenticated).then(|| url.to_string())
    };
    let air_date = text("originallyAvailableAt");
    let year = number(&row["year"])
        .and_then(|year| u16::try_from(year).ok())
        .filter(|&year| year > 0)
        .or_else(|| air_date.as_deref()?.get(..4)?.parse().ok());
    let episode_count = number(&row["leafCount"])
        .and_then(|count| u32::try_from(count).ok())
        .filter(|&count| count > 0);

    Some((
        index,
        SeasonMetadata {
            title: text("title"),
            overview: text("summary"),
            poster: artwork("thumb"),
            backdrop: artwork("art"),
            year,
            air_date,
            episode_count,
        },
    ))
}
