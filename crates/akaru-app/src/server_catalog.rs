use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use akaru_ids::Index;
use akaru_servers::{
    BrowseQuery, Hub, HubKind, Item, MediaKind, Page, PageRequest, ServerSession, SortBy,
    duration_millis,
};
use akaru_types::{IdLinks, SeasonMetadata};
use futures_util::{StreamExt, stream};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    ArtworkSet, Availability, Card, CatalogRail, CollectionView, EpisodeCard, EpisodeRef, HomeView,
    LibraryId, MediaDuration, MediaError, Progress, RailKind, SeriesEpisode, ServerBackend,
    ServerId, ServerItemId, TitleKey, TitleKind, TitleView, View,
    catalog::{RemotePage, apply_server_watch},
    catalog_graph::{identity, shelf_title_kind},
    media::{Media, MediaProfile},
    season_metadata::server_item_season_metadata,
};

const HUB_LIMIT: u32 = 24;
const CHILD_PAGE_SIZE: u32 = 100;
const HISTORY_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerLibraryKind {
    Movies,
    Shows,
    Mixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerLibrary {
    pub server: ServerId,
    pub id: LibraryId,
    pub name: String,
    pub kind: ServerLibraryKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerLibrarySort {
    #[default]
    CatalogOrder,
    Title,
    Newest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerLibraryQuery {
    pub page_size: Option<u32>,
    pub kind: Option<ServerLibraryKind>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub watched: Option<bool>,
    pub sort: ServerLibrarySort,
}

#[derive(Clone)]
pub struct ServerTitleView {
    pub title: TitleView,
    pub seasons: View<ServerSeason>,
}

#[derive(Clone)]
pub struct ServerSeason {
    pub key: TitleKey,
    pub number: Option<u32>,
    pub name: String,
    pub metadata: SeasonMetadata,
    pub episodes: View<EpisodeCard>,
}

impl crate::App {
    /// Resolve a spotlight to its series, without loading every season and episode.
    pub fn cached_spotlight_title(&self, key: &TitleKey) -> Option<(Card, String)> {
        let (_, profile) = self.media_profile().ok()?;
        let items = profile.items.read();
        let item = items.get(key)?;

        let item = if item.kind == MediaKind::Episode {
            let TitleKey::Server { server, .. } = key else {
                return None;
            };
            let get = |id: &ServerItemId| {
                items.get(&TitleKey::Server {
                    server: server.clone(),
                    item: id.clone(),
                })
            };
            episode_parent_ids(item, &item.id)
                .filter_map(get)
                .find_map(|parent| match parent.kind {
                    MediaKind::Series => Some(parent),
                    MediaKind::Season => episode_parent_ids(parent, &item.id)
                        .filter_map(get)
                        .find(|show| show.kind == MediaKind::Series),
                    _ => None,
                })?
        } else {
            item
        };
        Some((item_card(item), item.overview.clone().unwrap_or_default()))
    }

    pub async fn load_spotlight_title(&self, key: TitleKey) -> Option<(Card, String)> {
        if let Some(title) = self.cached_spotlight_title(&key) {
            return Some(title);
        }

        let TitleKey::Server { server, .. } = &key else {
            return None;
        };
        let (_, profile) = self.media_profile().ok()?;
        let episode = profile.items.read().get(&key).cloned()?;

        if episode.kind != MediaKind::Episode {
            return None;
        }

        let session = profile.session(server).ok()?;
        let series = episode_series(session.source.browse()?, &episode)
            .await
            .ok()??;

        profile.ensure_current(&session).ok()?;

        let overview = series.overview.clone().unwrap_or_default();
        Some((profile.remember(series), overview))
    }
}

impl MediaProfile {
    pub(crate) fn home_view(&self) -> HomeView {
        let collection =
            || CollectionView::server(self.scope.child(), Vec::new(), self.profile.clone());
        let hero = collection();
        let continue_watching = collection();
        let trending = collection();

        let rails = [
            (
                RailKind::ContinueWatching,
                "Continue Watching",
                continue_watching.clone(),
            ),
            (RailKind::OnDeck, "Next Up", collection()),
            (RailKind::RecentlyAdded, "Recently Added", collection()),
        ]
        .into_iter()
        .map(|(kind, title, cards)| CatalogRail {
            kind,
            title: title.into(),
            cards,
        })
        .collect();

        HomeView {
            hero,
            continue_watching,
            trending,
            aired_recently: View::new(self.scope.child(), []),
            rails,
            genres: Vec::new(),
            layout: self.profile.settings().home,
        }
    }

    pub(crate) async fn fill_home(
        &self,
        media: &Media,
        server: Option<ServerId>,
        hero: CollectionView,
        rails: Vec<CatalogRail>,
    ) -> Result<(), MediaError> {
        let mixed = server.is_none();
        let mut hubs = self.home_hubs(media, server).await?;

        for hub in &mut hubs {
            if matches!(hub.kind, HubKind::ContinueWatching | HubKind::NextUp) {
                hub.items.retain(|item| self.can_continue(item));
            }
        }

        let mut hero_cards = Vec::new();
        let continuing = continue_items(&hubs);

        for rail in rails {
            let items = match rail.kind {
                RailKind::ContinueWatching => continuing.clone(),
                RailKind::OnDeck => next_items(&hubs, &continuing),
                RailKind::RecentlyAdded => hub_items(&hubs, HubKind::Latest),
                _ => continue,
            };

            let mut cards = Vec::<Card>::new();
            let mut winners = std::collections::BTreeMap::<TitleKey, usize>::new();

            for item in items {
                let card = self.remember(item.clone());
                // Leave on-deck and continue-watching rows source-specific:
                // each episode owns its playback position.
                if mixed
                    && rail.kind == RailKind::RecentlyAdded
                    && matches!(item.kind, MediaKind::Movie | MediaKind::Series)
                {
                    let key = identity(item, &item.ids, None);

                    if let Some(&first) = winners.get(&key) {
                        crate::catalog_graph::extend_sources(
                            &mut cards[first].playable_sources,
                            card.playable_sources,
                        );
                        continue;
                    }
                    winners.insert(key, cards.len());
                }
                cards.push(card);
            }

            if rail.kind == RailKind::RecentlyAdded {
                hero_cards.extend(cards.iter().take(6).cloned());
            }

            rail.cards.replace(cards);
        }

        hero.replace(hero_cards);

        Ok(())
    }

    async fn home_hubs(
        &self,
        media: &Media,
        server: Option<ServerId>,
    ) -> Result<Vec<Hub>, MediaError> {
        if media.downloads.is_offline_mode() {
            return Ok(Vec::new());
        }
        self.restore(media).await?;
        if media.downloads.is_offline_mode() {
            return Ok(Vec::new());
        }

        let sessions = match server {
            Some(server) => vec![self.session(&server)?],
            None => self.sessions(),
        };
        let mut work = stream::iter(sessions.into_iter().map(|session| async move {
            let hubs = session
                .source
                .hubs()
                .ok_or_else(|| capability(&session, "home hubs"))?;

            if media.downloads.is_offline_mode() {
                return Ok(Vec::new());
            }

            let rows = hubs.hubs(None, HUB_LIMIT).await?;

            self.ensure_current(&session)?;
            Ok::<_, MediaError>(rows)
        }))
        .buffered(4);
        let mut hubs = Vec::new();
        let mut error = None;
        let mut any_success = false;

        while let Some(result) = work.next().await {
            match result {
                Ok(found) => {
                    any_success = true;
                    hubs.extend(found);
                }
                Err(failure) => {
                    error.get_or_insert(failure);
                }
            }
        }

        if let Some(error) = error.filter(|_| !any_success) {
            return Err(error);
        }

        self.drop_superseded(&mut hubs).await;

        Ok(hubs)
    }

    async fn drop_superseded(&self, hubs: &mut [Hub]) {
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

        for hub in &mut hubs {
            hub.items.retain(|item| self.in_progress(item));
        }

        let items = continue_items(&hubs)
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

        let use_global = session.source.profile().backend == ServerBackend::Plex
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

        for hub in &mut hubs {
            hub.items.retain(|item| {
                item.library.as_ref().is_none_or(|id| id == &library) && self.in_progress(item)
            });
        }

        let cards = continue_items(&hubs)
            .into_iter()
            .map(|item| self.remember(item.clone()))
            .collect();

        Ok(CollectionView::server(
            self.scope.child(),
            cards,
            self.profile.clone(),
        ))
    }

    fn in_progress(&self, item: &Item) -> bool {
        !item.progress.is_zero() && self.can_continue(item)
    }

    fn can_continue(&self, item: &Item) -> bool {
        item.duration
            .is_none_or(|duration| duration.is_zero() || item.progress < duration)
            && !self.profile.server_resume_cleared(&item.key)
    }

    pub(crate) async fn libraries(
        &self,
        media: &Media,
        server: ServerId,
    ) -> Result<Vec<ServerLibrary>, MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(&session, "libraries"))?;
        let libraries = browse.libraries().await?;

        Ok(libraries
            .into_iter()
            .map(|library| ServerLibrary {
                server: server.clone(),
                id: library.id,
                name: library.name,
                kind: match library.kind {
                    MediaKind::Movie => ServerLibraryKind::Movies,
                    MediaKind::Series => ServerLibraryKind::Shows,
                    _ => ServerLibraryKind::Mixed,
                },
            })
            .collect())
    }

    pub(crate) async fn library_cover_candidates(
        &self,
        media: &Media,
        server: ServerId,
        library: LibraryId,
    ) -> Result<(Vec<Card>, Option<usize>), MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let query = BrowseQuery {
            page: PageRequest {
                offset: 0,
                limit: 24,
            },
            sort: Some(SortBy::Random),
            ..Default::default()
        };

        let page = self.library_page(&session, &library, query).await?;

        self.ensure_current(&session)?;
        Ok((
            page.cards,
            page.total.and_then(|total| usize::try_from(total).ok()),
        ))
    }

    pub(crate) async fn library(
        self: &Arc<Self>,
        media: &Media,
        server: ServerId,
        library: LibraryId,
        settings: ServerLibraryQuery,
    ) -> Result<CollectionView, MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let limit = settings.page_size.unwrap_or(48).clamp(1, 200);
        let query = BrowseQuery {
            page: PageRequest { offset: 0, limit },
            kind: match settings.kind {
                Some(ServerLibraryKind::Movies) => Some(MediaKind::Movie),
                Some(ServerLibraryKind::Shows) => Some(MediaKind::Series),
                _ => None,
            },
            genre: settings.genre,
            year: settings.year,
            watched: settings.watched,
            sort: match settings.sort {
                ServerLibrarySort::Title => Some(SortBy::Name),
                ServerLibrarySort::Newest => Some(SortBy::DateAdded),
                _ => None,
            },
            descending: settings.sort == ServerLibrarySort::Newest,
        };

        let first = self.library_page(&session, &library, query.clone()).await?;
        let owner = Arc::downgrade(self);
        let session = Arc::downgrade(&session);

        Ok(CollectionView::paged(
            self.scope.child(),
            first,
            self.profile.clone(),
            Arc::new(move |offset| {
                let owner = owner.clone();
                let session = session.clone();
                let library = library.clone();
                let mut query = query.clone();

                query.page.offset = offset;

                Box::pin(async move {
                    let owner = owner.upgrade().ok_or(crate::ScopeClosed)?;
                    let session = session.upgrade().ok_or(MediaError::ConnectionChanged)?;

                    owner.ensure_current(&session)?;
                    owner.library_page(&session, &library, query).await
                })
            }),
        ))
    }

    async fn library_page(
        &self,
        session: &ServerSession,
        library: &LibraryId,
        query: BrowseQuery,
    ) -> Result<RemotePage, MediaError> {
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(session, "library browsing"))?;
        let page = browse.library_items(library, &query).await?;
        let next = next_offset(query.page, &page);
        let cards = page
            .items
            .into_iter()
            .map(|item| self.remember(item))
            .collect();

        Ok(RemotePage {
            cards,
            next,
            total: page.total,
        })
    }

    pub(crate) async fn title(
        &self,
        media: &Media,
        key: TitleKey,
        resolve_episode: bool,
    ) -> Result<ServerTitleView, MediaError> {
        self.restore(media).await?;

        let (session, id) = self.target(&key)?;
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(&session, "title metadata"))?;

        let mut item = browse
            .item(&id)
            .await?
            .ok_or_else(|| MediaError::UnknownTitle(key.clone()))?;

        let (key, item) = if resolve_episode && item.kind == MediaKind::Episode {
            self.enrich_episode_parent(&mut item);
            self.remember(item.clone());

            let series = episode_series(browse, &item)
                .await?
                .ok_or(MediaError::EpisodeSeriesUnavailable)?;
            (series.key.clone(), series)
        } else {
            (key, item)
        };
        let mut episodes = Vec::new();
        let mut seasons = Vec::new();

        match item.kind {
            MediaKind::Series => {
                let children = all_children(browse, &item.id).await?;

                for child in children {
                    match child.kind {
                        MediaKind::Season => {
                            let children = all_children(browse, &child.id).await?;
                            let cards = children
                                .into_iter()
                                .filter(|item| item.kind == MediaKind::Episode)
                                .map(|item| self.remember_episode(item, &key, MediaKind::Series))
                                .collect::<Vec<_>>();

                            let metadata =
                                server_item_season_metadata(Some(&item), &child, cards.len());

                            episodes.extend(cards.iter().cloned());
                            seasons.push(ServerSeason {
                                key: child.key.clone(),
                                number: child.season,
                                name: child.title.clone(),
                                metadata,
                                episodes: View::new(self.scope.child(), cards),
                            });

                            self.remember(child);
                        }
                        MediaKind::Episode => {
                            episodes.push(self.remember_episode(child, &key, MediaKind::Series))
                        }
                        _ => {}
                    }
                }
            }
            MediaKind::Season => {
                let children = all_children(browse, &item.id).await?;

                episodes.extend(
                    children
                        .into_iter()
                        .filter(|item| item.kind == MediaKind::Episode)
                        .map(|item| self.remember_episode(item, &key, MediaKind::Season)),
                );
            }
            _ => {}
        }

        let overview = item.overview.clone().unwrap_or_default();
        let mut card = self.remember(item);

        card.episode_count = episodes.len().try_into().unwrap_or(u32::MAX);

        Ok(ServerTitleView {
            title: TitleView {
                card,
                overview,
                episodes: View::new(self.scope.child(), episodes),
            },
            seasons: View::new(self.scope.child(), seasons),
        })
    }

    pub(crate) async fn watch(
        &self,
        media: &Media,
        key: TitleKey,
        watched: bool,
    ) -> Result<(), MediaError> {
        self.restore(media).await?;

        let (session, item) = self.target(&key)?;

        self.set_server_watch(&session, key, &item, watched).await
    }

    pub(crate) async fn set_server_watch(
        &self,
        session: &Arc<ServerSession>,
        key: TitleKey,
        item: &ServerItemId,
        watched: bool,
    ) -> Result<(), MediaError> {
        self.ensure_current(session)?;

        let watch = session
            .source
            .watch_state()
            .ok_or_else(|| capability(session, "watch state"))?;

        watch.set_watched(item, watched).await?;

        self.ensure_current(session)?;
        self.record_watch(key, watched);

        Ok(())
    }

    pub(crate) fn ensure_current(&self, session: &Arc<ServerSession>) -> Result<(), MediaError> {
        if self
            .session(&session.id)
            .is_ok_and(|current| Arc::ptr_eq(&current, session))
        {
            return Ok(());
        }

        Err(MediaError::ConnectionChanged)
    }

    pub(crate) fn cached_card(&self, key: &TitleKey) -> Option<Card> {
        let items = self.items.read();
        let mut card = item_card(items.get(key)?);

        apply_server_watch(&self.profile, &mut card);

        Some(card)
    }

    fn enrich_episode_parent(&self, item: &mut Item) {
        if item.kind != MediaKind::Episode {
            return;
        }

        let items = self.items.read();
        if let Some(cached) = items
            .get(&item.key)
            .filter(|cached| cached.kind == MediaKind::Episode)
        {
            item.series = item.series.take().or_else(|| cached.series.clone());
            item.parent = item.parent.take().or_else(|| cached.parent.clone());
            item.series_title = item
                .series_title
                .take()
                .or_else(|| cached.series_title.clone());
        }
    }

    pub(crate) fn remember(&self, mut item: Item) -> Card {
        self.enrich_episode_parent(&mut item);

        let mut card = item_card(&item);

        apply_server_watch(&self.profile, &mut card);
        self.items.write().insert(item.key.clone(), item);

        card
    }

    fn remember_episode(
        &self,
        mut item: Item,
        title: &TitleKey,
        container: MediaKind,
    ) -> EpisodeCard {
        if let TitleKey::Server {
            item: container_id, ..
        } = title
        {
            if container == MediaKind::Series && item.series.is_none() {
                item.series = Some(container_id.clone());
            } else if container == MediaKind::Season && item.parent.is_none() {
                item.parent = Some(container_id.clone());
            }
        }

        let card = EpisodeCard {
            title_key: title.clone(),
            reference: episode_ref(&item),
            title: item.title.clone(),
            overview: item.overview.clone().unwrap_or_default(),
            thumbnail: item.artwork.poster.clone(),
            duration: item.duration.map(media_time),
            availability: availability(&item),
        };

        self.remember(item);

        card
    }
}

