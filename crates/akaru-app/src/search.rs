use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use akaru_anilist::{BrowseFilter, MediaFormat, MediaKind as AniListKind, MediaSummary, Page};
use akaru_servers::{MediaKind, Search, SearchQuery, ServerSession};
use futures_util::{StreamExt, stream};

use crate::{
    AniListId, App, ArtworkSet, Card, CatalogError, ConnectionStatus, LocalLibraryError,
    MediaError, Route, ScopeClosed, SearchFilters, ServerError, ServerId, ServerTitleView,
    TitleKey, TitleKind, TitleTab, TitleView, TrackingError, View,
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

        Ok(merge(&filters.query, results))
    }

    pub async fn anilist_search_title(
        &self,
        id: AniListId,
        kind: AniListKind,
    ) -> Result<ServerTitleView, SearchTitleError> {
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

        Ok(cards
            .into_iter()
            .filter(|card| matches_filters(filters, card))
            .filter_map(|card| {
                let aliases = candidates
                    .get(&card.key)
                    .map_or_else(Vec::new, |entry| entry.aliases.clone());

                let hit = title_hit(card, aliases);
                (rank(&needle, &hit) < 4).then_some(hit)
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

        Ok(extensions
            .into_iter()
            .filter_map(|entry| {
                let hit = RankedHit {
                    hit: SearchHit::Extension {
                        id: entry.id.clone(),
                        name: entry.name,
                        kind: entry.kind,
                    },
                    aliases: vec![entry.id],
                };

                (rank(&needle, &hit) < 4).then_some(hit)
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
        let filter = BrowseFilter {
            kind,
            search: Some(filters.query.trim().to_owned()),
            year: filters.year,
            genres: filters.genres.clone(),
            is_adult: adult,
            formats,
            ..Default::default()
        };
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
}

fn normalize(value: &str) -> String {
    value
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn rank(query: &str, hit: &RankedHit) -> u8 {
    if query.is_empty() {
        return 4;
    }

    std::iter::once(hit.hit.title())
        .chain(hit.aliases.iter().map(String::as_str))
        .map(|title| match normalize(title) {
            title if title == query => 0,
            title if title.starts_with(query) => 1,
            title
                if query
                    .split_whitespace()
                    .all(|word| title.split_whitespace().any(|part| part.starts_with(word))) =>
            {
                2
            }
            title if query.split_whitespace().all(|word| title.contains(word)) => 3,
            _ => 4,
        })
        .min()
        .unwrap_or(4)
}

fn merge(query: &str, mut results: Vec<SourceResult>) -> SearchResponse {
    let query = normalize(query);
    let mut response = SearchResponse::default();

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

        hits.sort_by_cached_key(|hit| rank(&query, hit));
        hits.retain(|hit| match &hit.hit {
            SearchHit::Title { card, .. } => titles.insert(card.key.clone()),
            SearchHit::Extension { id, .. } => extensions.insert(id.clone()),
            SearchHit::Request(summary) => requests.insert((summary.kind, summary.tmdb_id)),
        });

        response.groups.push(SearchGroup {
            source,
            hits: hits
                .into_iter()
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
