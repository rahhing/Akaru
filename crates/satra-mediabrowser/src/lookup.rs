use std::collections::BTreeSet;

use async_trait::async_trait;
use satra_servers::{
    ExternalIds, ExternalLookup, IdLinks, Item, MediaKind, RequestMode, ServerError, ServerResult,
    number, scalar,
};
use satra_types::{AniDbId, ImdbId, MalId, ServerItemId, TmdbKey, TmdbKind, TvdbId};
use serde_json::Value;

use crate::{
    MediaBrowserClient,
    browse::{kind, map_item, wire_items, wire_kind},
};

pub(crate) fn ids_from(row: &Value, kind: MediaKind) -> IdLinks {
    let mut ids = IdLinks::default();

    if let Some(providers) = row["ProviderIds"].as_object() {
        for (provider, id) in providers {
            let Some(id) = scalar(id) else {
                continue;
            };
            let numeric = id.parse::<u32>().ok();
            let provider = provider.to_ascii_lowercase();

            match provider.as_str() {
                "imdb" => {
                    let id = id.to_ascii_lowercase();

                    if id.strip_prefix("tt").is_some_and(|digits| {
                        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
                    }) {
                        ids.imdb = Some(ImdbId::new(id));
                    }
                }
                "tvdb" => ids.tvdb = numeric.map(TvdbId::new),
                "mal" | "myanimelist" => ids.mal = numeric.map(MalId::new),
                "anidb" => ids.anidb = numeric.map(AniDbId::new),
                "tmdb" => {
                    ids.tmdb = numeric.map(|id| TmdbKey {
                        id,
                        kind: if kind == MediaKind::Movie {
                            TmdbKind::Movie
                        } else {
                            TmdbKind::Tv
                        },
                    })
                }
                _ => {}
            }
        }
    }

    ids
}

fn matches_ids(ids: &IdLinks, item: &Item) -> bool {
    (ids.imdb.is_some() && ids.imdb == item.ids.imdb)
        || (ids.tmdb.is_some() && ids.tmdb == item.ids.tmdb)
        || (ids.tvdb.is_some() && ids.tvdb == item.ids.tvdb)
        || (ids.anidb.is_some() && ids.anidb == item.ids.anidb)
}

#[async_trait]
impl ExternalIds for MediaBrowserClient {
    async fn ids_for(&self, item: &ServerItemId) -> ServerResult<Option<IdLinks>> {
        Ok(self
            .item_wire(item)
            .await?
            .map(|row| ids_from(&row, kind(&row["Type"]))))
    }

    async fn find_matches(&self, lookup: &ExternalLookup<'_>) -> ServerResult<Vec<Item>> {
        let ids = lookup.ids;
        let kind = lookup.kind;

        if !matches!(kind, MediaKind::Movie | MediaKind::Series)
            || (ids.imdb.is_none()
                && ids.tmdb.is_none()
                && ids.tvdb.is_none()
                && ids.anidb.is_none())
        {
            return Ok(Vec::new());
        }

        let years = lookup
            .year
            .filter(|_| !lookup.season.is_some_and(|season| season.is_sequel()))
            .map(|year| {
                format!(
                    "{},{year},{}",
                    year.saturating_sub(1),
                    year.saturating_add(1)
                )
            });
        let mut seen = BTreeSet::new();
        let mut used_titles = BTreeSet::new();
        let mut matches = Vec::new();

        for title in lookup.titles.iter().map(|title| title.trim()) {
            if title.is_empty() || !used_titles.insert(title) {
                continue;
            }

            let mut request = self
                .item_query("/Items")
                .param("SearchTerm", title)
                .param("Recursive", true)
                .param("IncludeItemTypes", wire_kind(kind).unwrap())
                .param("Limit", 50)
                .mode(RequestMode::HubRead);

            if used_titles.len() == 1
                && let Some(years) = &years
            {
                request = request.param("Years", years);
            }

            let result = self
                .connection
                .json(request, "MediaBrowser external ID lookup")
                .await?;

            matches.extend(
                wire_items(&result)
                    .iter()
                    .filter_map(|row| map_item(self, row))
                    .filter(|item| {
                        item.kind == kind && matches_ids(ids, item) && seen.insert(item.id.clone())
                    }),
            );
        }

        if kind == MediaKind::Series
            && !matches.is_empty()
            && let Some(season) = lookup
                .season
                .and_then(|season| season.agreed())
                .filter(|season| *season > 1)
        {
            self.filter_season(&mut matches, season).await?;
        }

        Ok(matches)
    }
}

impl MediaBrowserClient {
    async fn filter_season(&self, matches: &mut Vec<Item>, season: u32) -> ServerResult<()> {
        const PAGE_SIZE: u64 = 200;
        const MAX_PAGES: u64 = 8;

        let mut offset = 0_u64;
        let mut present = BTreeSet::new();
        let requested: BTreeSet<_> = matches.iter().map(|item| item.id.as_str()).collect();

        for _ in 0..MAX_PAGES {
            let request = self
                .user_request("/Items")
                .param("IncludeItemTypes", "Season")
                .param("Recursive", true)
                .param("MinIndexNumber", season)
                .param("Fields", "ParentId")
                .param("EnableTotalRecordCount", true)
                .param("StartIndex", offset)
                .param("Limit", PAGE_SIZE)
                .mode(RequestMode::HubRead);
            let body = self
                .connection
                .json(request, "MediaBrowser season lookup")
                .await?;

            if !body.is_array() && !body["Items"].is_array() {
                return Err(ServerError::InvalidPayload {
                    resource: "MediaBrowser season lookup",
                });
            }

            let rows = wire_items(&body);
            let count = rows.len() as u64;

            present.extend(
                rows.iter()
                    .filter(|row| number(&row["IndexNumber"]) == Some(u64::from(season)))
                    .filter_map(|row| scalar(&row["SeriesId"]).or_else(|| scalar(&row["ParentId"])))
                    .filter(|id| requested.contains(id.as_str())),
            );

            if requested.len() == present.len() {
                return Ok(());
            }

            offset = offset.saturating_add(count);

            if count == 0
                || number(&body["TotalRecordCount"])
                    .map_or(count < PAGE_SIZE, |total| offset >= total)
            {
                matches.retain(|item| present.contains(item.id.as_str()));
                return Ok(());
            }
        }

        Ok(())
    }
}
