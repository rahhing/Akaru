use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use akaru_ids::Index;
use akaru_servers::{Hub, HubKind, Item, MediaKind, ServerFeature};
use akaru_types::IdLinks;
use futures_util::{StreamExt, stream};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{home::HUB_LIMIT, items::item_title_kind, library::all_children};
use crate::{
    Card, CollectionView, LibraryId, MediaError, ServerId, ServerItemId, TitleKey, TitleKind,
    catalog_graph::{identity, shelf_title_kind},
    context::capability,
    media::{Media, MediaProfile},
};

const HISTORY_TIMEOUT: Duration = Duration::from_secs(4);
const WATCHING_NOW: time::Duration = time::Duration::days(14);

impl MediaProfile {
    pub(super) async fn drop_superseded(&self, hubs: &mut [Hub]) {
        let shows: BTreeSet<_> = hubs
            .iter()
            .filter(|hub| resume_hub(hub.kind))
            .flat_map(|hub| hub.items.iter())
            .filter(|item| resume_point(item).is_some() && self.can_continue(item))
            .filter_map(show_of)
            .collect();

        if shows.is_empty() {
            return;
        }

        let histories: BTreeMap<_, _> = stream::iter(shows.into_iter().map(|show| async move {
            let episodes = tokio::time::timeout(HISTORY_TIMEOUT, self.show_episodes(&show))
                .await
                .ok()
                .flatten()?;

            Some((show, episodes))
        }))
        .buffer_unordered(6)
        .filter_map(std::future::ready)
        .collect()
        .await;

        for hub in hubs.iter_mut().filter(|hub| resume_hub(hub.kind)) {
            hub.items.retain(|item| {
                show_of(item)
                    .and_then(|show| histories.get(&show))
                    .is_none_or(|episodes| !superseded(item, episodes))
            });
        }
    }

    async fn show_episodes(&self, (server, show): &(ServerId, ServerItemId)) -> Option<Vec<Item>> {
        let session = self.session(server).ok()?;
        let browse = session.source.browse()?;
        let mut episodes = Vec::new();

        for child in all_children(browse, show).await.ok()? {
            match child.kind {
                MediaKind::Episode => episodes.push(child),
                MediaKind::Season => episodes.extend(all_children(browse, &child.id).await.ok()?),
                _ => {}
            }
        }

        self.ensure_current(&session).ok()?;

        Some(episodes)
    }

    pub(crate) async fn shelf_continue(
        &self,
        media: &Media,
        kind: Option<TitleKind>,
        mappings: Option<&Index>,
    ) -> Result<Vec<Card>, MediaError> {
        let mut hubs = self.home_hubs(media, None).await?;
        let now = OffsetDateTime::now_utc();

        for hub in &mut hubs {
            hub.items
                .retain(|item| is_being_watched(item, now) && self.can_continue(item));
        }

        let items = continue_items(&hubs, now)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let mut candidates = stream::iter(items.into_iter().map(|item| async move {
            let matches = match kind {
                None => true,
                Some(TitleKind::Movie) => item.kind == MediaKind::Movie,
                Some(kind) => self.continue_title_kind(&item, mappings).await == Some(kind),
            };

            matches.then_some(item)
        }))
        .buffered(4);
        let mut cards = Vec::new();

        while let Some(item) = candidates.next().await {
            if let Some(item) = item {
                let mut card = self.remember(item);

                if let Some(kind) = kind {
                    card.kind = kind;
                }

                cards.push(card);
            }
        }

        Ok(cards)
    }

    async fn continue_title_kind(
        &self,
        item: &Item,
        mappings: Option<&Index>,
    ) -> Option<TitleKind> {
        let title = match (&item.key, &item.series) {
            (TitleKey::Server { server, .. }, Some(series)) if item.kind == MediaKind::Episode => {
                let key = TitleKey::Server {
                    server: server.clone(),
                    item: series.clone(),
                };
                let cached = self.items.read().get(&key).cloned();

                if cached
                    .as_ref()
                    .is_some_and(|title| has_catalog_ids(&title.ids))
                {
                    cached?
                } else {
                    let fetched = self.continue_series(server, series).await;

                    if let Some(title) = &fetched {
                        self.remember(title.clone());
                    }

                    fetched.or(cached)?
                }
            }
            _ => item.clone(),
        };
        let key = identity(&title, &title.ids, mappings);

        Some(shelf_title_kind(item_title_kind(&title), &key))
    }

    async fn continue_series(&self, server: &ServerId, id: &ServerItemId) -> Option<Item> {
        let session = self.session(server).ok()?;
        let title = session.source.browse()?.item(id).await.ok()??;

        self.ensure_current(&session).ok()?;

        Some(title)
    }

    pub(crate) async fn library_continue(
        &self,
        media: &Media,
        server: ServerId,
        library: LibraryId,
    ) -> Result<CollectionView, MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let source = session
            .source
            .hubs()
            .ok_or_else(|| capability(&session, "library hubs"))?;
        let mut hubs = source.hubs(Some(&library), HUB_LIMIT).await?;

        let use_global = session.supports(ServerFeature::GlobalContinueWatching)
            && !hubs.iter().any(|hub| hub.kind == HubKind::ContinueWatching);

        if use_global {
            let mut global = source.hubs(None, HUB_LIMIT).await?;

            for hub in &mut global {
                hub.items
                    .retain(|item| item.library.as_ref() == Some(&library));
            }

            hubs.extend(global);
        }

        self.ensure_current(&session)?;
        self.drop_superseded(&mut hubs).await;

