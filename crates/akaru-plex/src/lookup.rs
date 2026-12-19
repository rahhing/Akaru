use std::collections::BTreeSet;

use akaru_servers::{
    ExternalIds, ExternalLookup, IdLinks, Item, MediaKind, MediaRequest, RequestMode, ServerResult,
    number, scalar,
};
use akaru_types::{AniDbId, ImdbId, MalId, ServerItemId, TmdbKey, TmdbKind, TvdbId};
use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use crate::{
    PlexClient,
    browse::{map_item, type_id},
    container, rows,
};

pub(crate) fn ids_from(row: &Value, kind: MediaKind) -> IdLinks {
    let mut ids = modern_ids(row, kind);

    if let Some(guid) = row["guid"].as_str() {
        if kind == MediaKind::Series {
            ids.plex_show_key = show_key(guid).map(str::to_owned);
        }
        parse_guid(guid, kind, &mut ids);
    }

    ids
}

pub(crate) fn show_key(guid: &str) -> Option<&str> {
    let key = guid.strip_prefix("plex://show/")?;

    valid_show_key(key).then_some(key)
}

pub(crate) fn valid_show_key(key: &str) -> bool {
    key.len() == 24 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn modern_ids(row: &Value, kind: MediaKind) -> IdLinks {
    let mut ids = IdLinks::default();

    for guid in rows(&row["Guid"])
        .iter()
        .filter_map(|row| row["id"].as_str())
    {
        parse_guid(guid, kind, &mut ids);
    }

    ids
}

fn parse_guid(guid: &str, kind: MediaKind, ids: &mut IdLinks) {
    let Ok(url) = Url::parse(guid) else {
        return;
    };

    let Some(host) = url.host_str().filter(|_| url.path().is_empty()) else {
        return;
    };
    let host = host.to_ascii_lowercase();
    let (source, id, bare_imdb) = match url.scheme() {
        "imdb" | "com.plexapp.agents.imdb" => ("imdb", host.as_str(), false),
        "tmdb" | "com.plexapp.agents.themoviedb" => ("tmdb", host.as_str(), false),
        "tvdb" | "com.plexapp.agents.thetvdb" => ("tvdb", host.as_str(), false),
        "anidb" => ("anidb", host.as_str(), false),
        "mal" | "myanimelist" => ("mal", host.as_str(), false),
        "com.plexapp.agents.hama" => {
            let Some((source, id)) = host.split_once('-') else {
                return;
            };
            let source = if matches!(
                source,
                "tvdb2" | "tvdb3" | "tvdb4" | "tvdb5" | "tvdb6" | "tvdb7" | "tvdb8" | "tvdb9"
            ) {
                "tvdb"
            } else {
                source
            };

            (source, id, true)
        }
        _ => return,
    };

    if source == "imdb" {
        if let Some(digits) = id.strip_prefix("tt").or_else(|| bare_imdb.then_some(id))
            && !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
        {
            ids.imdb
                .get_or_insert_with(|| ImdbId::new(format!("tt{digits}")));
        }

        return;
    }

    let Some(value) = id
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| id.parse::<u32>().ok())
        .flatten()
    else {
        return;
    };

    match source {
        "tmdb" | "tsdb" => {
            ids.tmdb.get_or_insert(TmdbKey {
                kind: if kind == MediaKind::Movie {
                    TmdbKind::Movie
                } else {
                    TmdbKind::Tv
                },
                id: value,
            });
        }
        "tvdb" => {
            ids.tvdb.get_or_insert(TvdbId::new(value));
        }
        "anidb" => {
            ids.anidb.get_or_insert(AniDbId::new(value));
        }
        "mal" => {
            ids.mal.get_or_insert(MalId::new(value));
        }
        _ => {}
    }
}

fn prefixes(ids: &IdLinks) -> Vec<String> {
    let mut out = Vec::new();

    if let Some(id) = &ids.imdb {
        out.extend([
            format!("com.plexapp.agents.imdb://{id}?"),
            format!("com.plexapp.agents.hama://imdb-{id}?"),
        ]);
    }
    if let Some(id) = ids.tmdb {
        let id = id.id;

        out.extend([
            format!("com.plexapp.agents.themoviedb://{id}?"),
            format!("com.plexapp.agents.hama://tmdb-{id}?"),
            format!("com.plexapp.agents.hama://tsdb-{id}?"),
        ]);
    }
    if let Some(id) = ids.tvdb {
        out.extend([
            format!("com.plexapp.agents.thetvdb://{id}?"),
            format!("com.plexapp.agents.hama://tvdb-{id}?"),
        ]);
        out.extend((2..=9).map(|mode| format!("com.plexapp.agents.hama://tvdb{mode}-{id}?")));
    }
    if let Some(id) = ids.anidb {
        out.push(format!("com.plexapp.agents.hama://anidb-{id}?"));
    }

    out
}

fn intersects(a: &IdLinks, b: &IdLinks) -> bool {
    (a.imdb.is_some() && a.imdb == b.imdb)
        || (a.tmdb.is_some() && a.tmdb == b.tmdb)
        || (a.tvdb.is_some() && a.tvdb == b.tvdb)
        || (a.anidb.is_some() && a.anidb == b.anidb)
}

