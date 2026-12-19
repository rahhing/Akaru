use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use akaru_anilist::{
    BrowseFilter, MediaFormat, MediaKind as AniListKind, MediaSort, MediaSummary, Page,
};
use akaru_ids::CatalogQuery;
use akaru_servers::{MediaKind, Search, SearchQuery, ServerSession};
use akaru_types::{IdLinks, TmdbKind};
use futures_util::{StreamExt, stream};

use crate::{
    AniListId, App, ArtworkSet, Card, CatalogError, ConnectionStatus, LoadPolicy,
    LocalLibraryError, MediaError, PlaybackIdentity, Route, ScopeClosed, SearchFilters,
    SearchOrder, ServerError, ServerId, ServerTitleView, TitleKey, TitleKind, TitleTab, TitleView,
    TrackingError, View,
    catalog_graph::{links_from_ids, mapping_query, merge_links},
    extensions::ExtensionError,
    media::MediaProfile,
    seerr::{MediaKind as RequestKind, MediaSummary as RequestSummary, SeerrAppError},
};

const LIMIT: u8 = 48;
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    #[default]
    All,
    Library,
    Servers,
    Server(ServerId),
    Anime,
    Manga,
    Extensions,
    Requests,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchSource {
    LocalLibrary,
    Server { id: ServerId, name: String },
    AniListAnime,
    AniListManga,
    InstalledExtensions,
    MediaServers,
    Requests,
}

#[derive(Clone, Debug)]
pub enum SearchHit {
    Title {
        card: Box<Card>,
        route: Route,
    },
    Extension {
        id: String,
        name: String,
        kind: String,
    },
    Request(Box<RequestSummary>),
}