        let now = OffsetDateTime::now_utc();

        for hub in &mut hubs {
            hub.items.retain(|item| {
                item.library.as_ref().is_none_or(|id| id == &library)
                    && is_being_watched(item, now)
                    && self.can_continue(item)
            });
        }

        let cards = continue_items(&hubs, now)
            .into_iter()
            .map(|item| self.remember(item.clone()))
            .collect();

        Ok(CollectionView::server(
            self.scope.child(),
            cards,
            self.profile.clone(),
        ))
    }

    pub(super) fn can_continue(&self, item: &Item) -> bool {
        item.duration
            .is_none_or(|duration| duration.is_zero() || item.progress < duration)
            && !self.profile.server_resume_cleared(&item.key)
    }
}

fn last_watched(value: &str) -> Option<i128> {
    if let Ok(seconds) = value.parse::<i64>() {
        return Some(i128::from(seconds) * 1_000_000_000);
    }

    OffsetDateTime::parse(value, &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp_nanos)
}

fn resume_hub(kind: HubKind) -> bool {
    matches!(kind, HubKind::ContinueWatching | HubKind::NextUp)
}

fn show_of(item: &Item) -> Option<(ServerId, ServerItemId)> {
    match (&item.key, &item.series) {
        (TitleKey::Server { server, .. }, Some(show)) if item.kind == MediaKind::Episode => {
            Some((server.clone(), show.clone()))
        }
        _ => None,
    }
}

fn resume_point(item: &Item) -> Option<((u32, u32), i128)> {
    if item.kind != MediaKind::Episode || item.progress.is_zero() {
        return None;
    }

    Some((
        (item.season?, item.episode?),
        last_watched(item.last_played.as_deref()?)?,
    ))
}

pub(super) fn superseded(item: &Item, episodes: &[Item]) -> bool {
    let Some((place, paused_at)) = resume_point(item) else {
        return false;
    };

    episodes.iter().any(|episode| {
        episode
            .season
            .zip(episode.episode)
            .is_some_and(|later| later > place)
            && episode
                .last_played
                .as_deref()
                .and_then(last_watched)
                .is_some_and(|watched| watched > paused_at)
    })
}

pub(super) fn hub_items(hubs: &[Hub], kind: HubKind) -> Vec<&Item> {
    let mut seen = BTreeSet::new();

    hubs.iter()
        .filter(|hub| hub.kind == kind)
        .flat_map(|hub| hub.items.iter())
        .filter(|item| seen.insert(item.key.clone()))
        .collect()
}

pub(super) fn has_catalog_ids(ids: &IdLinks) -> bool {
    ids.anilist.is_some()
        || ids.mal.is_some()
        || ids.anidb.is_some()
        || ids.tvdb.is_some()
        || ids.tmdb.is_some()
        || ids.imdb.is_some()
}

fn is_being_watched(item: &Item, now: OffsetDateTime) -> bool {
    !item.progress.is_zero()
        || item
            .last_played
            .as_deref()
            .and_then(last_watched)
            .is_some_and(|watched| watched >= (now - WATCHING_NOW).unix_timestamp_nanos())
}

pub(super) fn continue_items(hubs: &[Hub], now: OffsetDateTime) -> Vec<&Item> {
    let mut items = hub_items(hubs, HubKind::ContinueWatching);

    let mut seen: BTreeSet<_> = items.iter().map(|item| item.key.clone()).collect();

    items.extend(
        hub_items(hubs, HubKind::NextUp)
            .into_iter()
            .filter(|item| is_being_watched(item, now) && seen.insert(item.key.clone())),
    );

    let mut series = BTreeSet::new();

    items.retain(|item| match (&item.key, &item.series, item.kind) {
        (TitleKey::Server { server, .. }, Some(show), MediaKind::Episode) => {
            series.insert((server, show))
        }
        _ => true,
    });
    items.sort_by_cached_key(|item| {
        std::cmp::Reverse(item.last_played.as_deref().and_then(last_watched))
    });

    let mut unique = Vec::new();

    for item in items {
        if !unique.iter().any(|other| same_continue_title(item, other)) {
            unique.push(item);
        }
    }

    unique
}

pub(super) fn next_items<'a>(hubs: &'a [Hub], continuing: &[&Item]) -> Vec<&'a Item> {
    hub_items(hubs, HubKind::NextUp)
        .into_iter()
        .filter(|item| {
            !continuing
                .iter()
                .any(|other| same_continue_title(item, other))
        })
        .collect()
}

pub(super) fn same_continue_title(item: &Item, other: &&Item) -> bool {
    if item.kind != other.kind {
        return false;
    }

    if let (
        TitleKey::Server { server, .. },
        TitleKey::Server {
            server: other_server,
            ..
        },
    ) = (&item.key, &other.key)
        && server == other_server
        && item.series.is_some()
        && item.series == other.series
    {
        return true;
    }

    let (a, b) = (&item.ids, &other.ids);

    fn agrees<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> Option<bool> {
        Some(a.as_ref()? == b.as_ref()?)
    }

    let mut matched = false;

    for equal in [
        agrees(&a.imdb, &b.imdb),
        agrees(&a.tmdb, &b.tmdb),
        agrees(&a.tvdb, &b.tvdb),
        agrees(&a.anidb, &b.anidb),
        agrees(&a.mal, &b.mal),
        agrees(&a.anilist, &b.anilist),
    ]
    .into_iter()
    .flatten()
    {
        if !equal {
            return false;
        }
        matched = true;
    }
    matched
}