#[async_trait]
impl ExternalIds for PlexClient {
    async fn ids_for(&self, item: &ServerItemId) -> ServerResult<Option<IdLinks>> {
        Ok(self
            .metadata(item, false)
            .await?
            .map(|row| ids_from(&row, crate::browse::kind(&row["type"]))))
    }

    async fn find_matches(&self, lookup: &ExternalLookup<'_>) -> ServerResult<Vec<Item>> {
        let kind = lookup.kind;

        if !matches!(kind, MediaKind::Movie | MediaKind::Series) {
            return Ok(Vec::new());
        }

        let native = lookup
            .plex_guid
            .filter(|guid| guid.starts_with("plex://") && !guid.contains(','));
        let mut guids = prefixes(lookup.ids);

        let lookup_titles = !guids.is_empty();

        guids.extend(native.map(str::to_owned));

        if guids.is_empty() {
            return Ok(Vec::new());
        }

        let request = MediaRequest::get("/library/all")
            .mode(RequestMode::HubRead)
            .param("type", type_id(kind).unwrap())
            .param("includeGuids", 1)
            .param("guid", guids.join(","));
        let response = self.connection.json(request, "Plex GUID lookup").await?;
        let mut candidates = rows(&container(&response)["Metadata"]).to_vec();
        let mut used_titles = BTreeSet::new();

        if lookup_titles {
            let (requested, search_type) = if kind == MediaKind::Movie {
                ("movie", "movies")
            } else {
                ("show", "tv")
            };

            for title in lookup
                .titles
                .iter()
                .map(|title| title.trim())
                .filter(|title| !title.is_empty() && used_titles.insert(*title))
            {
                let request = MediaRequest::get("/hubs/search")
                    .mode(RequestMode::HubRead)
                    .param("query", title)
                    .param("searchTypes", search_type)
                    .param("includeGuids", 1)
                    .param("limit", 50);
                let search = self.connection.json(request, "Plex title lookup").await?;

                candidates.extend(
                    rows(&container(&search)["Hub"])
                        .iter()
                        .filter(|hub| hub["type"].as_str() == Some(requested))
                        .flat_map(|hub| rows(&hub["Metadata"]).iter().cloned()),
                );
            }
        }

        let mut seen = BTreeSet::new();
        let mut matched = candidates
            .iter()
            .filter_map(|row| {
                let item = map_item(self.connection.id(), row, kind)?;

                (item.kind == kind).then_some((match_rank(row, lookup, native)?, item))
            })
            .collect::<Vec<_>>();

        matched.sort_by_key(|(rank, _)| *rank);

        let mut items: Vec<_> = matched
            .into_iter()
            .map(|(_, item)| item)
            .filter(|item| seen.insert(item.id.clone()))
            .collect();

        if kind == MediaKind::Series
            && !items.is_empty()
            && let Some(season) = lookup
                .season
                .and_then(|season| season.agreed())
                .filter(|season| *season > 1)
        {
            self.filter_season(&mut items, season).await?;
        }

        Ok(items)
    }
}

impl PlexClient {
    async fn filter_season(&self, items: &mut Vec<Item>, season: u32) -> ServerResult<()> {
        let keys = items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let request = MediaRequest::get("/library/all")
            .mode(RequestMode::HubRead)
            .param("type", 3)
            .param("show.id", keys)
            .param("season.index", season);
        let found = self.connection.json(request, "Plex season lookup").await?;
        let parents: BTreeSet<_> = rows(&container(&found)["Metadata"])
            .iter()
            .filter(|row| number(&row["index"]).is_none_or(|index| index == u64::from(season)))
            .filter_map(|row| scalar(&row["parentRatingKey"]))
            .map(ServerItemId::new)
            .collect();

        items.retain(|item| parents.contains(&item.id));

        Ok(())
    }
}

fn match_rank(row: &Value, lookup: &ExternalLookup<'_>, native: Option<&str>) -> Option<u8> {
    let guid = row["guid"].as_str();

    if native.is_some() && guid == native {
        return Some(0);
    }

    if intersects(lookup.ids, &modern_ids(row, lookup.kind)) {
        return Some(1);
    }

    let mut legacy = IdLinks::default();

    if let Some(guid) = guid {
        parse_guid(guid, lookup.kind, &mut legacy);
    }

    intersects(lookup.ids, &legacy).then_some(2)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_native_show_guid_supplies_a_provider_key() {
        let row = json!({"guid": "plex://show/0123456789abcdef01234567"});
        let ids = ids_from(&row, MediaKind::Series);

        assert_eq!(
            ids.plex_show_key.as_deref(),
            Some("0123456789abcdef01234567")
        );
        assert_eq!(ids_from(&row, MediaKind::Movie).plex_show_key, None);
        assert_eq!(show_key("plex://season/0123456789abcdef01234567"), None);
        assert_eq!(
            show_key("plex://show/0123456789abcdef01234567?token=x"),
            None
        );
    }
}