impl SearchHit {
    pub fn title(&self) -> &str {
        match self {
            Self::Title { card, .. } => &card.title,
            Self::Extension { name, .. } => name,
            Self::Request(summary) => &summary.title,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SearchGroup {
    pub source: SearchSource,
    pub hits: Vec<SearchHit>,
}

#[derive(Clone, Debug)]
pub struct BrowseSearchHit {
    pub card: Card,
    pub route: Route,
    pub alternate_title: Option<String>,
    pub season: Option<akaru_anilist::MediaSeason>,
    pub releasing: bool,
    pub tracked_progress: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct BrowseSearchPage {
    pub hits: Vec<BrowseSearchHit>,
    pub has_more: bool,
}

#[derive(Debug)]
pub struct SearchFailure {
    pub source: SearchSource,
    pub error: SearchSourceError,
}

#[derive(Debug, Default)]
pub struct SearchResponse {
    pub groups: Vec<SearchGroup>,
    pub failures: Vec<SearchFailure>,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("select a profile to search")]
    ProfileRequired,
    #[error("the search profile closed")]
    ProfileClosed,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchSourceError {
    #[error("the source did not respond in time")]
    Timeout,
    #[error(transparent)]
    Local(#[from] LocalLibraryError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error(transparent)]
    Tracking(#[from] TrackingError),
    #[error(transparent)]
    AniList(#[from] akaru_anilist::Error),
    #[error(transparent)]
    Extensions(#[from] ExtensionError),
    #[error(transparent)]
    Requests(#[from] SeerrAppError),
}

#[derive(Debug, thiserror::Error)]
pub enum SearchTitleError {
    #[error(transparent)]
    Tracking(#[from] TrackingError),
    #[error(transparent)]
    AniList(#[from] akaru_anilist::Error),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error("AniList title {0} could not be found")]
    UnknownTitle(AniListId),
    #[error("AniList is unavailable in offline mode")]
    Offline,
    #[error(transparent)]
    Closed(#[from] ScopeClosed),
}

struct RankedHit {
    hit: SearchHit,
    aliases: Vec<String>,
    // Local sources already test relevance before producing a result.
    rank: Option<u8>,
}

type SourceResult = (SearchSource, Result<Vec<RankedHit>, SearchSourceError>);

#[derive(Clone, Copy)]
enum Provider {
    Library,
    Servers,
    AniList(AniListKind),
    Extensions,
    Requests,
}

const PROVIDERS: [Provider; 6] = [
    Provider::Library,
    Provider::Servers,
    Provider::AniList(AniListKind::Anime),
    Provider::AniList(AniListKind::Manga),
    Provider::Extensions,
    Provider::Requests,
];

impl Provider {
    fn enabled(self, scope: &SearchScope, offline: bool) -> bool {
        let allows = |interest| scope == &SearchScope::All || scope == &interest;

        match self {
            Self::Library => allows(SearchScope::Library),
            Self::Servers => {
                !offline
                    && (allows(SearchScope::Servers) || matches!(scope, SearchScope::Server(_)))
            }
            Self::AniList(AniListKind::Anime) => !offline && allows(SearchScope::Anime),
            Self::AniList(AniListKind::Manga) => !offline && allows(SearchScope::Manga),
            Self::Extensions => allows(SearchScope::Extensions),
            Self::Requests => !offline && allows(SearchScope::Requests),
        }
    }

    async fn search(
        self,
        app: &App,
        filters: &SearchFilters,
        scope: &SearchScope,
        adult: bool,
    ) -> Vec<SourceResult> {
        let result = match self {
            Self::Library => (SearchSource::LocalLibrary, app.search_local(filters)),
            Self::Servers => return app.search_servers(filters, scope).await,
            Self::AniList(kind) => {
                let source = match kind {
                    AniListKind::Anime => SearchSource::AniListAnime,
                    AniListKind::Manga => SearchSource::AniListManga,
                };

                (
                    source,
                    with_timeout(app.search_anilist(filters, kind, adult)).await,
                )
            }
            Self::Extensions => (
                SearchSource::InstalledExtensions,
                app.search_extensions(filters),
            ),
            Self::Requests => (
                SearchSource::Requests,
                with_timeout(app.search_requests(filters)).await,
            ),
        };

        vec![result]
    }
}

/// Optional display data for an AniList-linked title. Playback and library
/// availability remain independent of metadata lookups.
#[derive(Clone, Debug, Default)]
pub struct TitlePresentation {
    pub title: Option<String>,
    pub alternate_title: Option<String>,
    pub release: Option<String>,
    pub studio: Option<String>,
    pub rankings: Vec<String>,
    pub characters: Vec<TitleCharacter>,
    pub trailer_url: Option<String>,
    pub list_status: Option<String>,
    pub tracked_progress: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct TitleCharacter {
    pub name: String,
    pub detail: String,
    pub portrait: Option<String>,
}

impl App {
    pub async fn search(
        &self,
        filters: SearchFilters,
        scope: SearchScope,
    ) -> Result<SearchResponse, SearchError> {
        if filters.query.trim().is_empty() {
            return Ok(SearchResponse::default());
        }

        let profile = self
            .scope
            .current_profile()
            .ok_or(SearchError::ProfileRequired)?;
        let cancellation = profile.cancellation();
        let offline = self.synthetic_catalog || self.is_offline_mode();
        let adult = profile.settings().interface.content.adult_content;

        let sources = stream::iter(
            PROVIDERS
                .into_iter()
                .filter(|source| source.enabled(&scope, offline)),
        )
        .map(|source| source.search(self, &filters, &scope, adult))
        .buffer_unordered(PROVIDERS.len())
        .collect::<Vec<_>>();
        let results = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(SearchError::ProfileClosed),
            results = sources => results.into_iter().flatten().collect(),
        };

        if cancellation.is_cancelled() {
            return Err(SearchError::ProfileClosed);
        }

        let mut response = merge(&filters.query, results);

        if matches!(scope, SearchScope::All | SearchScope::Servers) {
            // Bind the entire response to the original profile. Do not
            // reactivate the current media profile for every result.
            let media = self
                .media
                .as_ref()
                .and_then(|media| media.current_profile())
                .filter(|owner| std::sync::Arc::ptr_eq(&owner.profile, &profile));
            let items = media.as_ref().map(|owner| owner.items.read());

            collapse_roots(&mut response, |key| {
                items.as_ref().and_then(|items| items.get(key)).map_or_else(
                    || key.clone(),
                    |item| {
                        crate::catalog_graph::identity(
                            item,
                            &item.ids,
                            self.local.mappings.as_deref(),
                        )
                    },
                )
            });
            if cancellation.is_cancelled() {
                return Err(SearchError::ProfileClosed);
            }
        }
        Ok(response)
    }

    pub async fn anilist_search_facets(
        &self,
    ) -> Result<(Vec<String>, Vec<String>), SearchSourceError> {
        if self.synthetic_catalog || self.is_offline_mode() {
            return Ok(Default::default());
        }

        let client = self.tracking()?.anilist()?;
        let facets = with_timeout(async { Ok(client.facets().await?) }).await?;
        Ok((
            facets.genres,
            facets
                .tags
                .into_iter()
                .filter(|tag| tag.is_adult != Some(true))
                .map(|tag| tag.name)
                .collect(),
        ))
    }

    pub async fn browse_search_anilist(
        &self,
        filters: &SearchFilters,
        kind: AniListKind,
        number: u16,
    ) -> Result<BrowseSearchPage, SearchSourceError> {
        if self.synthetic_catalog || self.is_offline_mode() {
            return Ok(BrowseSearchPage::default());
        }

        let tracking = self.tracking()?;
        let client = tracking.anilist()?;
        let filter = browse_filter(filters, kind, false);

        let page = with_timeout(async {
            Ok(client
                .browse(
                    filter,
                    Page {
                        number,
                        size: LIMIT,
                    },
                )
                .await?)
        })
        .await?;
        let progress = client
            .snapshot(tracking.anilist_active_scope()?, kind)
            .map(|snapshot| {
                snapshot
                    .entries
                    .into_iter()
                    .map(|entry| (entry.key.id, entry.progress))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let has_more = page
            .page_info
            .and_then(|info| info.has_next_page)
            .unwrap_or_default();

        let hits = page
            .media
            .into_iter()
            .filter_map(|media| {
                let id = media.id();
                let season = media.season;
                let releasing = media.status == Some(akaru_anilist::MediaStatus::Releasing);
                let (card, aliases) = anilist_card(media, kind)?;

                let route = match kind {
                    AniListKind::Anime => Route::Title {
                        key: card.key.clone(),
                        tab: TitleTab::Library,
                    },
                    AniListKind::Manga => Route::MangaTitle { id },
                };
                let alternate_title = aliases.into_iter().find(|alias| alias != &card.title);
                Some(BrowseSearchHit {
                    card,
                    route,
                    alternate_title,
                    season,
                    releasing,
                    tracked_progress: progress.get(&id).copied(),
                })
            })
            .collect();
        Ok(BrowseSearchPage { hits, has_more })
    }

    pub async fn public_poster(
        &self,
        key: &TitleKey,
        identity: Option<&PlaybackIdentity>,
    ) -> Option<String> {
        if self.synthetic_catalog || self.is_offline_mode() {
            return None;
        }

        let (mut links, query) = self.poster_query(key, identity);

        if links.anilist.is_none()
            && let Some(index) = self.local.mappings.as_deref()
            && let Some(entry) = index.resolve(&query).entry
        {
            merge_links(&mut links, &links_from_ids(&entry.ids));
        }

        let id = match links.anilist {
            Some(id) => Some(id),
            None => self.server_poster_id(&links, &query).await,
        };

        if let Some(id) = id {
            let tracking = self.tracking().ok()?;
            let anilist = tracking.anilist().ok()?;
            let info = tokio::time::timeout(
                SOURCE_TIMEOUT,
                anilist.public_title_info(id, AniListKind::Anime),
            )
            .await
            .ok()?
            .ok()??;

            if info.is_adult == Some(true) && !tracking.allows_adult_content() {
                return None;
            }

            let (summary, _, _) = info.into_parts(AniListKind::Anime);

            if let Some(cover) = summary.cover_image
                && let Some(poster) = cover.extra_large.or(cover.large).or(cover.medium)
            {
                return Some(poster);
            }
        }

        let tmdb = links.tmdb.filter(|key| key.kind == TmdbKind::Tv)?;

        self.local
            .metadata
            .load_tmdb_season(tmdb.id, u32::from(query.season?), LoadPolicy::PreferCache)
            .await
            .ok()??
            .poster
    }

    async fn server_poster_id(&self, links: &IdLinks, query: &CatalogQuery) -> Option<AniListId> {
        let series = links.tvdb?;
        let season = query.season?;
        let episode = query.episode?;
        let resolver = self.tracking.server_anime.read().clone()?;
        let client = self.tracking().ok()?.anilist().ok()?;

        let (id, _, _) = tokio::time::timeout(
            SOURCE_TIMEOUT,
            resolver.resolve(&client, series, None, season, episode),
        )
        .await
        .ok()??;

        Some(id)
    }

    fn poster_query(
        &self,
        key: &TitleKey,
        identity: Option<&PlaybackIdentity>,
    ) -> (IdLinks, CatalogQuery) {
        let mut links = self.catalog_links(identity.map_or(key, |identity| &identity.title));

        links.anilist = identity
            .and_then(|identity| identity.anilist)
            .or(links.anilist);

        if let Some(target) = identity.and_then(|identity| identity.history.as_ref()) {
            let (season, episode) = target.coordinates.unzip();

            links.tmdb = links.tmdb.or(target.ids.tmdb);
            links.tvdb = links.tvdb.or(target.ids.tvdb);
            links.imdb = links.imdb.or_else(|| target.ids.imdb.clone());

            let query = mapping_query(&links, target.coordinates.is_none(), season, episode);

            return (links, query);
        }

        if let TitleKey::Server { server, .. } = key
            && let Ok((_, profile)) = self.media_profile()
        {
            let items = profile.items.read();

            if let Some(item) = items.get(key) {
                if let Some(series) = &item.series
                    && let Some(show) = items.get(&TitleKey::Server {
                        server: server.clone(),
                        item: series.clone(),
                    })
                {
                    merge_links(&mut links, &show.ids);
                }
                merge_links(&mut links, &item.ids);

                let query = mapping_query(
                    &links,
                    item.kind == MediaKind::Movie,
                    item.season,
                    item.episode,
                );

                return (links, query);
            }
        }

        let movie = links.tmdb.is_some_and(|key| key.kind == TmdbKind::Movie);

        let query = mapping_query(&links, movie, None, None);

        (links, query)
    }

    pub async fn title_presentation(&self, key: &TitleKey) -> Option<TitlePresentation> {
        if self.synthetic_catalog || self.is_offline_mode() {
            return None;
        }

        let id = self.catalog_links(key).anilist?;
        let tracking = self.tracking().ok()?;
        let anilist = tracking.anilist().ok()?;
        let kind = AniListKind::Anime;

        let info = tokio::time::timeout(SOURCE_TIMEOUT, anilist.public_title_info(id, kind))
            .await
            .ok()?
            .ok()??;

        if info.is_adult == Some(true) && !tracking.allows_adult_content() {
            return None;
        }

        let mut data = title_presentation(info, kind);

        if let Ok(scope) = tracking.anilist_active_scope()
            && let Ok(snapshot) = anilist.snapshot(scope, kind)
            && let Some(entry) = snapshot
                .entries
                .into_iter()
                .find(|entry| entry.key.id == id)
        {
            use akaru_anilist::ListStatus;

            data.list_status = Some(
                match entry.status {
                    ListStatus::Current => "Watching",
                    ListStatus::Planning => "Planning",
                    ListStatus::Completed => "Completed",
                    ListStatus::Dropped => "Dropped",
                    ListStatus::Paused => "Paused",
                    ListStatus::Repeating => "Rewatching",
                }
                .to_owned(),
            );
            data.tracked_progress = Some(entry.progress);
        }

        Some(data)
    }

    pub async fn anilist_search_title(
        &self,
        id: AniListId,
        kind: AniListKind,
    ) -> Result<ServerTitleView, SearchTitleError> {
        self.anilist_search_title_with_preview(id, kind, None).await
    }

    /// The public Discover feed can seed native title details during an
    /// outage, before AniList can provide the full record.
    pub async fn anilist_search_title_with_preview(
        &self,
        id: AniListId,
        kind: AniListKind,
        preview: Option<(Card, String)>,
    ) -> Result<ServerTitleView, SearchTitleError> {
        let preview = preview.filter(|(card, _)| card.key == TitleKey::AniList(id));
        let profile = self.scope.current_profile().ok_or(ScopeClosed)?;
        let cancellation = profile.cancellation();
        let resolve_catalog = async {
            if kind == AniListKind::Anime {
                self.catalog_title(TitleKey::AniList(id)).await.ok()
            } else {
                None
            }
        };
        let resolve_public = async {
            if self.synthetic_catalog || self.is_offline_mode() {
                return Err(SearchTitleError::Offline);
            }

            let anilist = self.tracking()?.anilist()?;
            anilist
                .public_title_info(id, kind)
                .await?
                .ok_or(SearchTitleError::UnknownTitle(id))
        };

        let (mut catalog, detail) = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(ScopeClosed.into()),
            both = async { tokio::join!(resolve_catalog, resolve_public) } => both,
        };

        let (card, overview) = match detail {
            Ok(details) => {
                let (summary, description, _) = details.into_parts(kind);

                if !profile.settings().interface.content.adult_content
                    && summary.is_adult == Some(true)
                {
                    return Err(SearchTitleError::UnknownTitle(id));
                }

                let (card, _) =
                    anilist_card(summary, kind).ok_or(SearchTitleError::UnknownTitle(id))?;
                (card, description.unwrap_or_default())
            }
            Err(error @ (SearchTitleError::Offline | SearchTitleError::AniList(_))) => {
                if let Some((card, synopsis)) = preview {
                    (card, synopsis)
                } else {
                    let tracking = self.tracking()?;
                    let scope = tracking.anilist_active_scope()?;

                    let available = tracking.anilist_list(scope, kind)?.snapshot();
                    let card = available
                        .iter()
                        .find(|entry| entry.key.id == id)
                        .and_then(cached_list_card);
                    let Some(card) = card else {
                        return catalog.ok_or(error);
                    };
                    (card, "Showing saved list details. More information will be available when AniList reconnects.".into())
                }
            }
            Err(error @ SearchTitleError::UnknownTitle(_)) => return catalog.ok_or(error),
            Err(error) => return Err(error),
        };
        let mut card = card;
        let mut overview = overview;

        if let Some(base) = &catalog {
            let from = &base.title.card;
            // Keep a purpose-made landscape from the episode metadata or
            // server. The public AniList banner fills in when none exists.
            card.artwork.backdrop = from.artwork.backdrop.clone().or(card.artwork.backdrop);
            card.artwork.poster = card.artwork.poster.or_else(|| from.artwork.poster.clone());
            card.artwork.logo = from.artwork.logo.clone();
            card.watched |= from.watched;
            card.progress = from.progress.clone();
            card.playable_sources.clone_from(&from.playable_sources);
            card.episode_count = card.episode_count.max(from.episode_count);
            if overview.is_empty()
                || overview.starts_with("Showing saved list details.")
                    && !base.title.overview.is_empty()
            {
                overview.clone_from(&base.title.overview);
            }
        }

        let references = match card.kind {
            TitleKind::Movie => vec![crate::EpisodeRef::Movie],
            TitleKind::Anime => (1..=card.episode_count.min(1000))
                .map(|number| crate::EpisodeRef::Main { number })
                .collect(),
            _ => Vec::new(),
        };

        let mut episodes = catalog
            .as_ref()
            .map(|view| {
                view.title
                    .episodes
                    .snapshot()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let existing = episodes
            .iter()
            .map(|episode| episode.reference.clone())
            .collect::<HashSet<_>>();
        let metadata = self.cached_anime(&card.key);

        for reference in references {
            if existing.contains(&reference) {
                continue;
            }

            let code = match reference {
                crate::EpisodeRef::Main { number } => number.to_string(),
                crate::EpisodeRef::Movie => "1".into(),
                _ => String::new(),
            };
            let details = metadata
                .as_ref()
                .and_then(|data| data.episodes.get(&code))
                .filter(|_| {
                    metadata
                        .as_ref()
                        .and_then(|data| data.episode_ref(&code))
                        .as_ref()
                        == Some(&reference)
                });
            let default_title = match reference {
                crate::EpisodeRef::Main { number } => format!("Episode {number}"),
                _ => card.title.clone(),
            };

            episodes.push(crate::EpisodeCard {
                title_key: card.key.clone(),
                reference,
                title: details
                    .and_then(|data| data.title.clone())
                    .unwrap_or(default_title),
                overview: details
                    .and_then(|data| data.overview.as_ref().or(data.summary.as_ref()).cloned())
                    .unwrap_or_default(),
                thumbnail: details
                    .filter(|data| data.image_origin != Some(akaru_metadata::ArtworkOrigin::Banner))
                    .and_then(|data| data.image.clone()),
                duration: details.and_then(|data| data.duration),
                availability: Vec::new(),
            });
        }
        if catalog.is_some() {
            episodes.sort_by_key(|episode| match episode.reference {
                crate::EpisodeRef::Movie => (0, 0, 0),
                crate::EpisodeRef::Main { number } => (1, 0, number),
                _ => (2, 0, 0),
            });
        }

        let scope = profile.view_scope();

        Ok(ServerTitleView {
            title: TitleView {
                card,
                overview,
                episodes: View::new(scope.child(), episodes),
            },
            seasons: catalog
                .take()
                .map(|view| view.seasons)
                .unwrap_or_else(|| View::new(scope, [])),
        })
    }

    fn search_local(&self, filters: &SearchFilters) -> Result<Vec<RankedHit>, SearchSourceError> {
        let cards = if self.synthetic_catalog {
            self.catalog.query(&Default::default())
        } else {
            let files = self.local_profile()?.visible_files(None)?;
            let mut cards = BTreeMap::new();

            self.add_local_cards(files, &mut cards);

            cards.into_values().collect()
        };
        let candidates = self.local.candidates.read();
        let needle = normalize(&filters.query);
        let mut scratch = String::new();

        Ok(cards
            .into_iter()
            .filter(|card| matches_filters(filters, card))
            .filter_map(|card| {
                let aliases = candidates
                    .get(&card.key)
                    .map_or(&[][..], |entry| entry.aliases.as_slice());
                let rank = rank(
                    &needle,
                    &card.title,
                    aliases.iter().map(String::as_str),
                    &mut scratch,
                );

                if rank == 4 {
                    return None;
                }

                let mut hit = title_hit(card, Vec::new());

                hit.rank = Some(rank);
                Some(hit)
            })
            .collect())
    }

    async fn search_requests(
        &self,
        filters: &SearchFilters,
    ) -> Result<Vec<RankedHit>, SearchSourceError> {
        if !filters.genres.is_empty() || !matches!(self.seerr_account(), Ok(Some(_))) {
            return Ok(Vec::new());
        }

        let found = self.seerr_search(filters.query.trim()).await?;

        Ok(found
            .into_iter()
            .filter(|summary| wanted_request(filters, summary))
            .map(|summary| RankedHit {
                hit: SearchHit::Request(Box::new(summary)),
                aliases: Vec::new(),
                rank: None,
            })
            .collect())
    }

    fn search_extensions(
        &self,
        filters: &SearchFilters,
    ) -> Result<Vec<RankedHit>, SearchSourceError> {
        if !filters.kinds.is_empty() || !filters.genres.is_empty() || filters.year.is_some() {
            return Ok(Vec::new());
        }

        let needle = normalize(&filters.query);
        let extensions = self.extensions()?.searchable_extensions()?;
        let mut scratch = String::new();

        Ok(extensions
            .into_iter()
            .filter_map(|entry| {
                let rank = rank(&needle, &entry.name, [entry.id.as_str()], &mut scratch);
                (rank < 4).then_some(RankedHit {
                    hit: SearchHit::Extension {
                        id: entry.id,
                        name: entry.name,
                        kind: entry.kind,
                    },
                    aliases: Vec::new(),
                    rank: Some(rank),
                })
            })
            .collect())
    }

    async fn search_anilist(
        &self,
        filters: &SearchFilters,
        kind: AniListKind,
        adult: bool,
    ) -> Result<Vec<RankedHit>, SearchSourceError> {
        let (manga, anime, movie) = (
            allows_kind(filters, TitleKind::Manga),
            allows_kind(filters, TitleKind::Anime),
            allows_kind(filters, TitleKind::Movie),
        );

        let formats = match (kind, manga, anime, movie) {
            (AniListKind::Manga, false, _, _) | (AniListKind::Anime, _, false, false) => {
                return Ok(Vec::new());
            }
            (AniListKind::Anime, _, false, true) => vec![MediaFormat::Movie],
            _ => Vec::new(),
        };
        let mut filter = browse_filter(filters, kind, adult);

        if filter.formats.is_empty() {
            filter.formats = formats;
        }

        let anilist = self.tracking()?.anilist()?;

        let page = anilist
            .browse(
                filter,
                Page {
                    number: 1,
                    size: LIMIT,
                },
            )
            .await?;

        Ok(page
            .media
            .into_iter()
            .filter_map(|media| {
                let id = media.id();
                let (card, aliases) = anilist_card(media, kind)?;

                let route = match kind {
                    AniListKind::Anime => Route::Title {
                        key: card.key.clone(),
                        tab: TitleTab::Library,
                    },
                    AniListKind::Manga => Route::MangaTitle { id },
                };

                allows_kind(filters, card.kind).then(|| RankedHit {
                    hit: SearchHit::Title {
                        card: Box::new(card),
                        route,
                    },
                    aliases,
                    rank: None,
                })
            })
            .collect())
    }

    async fn search_servers(
        &self,
        filters: &SearchFilters,
        scope: &SearchScope,
    ) -> Vec<SourceResult> {
        let (media, profile) = match self.media_profile() {
            Ok(pair) => pair,
            Err(error) => return vec![(SearchSource::MediaServers, Err(error.into()))],
        };

        if let Err(error) = with_timeout(async { Ok(profile.restore(&media).await?) }).await {
            return vec![(SearchSource::MediaServers, Err(error))];
        }

        let servers = profile
            .summaries()
            .into_iter()
            .filter(|server| !matches!(scope, SearchScope::Server(id) if id != &server.id));

        stream::iter(servers)
            .map(|server| {
                let profile = &profile;

                async move {
                    let hits = with_timeout(async {
                        if server.status != ConnectionStatus::Online {
                            return Err(MediaError::ServerUnavailable(server.id.clone()).into());
                        }

                        let session = profile.session(&server.id)?;

                        server_hits(profile, &session, filters).await
                    })
                    .await;
                    let source = SearchSource::Server {
                        id: server.id,
                        name: server.name,
                    };

                    (source, hits)
                }
            })
            .buffer_unordered(4)
            .collect()
            .await
    }
}

pub(crate) fn title_presentation(
    info: akaru_anilist::MediaTitleInfo,
    kind: AniListKind,
) -> TitlePresentation {
    use akaru_anilist::{CharacterRole, MediaSeason, TitleRankType};

    let title = info.title.as_ref().and_then(|title| {
        [
            &title.english,
            &title.user_preferred,
            &title.romaji,
            &title.native,
        ]
        .into_iter()
        .filter_map(|value| value.as_ref())
        .find(|value| !value.trim().is_empty())
        .cloned()
    });
    let alternate_title = info.title.as_ref().and_then(|titles| {
        [&titles.romaji, &titles.english, &titles.native]
            .into_iter()
            .filter_map(|value| value.as_ref())
            .find(|value| {
                !value.trim().is_empty()
                    && title
                        .as_ref()
                        .is_none_or(|name| !name.eq_ignore_ascii_case(value))
            })
            .cloned()
    });
    let season = info.season.map(|season| match season {
        MediaSeason::Winter => "Winter",
        MediaSeason::Spring => "Spring",
        MediaSeason::Summer => "Summer",
        MediaSeason::Fall => "Fall",
    });
    let year = info.start_date.as_ref().and_then(|date| date.year);
    let release = year.map(|year| {
        let month = info
            .start_date
            .as_ref()
            .and_then(|date| date.month)
            .and_then(|month| usize::try_from(month - 1).ok())
            .and_then(|index| {
                [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ]
                .get(index)
            })
            .map_or_else(String::new, |month| format!("{month} "));
        if let Some(season) = season {
            format!("{month}{year} · {season}")
        } else {
            format!("{month}{year}")
        }
    });
    let studio = info.studios.and_then(|studios| {
        studios
            .edges
            .into_iter()
            .filter_map(|edge| edge.node)
            .find(|studio| studio.is_animation_studio)
            .map(|studio| studio.name)
    });
    let mut rankings = Vec::new();

    if let Some(entry) = info
        .rankings
        .iter()
        .find(|rank| rank.kind == TitleRankType::Rated && rank.all_time == Some(true))
    {
        let medium = match (info.format, kind) {
            (Some(MediaFormat::Movie), _) => "movie",
            (Some(MediaFormat::Novel), _) => "light novel",
            (_, AniListKind::Manga) => "manga",
            (_, AniListKind::Anime) => "anime",
        };

        rankings.push(format!("#{} highest-rated {medium}", entry.rank));
    }
    if let Some(entry) = info
        .rankings
        .iter()
        .find(|rank| rank.kind == TitleRankType::Rated && year.is_some() && rank.year == year)
        && let Some(year) = entry.year
    {
        rankings.push(format!("#{} in {year}", entry.rank));
    }

    let characters = info
        .characters
        .into_iter()
        .flat_map(|cast| cast.edges)
        .filter_map(|edge| {
            let node = edge.node?;
            let name = node.name?.full?.trim().to_owned();

            if name.is_empty() {
                return None;
            }

            let role = match edge.role {
                Some(CharacterRole::Main) => "Main",
                Some(CharacterRole::Supporting) => "Supporting",
                Some(CharacterRole::Background) => "Background",
                None => "",
            };
            let age = node.age.filter(|age| age.len() <= 20);
            let detail = match (age, role) {
                (Some(age), "") => age,
                (Some(age), role) if age.bytes().all(|byte| byte.is_ascii_digit()) => {
                    format!("{age} years old · {role}")
                }
                (Some(age), role) => format!("{age} · {role}"),
                (None, role) => role.to_owned(),
            };
            Some(TitleCharacter {
                name,
                detail,
                portrait: node.image.and_then(|image| image.medium.or(image.large)),
            })
        })
        .collect();
    let trailer_url = info.trailer.and_then(|trailer| {
        let id = trailer.id?;

        if id.is_empty()
            || id.len() > 40
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return None;
        }
        match trailer.site?.to_ascii_lowercase().as_str() {
            "youtube" => Some(format!("https://www.youtube.com/watch?v={id}")),
            "dailymotion" => Some(format!("https://www.dailymotion.com/video/{id}")),
            _ => None,
        }
    });
    TitlePresentation {
        title,
        alternate_title,
        release,
        studio,
        rankings,
        characters,
        trailer_url,
        ..Default::default()
    }
}

fn browse_filter(filters: &SearchFilters, kind: AniListKind, adult: bool) -> BrowseFilter {
    let query = filters.query.trim();
    let sort = match filters.order {
        SearchOrder::Relevant if query.is_empty() => MediaSort::ScoreDesc,
        SearchOrder::Relevant => MediaSort::SearchMatch,
        SearchOrder::Score => MediaSort::ScoreDesc,
        SearchOrder::Popular => MediaSort::PopularityDesc,
        SearchOrder::Trending => MediaSort::TrendingDesc,
        SearchOrder::Newest => MediaSort::StartDateDesc,
        SearchOrder::Title => MediaSort::TitleRomaji,
    };
    BrowseFilter {
        kind,
        search: (!query.is_empty()).then(|| query.to_owned()),
        year: filters.year,
        genres: filters.genres.clone(),
        season: filters.season,
        formats: filters.format.into_iter().collect(),
        statuses: filters.release.into_iter().collect(),
        tags: filters.tag.clone().into_iter().collect(),
        minimum_score: filters.minimum_score,
        is_adult: filters.include_adult.unwrap_or(adult),
        sort: vec![sort],
        ..Default::default()
    }
}

async fn with_timeout<T>(
    work: impl Future<Output = Result<T, SearchSourceError>>,
) -> Result<T, SearchSourceError> {
    tokio::time::timeout(SOURCE_TIMEOUT, work)
        .await
        .map_err(|_| SearchSourceError::Timeout)?
}

async fn server_hits(
    profile: &MediaProfile,
    session: &ServerSession,
    filters: &SearchFilters,
) -> Result<Vec<RankedHit>, SearchSourceError> {
    let search = session
        .source
        .search()
        .ok_or_else(|| MediaError::Capability {
            server: session.id.clone(),
            capability: "Search",
        })?;

    server_title_hits(search, filters, |item| profile.remember(item)).await
}

async fn server_title_hits(
    search: &dyn Search,
    filters: &SearchFilters,
    mut card: impl FnMut(akaru_servers::Item) -> Card,
) -> Result<Vec<RankedHit>, SearchSourceError> {
    let movies = allows_kind(filters, TitleKind::Movie);
    let series = allows_kind(filters, TitleKind::Show) || allows_kind(filters, TitleKind::Anime);

    let kind = match (movies, series) {
        (true, false) => Some(MediaKind::Movie),
        (false, true) => Some(MediaKind::Series),
        (true, true) => None,
        (false, false) => return Ok(Vec::new()),
    };
    let query = SearchQuery {
        term: filters.query.trim().to_owned(),
        library: None,
        kind,
        limit: u32::from(LIMIT),
    };
    let items = search.search_items(&query).await?;

    Ok(items
        .into_iter()
        .filter(|item| matches!(item.kind, MediaKind::Movie | MediaKind::Series))
        .map(&mut card)
        .filter(|card| matches_filters(filters, card))
        .map(|card| title_hit(card, Vec::new()))
        .collect())
}

fn allows_kind(filters: &SearchFilters, kind: TitleKind) -> bool {
    filters.kinds.is_empty() || filters.kinds.contains(&kind)
}

fn matches_filters(filters: &SearchFilters, card: &Card) -> bool {
    allows_kind(filters, card.kind)
        && filters.year.is_none_or(|year| card.year == year)
        && filters
            .minimum_score
            .is_none_or(|score| card.score.is_some_and(|value| value >= score))
        && filters.genres.iter().all(|wanted| {
            card.genres
                .iter()
                .any(|genre| genre.eq_ignore_ascii_case(wanted))
        })
}

fn title_hit(card: Card, aliases: Vec<String>) -> RankedHit {
    let route = Route::Title {
        key: card.key.clone(),
        tab: TitleTab::Library,
    };

    RankedHit {
        hit: SearchHit::Title {
            card: Box::new(card),
            route,
        },
        aliases,
        rank: None,
    }
}

fn cached_list_card(entry: &akaru_anilist::ListEntry) -> Option<Card> {
    let media = entry.media.as_ref()?;
    let title = media
        .title
        .as_ref()
        .or(media.original_title.as_ref())?
        .clone();

    if title.trim().is_empty() {
        return None;
    }

    let kind = if entry.key.kind == AniListKind::Manga {
        TitleKind::Manga
    } else {
        TitleKind::Anime
    };
    Some(Card {
        key: TitleKey::AniList(entry.key.id),
        title,
        kind,
        year: 0,
        score: None,
        artwork: ArtworkSet {
            poster: media.cover_url.clone(),
            ..Default::default()
        },
        genres: Vec::new(),
        episode_count: if kind == TitleKind::Manga {
            media.chapters
        } else {
            media.episodes
        }
        .unwrap_or_default(),
        watched: entry.status == akaru_anilist::ListStatus::Completed,
        progress: None,
        playable_sources: Vec::new(),
        episode: None,
    })
}

pub(crate) fn anilist_card(media: MediaSummary, kind: AniListKind) -> Option<(Card, Vec<String>)> {
    let id = media.id();
    let titles = media.title?;
    let mut titles = [
        titles.user_preferred,
        titles.english,
        titles.romaji,
        titles.native,
    ]
    .into_iter()
    .flatten()
    .filter(|title| !title.trim().is_empty());

    let title = titles.next()?;
    let aliases = titles.collect();
    let (kind, count) = match (kind, media.format) {
        (AniListKind::Manga, _) => (TitleKind::Manga, media.chapters),
        (AniListKind::Anime, Some(MediaFormat::Movie)) => (TitleKind::Movie, media.episodes),
        (AniListKind::Anime, _) => (TitleKind::Anime, media.episodes),
    };
    let artwork = ArtworkSet {
        poster: media
            .cover_image
            .and_then(|image| image.extra_large.or(image.large).or(image.medium)),
        backdrop: media.banner_image,
        logo: None,
    };

    let card = Card {
        key: TitleKey::AniList(id),
        title,
        kind,
        year: media
            .season_year
            .or_else(|| media.start_date.and_then(|date| date.year))
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or_default(),
        score: media
            .weighted_score
            .and_then(|score| u8::try_from(score).ok()),
        artwork,
        genres: media.genres,
        episode_count: count
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or_default(),
        watched: false,
        progress: None,
        playable_sources: Vec::new(),
        episode: None,
    };
    (id.get() != 0).then_some((card, aliases))
}

fn wanted_request(filters: &SearchFilters, summary: &RequestSummary) -> bool {
    let kind = match summary.kind {
        RequestKind::Movie => TitleKind::Movie,
        RequestKind::Show => TitleKind::Show,
    };

    (filters.kinds.is_empty() || filters.kinds.contains(&kind))
        && filters.year.is_none_or(|year| summary.year == Some(year))
        && filters
            .minimum_score
            .is_none_or(|score| summary.vote_average * 10.0 >= f64::from(score))
}

fn normalize(value: &str) -> String {
    let mut normalized = String::new();

    normalize_into(value, &mut normalized);
    normalized
}

fn normalize_into(value: &str, normalized: &mut String) {
    normalized.clear();

    let mut first = true;
    if value.is_ascii() {
        for word in value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
        {
            if !first {
                normalized.push(' ');
            }
            first = false;
            normalized.push_str(word);
        }
        normalized.make_ascii_lowercase();
    } else {
        for word in value
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
        {
            if !first {
                normalized.push(' ');
            }
            first = false;
            // Keep contextual Unicode casing (for example final Greek sigma).
            normalized.push_str(&word.to_lowercase());
        }
    }
}

fn rank<'a>(
    query: &str,
    name: &'a str,
    aliases: impl IntoIterator<Item = &'a str>,
    scratch: &mut String,
) -> u8 {
    if query.is_empty() {
        return 4;
    }

    let mut best = 4;

    for name in std::iter::once(name).chain(aliases) {
        normalize_into(name, scratch);

        let title = scratch.as_str();

        if title == query {
            return 0;
        }

        let score = if title.starts_with(query) {
            1
        } else if query
            .split_whitespace()
            .all(|word| title.split_whitespace().any(|part| part.starts_with(word)))
        {
            2
        } else if query.split_whitespace().all(|word| title.contains(word)) {
            3
        } else {
            4
        };

        best = best.min(score);
    }
    best
}

// Keep the first ranked card and route, not a new order derived from IDs.
// server_title_hits admits movie and series roots only. Never merge manga,
// requests or extension hits, even if they happen to carry the same number.
fn collapse_roots(response: &mut SearchResponse, canonical: impl Fn(&TitleKey) -> TitleKey) {
    let mut groups = Vec::<SearchGroup>::new();
    let mut winners = BTreeMap::<TitleKey, (usize, usize)>::new();

    for group in std::mem::take(&mut response.groups) {
        let i = groups.len();

        groups.push(SearchGroup {
            source: group.source,
            hits: Vec::new(),
        });
        for mut hit in group.hits {
            if let SearchHit::Title {
                card,
                route: Route::Title { .. },
            } = &mut hit
                && card.episode.is_none()
            {
                let key = if matches!(card.key, TitleKey::Server { .. }) {
                    canonical(&card.key)
                } else {
                    card.key.clone()
                };
                if matches!(key, TitleKey::AniList(_) | TitleKey::Tmdb(_)) {
                    if let Some(&(g, h)) = winners.get(&key) {
                        if let SearchHit::Title { card: first, .. } = &mut groups[g].hits[h] {
                            crate::catalog_graph::extend_sources(
                                &mut first.playable_sources,
                                std::mem::take(&mut card.playable_sources),
                            );
                        }
                        continue;
                    }
                    winners.insert(key, (i, groups[i].hits.len()));
                }
            }
            groups[i].hits.push(hit);
        }
    }
    groups.retain(|group| !group.hits.is_empty());
    response.groups = groups;
}

#[cfg(test)]
#[test]
fn mixed_search_preserves_rank_and_proven_copies_not_names() {
    use crate::{Availability, ServerItemId};

    let app = App::synthetic().unwrap();
    let mut local = app.shelf_candidates(true).pop().unwrap().card;
    let key = TitleKey::AniList(AniListId::new(67));

    local.key = key.clone();
    local.episode = None;
    local.title = "Orbit".into();
    local.playable_sources = vec![Availability::LocalFile(akaru_types::LocalFileId::new(
        "one",
    ))];

    let mut other = local.clone();

    other.key = TitleKey::AniList(AniListId::new(68));
    other.title = "Orbit sequel".into();

    let mut results = vec![(
        SearchSource::LocalLibrary,
        Ok(vec![
            title_hit(other, vec![]),
            title_hit(local.clone(), vec![]),
        ]),
    )];

    for id in ["a", "b", "unknown"] {
        let mut copy = local.clone();
        let server = ServerId::new(id);
        let item = ServerItemId::new("1");

        copy.key = TitleKey::Server {
            server: server.clone(),
            item: item.clone(),
        };
        copy.playable_sources = vec![Availability::ServerItem {
            server: server.clone(),
            item,
            version: None,
        }];
        results.push((
            SearchSource::Server {
                id: server,
                name: id.into(),
            },
            Ok(vec![title_hit(copy, vec![])]),
        ));
    }

    let mut response = merge("Orbit", results);

    collapse_roots(&mut response, |raw| match raw {
        TitleKey::Server { server, .. } if server.as_str() != "unknown" => key.clone(),
        TitleKey::Server { .. } => raw.clone(),
        _ => panic!("only server roots need identity resolution"),
    });

    assert_eq!(response.groups.len(), 2);

    let hits = &response.groups[0].hits;

    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].title(), "Orbit sequel");

    let SearchHit::Title {
        card,
        route: Route::Title { key: route, .. },
    } = &hits[0]
    else {
        panic!()
    };

    assert_eq!(route, &key);
    assert_eq!(card.playable_sources.len(), 3);
    assert_eq!(response.groups[1].hits[0].title(), "Orbit");
}

fn merge(query: &str, mut results: Vec<SourceResult>) -> SearchResponse {
    let query = normalize(query);
    let mut response = SearchResponse::default();
    let mut scratch = String::new();

    results.sort_by(|(first, _), (second, _)| first.cmp(second));

    for (source, result) in results {
        let mut hits = match result {
            Ok(hits) if hits.is_empty() => continue,
            Ok(hits) => hits,
            Err(error) => {
                response.failures.push(SearchFailure { source, error });
                continue;
            }
        };
        let mut titles = HashSet::new();
        let mut extensions = HashSet::new();
        let mut requests = HashSet::new();

        hits.sort_by_cached_key(|hit| {
            hit.rank.unwrap_or_else(|| {
                rank(
                    &query,
                    hit.hit.title(),
                    hit.aliases.iter().map(String::as_str),
                    &mut scratch,
                )
            })
        });

        response.groups.push(SearchGroup {
            source,
            hits: hits
                .into_iter()
                .filter(|hit| match &hit.hit {
                    SearchHit::Title { card, .. } => titles.insert(card.key.clone()),
                    SearchHit::Extension { id, .. } => extensions.insert(id.clone()),
                    SearchHit::Request(summary) => requests.insert((summary.kind, summary.tmdb_id)),
                })
                .take(usize::from(LIMIT))
                .map(|hit| hit.hit)
                .collect(),
        });
    }

    response
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn saved_list_metadata_has_useful_details_without_a_network_response() {
    let mut entry = akaru_anilist::ListEntry::new(akaru_anilist::ListKey {
        id: AniListId::new(12),
        kind: AniListKind::Anime,
    });

    entry.media = Some(akaru_anilist::ListMedia {
        title: Some("Cached title".into()),
        cover_url: Some("https://s4.anilist.co/file/cover.jpg".into()),
        episodes: Some(12),
        ..Default::default()
    });

    let card = cached_list_card(&entry).unwrap();

    assert_eq!(card.title, "Cached title");
    assert_eq!(card.episode_count, 12);
    assert!(card.artwork.poster.is_some());
    assert!(card.playable_sources.is_empty());
}