pub(crate) fn episode_has_parent(item: &Item) -> bool {
    episode_parent_ids(item, &item.id).next().is_some()
}

fn episode_parent_ids<'a>(
    item: &'a Item,
    episode: &'a ServerItemId,
) -> impl Iterator<Item = &'a ServerItemId> {
    item.series
        .iter()
        .chain(
            item.parent
                .iter()
                .filter(|parent| item.series.as_ref() != Some(*parent)),
        )
        .filter(move |id| **id != item.id && *id != episode && !id.as_str().trim().is_empty())
}

/// Episode metadata may point directly to the series or only to a season.
async fn episode_series(
    browse: &dyn akaru_servers::Browse,
    episode: &Item,
) -> Result<Option<Item>, MediaError> {
    let mut seen = BTreeSet::new();

    for parent in episode_parent_ids(episode, &episode.id) {
        if !seen.insert(parent.clone()) {
            continue;
        }

        let Some(item) = browse.item(parent).await? else {
            continue;
        };
        match item.kind {
            MediaKind::Series => return Ok(Some(item)),
            MediaKind::Season => {
                for series in episode_parent_ids(&item, &episode.id) {
                    if seen.insert(series.clone())
                        && let Some(show) = browse.item(series).await?
                        && show.kind == MediaKind::Series
                    {
                        return Ok(Some(show));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(None)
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

fn superseded(item: &Item, episodes: &[Item]) -> bool {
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

fn hub_items(hubs: &[Hub], kind: HubKind) -> Vec<&Item> {
    let mut seen = BTreeSet::new();

    hubs.iter()
        .filter(|hub| hub.kind == kind)
        .flat_map(|hub| hub.items.iter())
        .filter(|item| seen.insert(item.key.clone()))
        .collect()
}

fn has_catalog_ids(ids: &IdLinks) -> bool {
    ids.anilist.is_some()
        || ids.mal.is_some()
        || ids.anidb.is_some()
        || ids.tvdb.is_some()
        || ids.tmdb.is_some()
        || ids.imdb.is_some()
}

fn continue_items(hubs: &[Hub]) -> Vec<&Item> {
    let mut items = hub_items(hubs, HubKind::ContinueWatching);

    let mut seen: BTreeSet<_> = items.iter().map(|item| item.key.clone()).collect();

    items.extend(
        hub_items(hubs, HubKind::NextUp)
            .into_iter()
            .filter(|item| !item.progress.is_zero() && seen.insert(item.key.clone())),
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

fn next_items<'a>(hubs: &'a [Hub], continuing: &[&Item]) -> Vec<&'a Item> {
    hub_items(hubs, HubKind::NextUp)
        .into_iter()
        .filter(|item| {
            item.progress.is_zero()
                && !continuing
                    .iter()
                    .any(|other| same_continue_title(item, other))
        })
        .collect()
}

fn same_continue_title(item: &Item, other: &&Item) -> bool {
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

    // A broad series ID can span multiple separate releases. Do not lose a
    // resume when another mutually available provider ID contradicts it.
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

fn next_offset<T>(request: PageRequest, page: &Page<T>) -> Option<u32> {
    let count = u32::try_from(page.items.len()).unwrap_or(u32::MAX);
    let offset = request.offset.checked_add(count)?;

    (count != 0
        && page
            .total
            .map_or(count >= request.limit, |total| offset < total))
    .then_some(offset)
}

pub(crate) async fn all_children(
    browse: &dyn akaru_servers::Browse,
    id: &ServerItemId,
) -> Result<Vec<Item>, MediaError> {
    let mut request = PageRequest {
        offset: 0,
        limit: CHILD_PAGE_SIZE,
    };
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();

    loop {
        let page = browse.children(id, request).await?;
        let next = next_offset(request, &page);
        let before = items.len();

        items.extend(
            page.items
                .into_iter()
                .filter(|item| seen.insert(item.id.clone())),
        );

        match next {
            Some(offset) if items.len() > before => request.offset = offset,
            _ => return Ok(items),
        }
    }
}

pub(crate) fn capability(session: &ServerSession, capability: &'static str) -> MediaError {
    MediaError::Capability {
        server: session.id.clone(),
        capability,
    }
}

pub(crate) fn media_time(time: Duration) -> MediaDuration {
    MediaDuration::from_millis(duration_millis(time))
}

fn availability(item: &Item) -> Vec<Availability> {
    if matches!(item.kind, MediaKind::Movie | MediaKind::Episode)
        && let TitleKey::Server { server, item } = &item.key
    {
        return vec![Availability::ServerItem {
            server: server.clone(),
            item: item.clone(),
            version: None,
        }];
    }

    Vec::new()
}

fn episode_ref(item: &Item) -> EpisodeRef {
    if item.kind == MediaKind::Movie {
        return EpisodeRef::Movie;
    }

    item.episode.map_or_else(
        || EpisodeRef::Special {
            code: crate::SpecialCode::new(item.id.to_string()),
        },
        |number| EpisodeRef::Main { number },
    )
}

fn item_title_kind(item: &Item) -> TitleKind {
    if item.kind == MediaKind::Movie {
        TitleKind::Movie
    } else {
        TitleKind::Show
    }
}

fn item_card(item: &Item) -> Card {
    let progress = item
        .duration
        .filter(|duration| !duration.is_zero() && !item.progress.is_zero())
        .map(|duration| Progress {
            episode: episode_ref(item),
            position: media_time(item.progress.min(duration)),
            duration: media_time(duration),
        });
    let artwork = ArtworkSet {
        poster: item.artwork.poster.clone(),
        backdrop: item.artwork.backdrop.clone(),
        logo: item.artwork.logo.clone(),
    };

    Card {
        key: item.key.clone(),
        title: item.title.clone(),
        kind: item_title_kind(item),
        year: item
            .year
            .and_then(|year| year.try_into().ok())
            .unwrap_or_default(),
        score: None,
        artwork,
        genres: item.genres.clone(),
        episode_count: 0,
        watched: item.played,
        progress,
        playable_sources: availability(item),
        episode: (item.kind == MediaKind::Episode).then(|| SeriesEpisode {
            series: item.series_title.clone(),
            season: item.season,
            number: item.episode,
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use akaru_servers::{Artwork, Hub, HubKind, Item, MediaKind};
    use akaru_types::{HubId, IdLinks, ServerId, ServerItemId, TitleKey};

    use super::{continue_items, has_catalog_ids, next_items, superseded};

    fn episode(id: &str, series: &str, progress: u64, last_played: Option<&str>) -> Item {
        let item = ServerItemId::new(id);

        Item {
            key: TitleKey::Server {
                server: ServerId::new("plex"),
                item: item.clone(),
            },
            id: item,
            title: format!("Episode {id}"),
            overview: None,
            genres: Vec::new(),
            kind: MediaKind::Episode,
            library: None,
            parent: None,
            series: Some(ServerItemId::new(series)),
            series_title: Some(format!("Show {series}")),
            year: None,
            season: Some(1),
            episode: Some(1),
            duration: Some(Duration::from_secs(1440)),
            progress: Duration::from_secs(progress),
            played: false,
            last_played: last_played.map(str::to_owned),
            date_added: None,
            album_title: None,
            ids: IdLinks::default(),
            artwork: Artwork::default(),
        }
    }

    fn hub(kind: HubKind, items: Vec<Item>) -> Hub {
        Hub {
            id: HubId::new(format!("{kind:?}")),
            title: String::new(),
            kind,
            items,
        }
    }

    #[test]
    fn a_plex_show_key_alone_cannot_classify_a_continue_watching_title() {
        let mut ids = IdLinks {
            plex_show_key: Some("0123456789abcdef01234567".to_owned()),
            ..IdLinks::default()
        };

        assert!(!has_catalog_ids(&ids));

        ids.tvdb = Some(akaru_types::TvdbId::new(42));

        assert!(has_catalog_ids(&ids));
    }

    #[test]
    fn in_progress_on_deck_items_continue_and_the_rest_come_next() {
        let hubs = vec![hub(
            HubKind::NextUp,
            vec![
                episode("a2", "a", 0, None),
                episode("b5", "b", 600, Some("1700000100")),
                episode("c1", "c", 0, None),
                episode("d3", "d", 90, Some("1700000200")),
            ],
        )];

        let continuing = continue_items(&hubs);
        let next = next_items(&hubs, &continuing);

        let continuing: Vec<_> = continuing.iter().map(|item| item.id.as_str()).collect();
        let next: Vec<_> = next.iter().map(|item| item.id.as_str()).collect();

        assert_eq!(continuing, ["d3", "b5"]);
        assert_eq!(next, ["a2", "c1"]);
    }

    #[test]
    fn a_resume_point_left_behind_by_later_episodes_is_superseded() {
        let numbered = |id: &str, number: u32, progress: u64, played: Option<&str>| {
            let mut item = episode(id, "seraph", progress, played);

            item.episode = Some(number);
            item
        };
        let paused = numbered("9", 9, 840, Some("1700000000"));
        let finale_after = numbered("24", 24, 0, Some("1700900000"));
        let finale_before = numbered("24", 24, 0, Some("1699000000"));
        let special_after = {
            let mut item = numbered("s1", 1, 0, Some("1700900000"));

            item.season = Some(0);
            item
        };
        let undated = numbered("9", 9, 840, None);

        assert!(superseded(&paused, &[paused.clone(), finale_after.clone()]));
        assert!(!superseded(&paused, &[paused.clone(), finale_before]));
        assert!(!superseded(&paused, &[special_after]));
        assert!(!superseded(&paused, &[numbered("10", 10, 0, None)]));
        assert!(!superseded(&undated, &[finale_after]));
    }

    #[test]
    fn an_explicit_lower_episode_rewatch_beats_a_dated_on_deck_fallback() {
        let mut current = episode("9", "show", 900, None);

        current.episode = Some(9);
        current.played = true;

        let mut old = episode("24", "show", 600, Some("1700000200"));

        old.episode = Some(24);
        old.played = true;

        let hubs = [
            hub(HubKind::NextUp, vec![old]),
            hub(HubKind::ContinueWatching, vec![current]),
        ];
        let continuing = continue_items(&hubs);

        assert_eq!(continuing.len(), 1);
        assert_eq!(continuing[0].episode, Some(9));
    }

    #[test]
    fn conflicting_cross_provider_ids_preserve_both_resumes() {
        let mut a = episode("a1", "a", 80, None);
        let mut b = episode("b1", "b", 90, None);

        b.key = TitleKey::Server {
            server: ServerId::new("other"),
            item: b.id.clone(),
        };
        a.ids.tvdb = Some(akaru_types::TvdbId::new(10));
        b.ids.tvdb = a.ids.tvdb;
        a.ids.anilist = Some(akaru_types::AniListId::new(1));
        b.ids.anilist = Some(akaru_types::AniListId::new(2));

        assert!(!super::same_continue_title(&a, &&b));

        b.ids.anilist = a.ids.anilist;

        assert!(super::same_continue_title(&a, &&b));
    }

    #[test]
    fn a_show_already_continuing_is_not_offered_again_as_next() {
        let hubs = vec![
            hub(
                HubKind::ContinueWatching,
                vec![episode("a2", "a", 0, Some("1700000300"))],
            ),
            hub(
                HubKind::NextUp,
                vec![episode("a3", "a", 0, None), episode("b1", "b", 0, None)],
            ),
        ];

        let continuing = continue_items(&hubs);
        let next = next_items(&hubs, &continuing);

        assert_eq!(continuing.len(), 1);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id.as_str(), "b1");
    }
}
