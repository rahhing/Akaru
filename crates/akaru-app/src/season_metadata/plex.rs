use std::collections::BTreeMap;

use akaru_store::{Record, StoreError, TableSpec};
use akaru_types::{IdLinks, SeasonMetadata, Timestamp, TmdbKind};
use serde::{Deserialize, Serialize};

use super::is_current;
use crate::App;

type ShowIds<'a> = (u32, u32, &'a str);
type Seasons = BTreeMap<u32, SeasonMetadata>;

const SHOW_KEYS: TableSpec<ShowIds<'static>, CachedShow> =
    TableSpec::new("plex_provider_show_keys");
const SEASONS: TableSpec<&str, CachedSeasons> = TableSpec::new("plex_provider_seasons");

#[derive(Deserialize, Serialize)]
struct CachedShow {
    key: String,
    fetched_at: Timestamp,
}

impl Record for CachedShow {}

#[derive(Deserialize, Serialize)]
struct CachedSeasons {
    seasons: Seasons,
    fetched_at: Timestamp,
}

impl Record for CachedSeasons {}

impl App {
    pub(super) async fn load_plex_seasons(
        &self,
        links: &IdLinks,
        offline: bool,
    ) -> Option<Seasons> {
        let ids = (
            links.tmdb.map_or(0, |key| key.id),
            links.tvdb.map_or(0, |id| id.get()),
            links.imdb.as_ref().map_or("", |id| id.as_str()),
        );

        if links.tmdb.is_some_and(|key| key.kind == TmdbKind::Movie)
            || (links.plex_show_key.is_none() && ids == (0, 0, ""))
        {
            return None;
        }

        let (media, profile) = self.media_profile().ok()?;

        let token = media
            .plex_discover_token(&profile.profile.profile().id)
            .ok()??;
        let key = links
            .plex_show_key
            .clone()
            .or_else(|| self.cached_show_key(ids, offline));
        let key = match key {
            Some(key) => key,
            None if offline => return None,
            None => {
                let plex = media.plex_auth(&profile.scope).await.ok()?;
                let key = plex.resolve_show(&token, links).await.ok()??;

                let _ = self.persist_show_key(ids, &key);

                key
            }
        };

        if let Some(record) = self.cached_plex_seasons(&key)
            && (offline || is_current(record.fetched_at))
        {
            return Some(record.seasons);
        }
        if offline {
            return None;
        }

        let plex = media.plex_auth(&profile.scope).await.ok()?;
        let seasons = plex.show_seasons(&token, &key).await.ok()?;

        if seasons.is_empty() {
            return None;
        }

        let record = CachedSeasons {
            seasons,
            fetched_at: Timestamp::now(),
        };
        let _ = self.persist_plex_seasons(&key, &record);

        Some(record.seasons)
    }

    fn cached_show_key(&self, ids: ShowIds<'_>, offline: bool) -> Option<String> {
        let transaction = self.scope.store().read().ok()?;
        let cached = transaction
            .open_if_exists(&SHOW_KEYS)
            .ok()??
            .get(ids)
            .ok()??;

        (offline || is_current(cached.fetched_at)).then_some(cached.key)
    }

    fn persist_show_key(&self, ids: ShowIds<'_>, key: &str) -> Result<(), StoreError> {
        let transaction = self.scope.store().write()?;
        let record = CachedShow {
            key: key.to_owned(),
            fetched_at: Timestamp::now(),
        };

        transaction.open(&SHOW_KEYS)?.insert(ids, &record)?;
        transaction.commit()
    }

    fn cached_plex_seasons(&self, key: &str) -> Option<CachedSeasons> {
        let transaction = self.scope.store().read().ok()?;

        transaction.open_if_exists(&SEASONS).ok()??.get(key).ok()?
    }

    fn persist_plex_seasons(&self, key: &str, record: &CachedSeasons) -> Result<(), StoreError> {
        let transaction = self.scope.store().write()?;

        transaction.open(&SEASONS)?.insert(key, record)?;
        transaction.commit()
    }
}
