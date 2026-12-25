use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use akaru_anilist::{ListScope, ListStatus, MediaKind as AniListKind, MediaSeason, Page};
use akaru_servers::{Item, MediaKind, SearchQuery};
use futures_util::{StreamExt, stream};

use super::{
    LIMIT, SearchFailure, SearchHit, SearchSource, SearchSourceError,
    conditions::{LibraryChoice, ListChoice, SearchArea, SearchConditions, SearchSort},
    filters::{Candidate, SearchFacets, on_device},
    normalize, rank, with_timeout,
};
use crate::{
    AniListId, App, ArtworkSet, Availability, Card, ConnectionStatus, MediaError, Route, ServerId,
    Timestamp, TitleKey, TitleKind, TitleTab,
    catalog::anilist_card,
    media::MediaProfile,
    seerr::{MediaKind as RequestKind, MediaSummary as RequestSummary},
};

const BESIDE: usize = 4;
const SHELF: usize = 24;
const UNRELATED: u8 = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchSlot {
    Library,
    Servers,
    Anime,
    Manga,
    WebNovels,
    Music,
    Extensions,
    Requests,
}

impl SearchSlot {
    pub const ALL: &'static [Self] = &[
        Self::Library,
        Self::Servers,
        Self::Anime,
        Self::Manga,
        Self::WebNovels,
        Self::Music,
        Self::Extensions,
        Self::Requests,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Library => "your library",
            Self::Servers => "your servers",
            Self::Anime => "anime on AniList",
            Self::Manga => "manga on AniList",
            Self::WebNovels => "web novels on MangaBaka",
            Self::Music => "music",
            Self::Extensions => "extensions",
            Self::Requests => "requests",
        }
    }

    fn pages(self) -> bool {
        matches!(self, Self::Anime | Self::Manga | Self::WebNovels)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchShelf {
    Anime,
    Shows,
    Films,
    Manga,
    Novels,
    Music,
    Requests,
    Extensions,
}

impl SearchShelf {
    pub const ALL: &'static [Self] = &[
        Self::Anime,
        Self::Shows,
        Self::Films,
        Self::Manga,
        Self::Novels,
        Self::Music,
        Self::Requests,
        Self::Extensions,
    ];

    pub fn area(self) -> SearchArea {
        match self {
            Self::Anime => SearchArea::Anime,
            Self::Shows => SearchArea::Shows,
            Self::Films => SearchArea::Films,
            Self::Manga => SearchArea::Manga,
            Self::Novels => SearchArea::Novels,
            Self::Music => SearchArea::Music,
            Self::Requests => SearchArea::Requests,
            Self::Extensions => SearchArea::Extensions,
        }
    }

    pub fn label(self) -> &'static str {
        self.area().label()
    }

    fn slots(self) -> &'static [SearchSlot] {
        match self {
            Self::Anime | Self::Films => {
                &[SearchSlot::Library, SearchSlot::Servers, SearchSlot::Anime]
            }
            Self::Shows => &[SearchSlot::Library, SearchSlot::Servers],
            Self::Manga => &[SearchSlot::Manga],
            Self::Novels => &[SearchSlot::Manga, SearchSlot::WebNovels],
            Self::Music => &[SearchSlot::Music],
            Self::Requests => &[SearchSlot::Requests],
            Self::Extensions => &[SearchSlot::Extensions],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HitIdentity {
    Title(TitleKey),
    Manga(AniListId),
    WebNovel(u32),
    Extension(String),
    Request { show: bool, tmdb: u32 },
}

#[derive(Clone, Debug)]
pub struct StageHit {
    pub hit: SearchHit,
    pub identity: HitIdentity,
    pub shelf: SearchShelf,
    pub rank: u8,
    pub owned: bool,
    pub popularity: u32,
    pub alternate_title: Option<String>,
    pub credit: Option<String>,
    pub season: Option<MediaSeason>,
    pub releasing: bool,
    pub tracked_progress: Option<u32>,
}

impl StageHit {
    pub fn card(&self) -> Option<&Card> {
        match &self.hit {
            SearchHit::Title { card, .. } => Some(card),
            SearchHit::Extension { .. } | SearchHit::Request(_) => None,
        }
    }

    fn order(&self) -> (u8, bool, u8, Reverse<u32>) {
        let closeness = match self.rank {
            0 => 0,
            1 | 2 => 1,
            _ => 2,
        };

        (closeness, !self.owned, self.rank, Reverse(self.popularity))
    }

    fn learn(&mut self, other: Self) {
        self.popularity = self.popularity.max(other.popularity);
        self.rank = self.rank.min(other.rank);
        self.season = self.season.or(other.season);
        self.releasing |= other.releasing;
        self.tracked_progress = self.tracked_progress.or(other.tracked_progress);

        if self.alternate_title.is_none() {
            self.alternate_title = other.alternate_title;
        }

        let owned = other.owned;

        if let (
            SearchHit::Title { card, .. },
            SearchHit::Title {
                card: mut other, ..
            },
        ) = (&mut self.hit, other.hit)
        {
            crate::catalog_graph::extend_sources(
                &mut card.playable_sources,
                std::mem::take(&mut other.playable_sources),
            );
            fill(&mut card.artwork.poster, other.artwork.poster);
            fill(&mut card.artwork.backdrop, other.artwork.backdrop);
            fill(&mut card.artwork.logo, other.artwork.logo);
            fill(&mut card.score, other.score);
            fill(&mut card.progress, other.progress);
            fill(&mut card.server_copy, other.server_copy);
            card.watched |= other.watched;

            if card.genres.is_empty() {
                card.genres = other.genres;
            }
            if card.year == 0 {
                card.year = other.year;
            }
            if card.episode_count == 0 {
                card.episode_count = other.episode_count;
            }
        }
        self.owned |= owned;
    }
}

#[derive(Debug, Default)]
pub struct SlotAnswer {
    pub hits: Vec<StageHit>,
    pub failures: Vec<SearchFailure>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchSkip {
    pub slot: SearchSlot,
    pub filter: &'static str,
}

#[derive(Clone, Debug)]
pub struct StageShelf {
    pub shelf: SearchShelf,
    pub hits: Vec<StageHit>,
    pub total: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Stage {
    pub best: Option<StageHit>,
    pub library: Vec<StageHit>,
    pub shelves: Vec<StageShelf>,
    pub waiting: bool,
}

impl Stage {
    pub fn is_empty(&self) -> bool {
        self.best.is_none() && self.shelves.is_empty()
    }

    pub fn compose(answers: &[(SearchSlot, Option<Vec<StageHit>>)], held: &Self) -> Self {
        let mut hits = Vec::<StageHit>::new();
        let mut places = BTreeMap::<HitIdentity, usize>::new();

        for hit in answers
            .iter()
            .filter_map(|(_, hits)| hits.as_ref())
            .flatten()
        {
            if let Some(place) = places.get(&hit.identity) {
                hits[*place].learn(hit.clone());
            } else {
                places.insert(hit.identity.clone(), hits.len());
                hits.push(hit.clone());
            }
        }

        let waits = |slot: &SearchSlot| {
            answers
                .iter()
                .any(|(other, answer)| other == slot && answer.is_none())
        };
        let waiting = answers.iter().any(|(_, answer)| answer.is_none());
        let shown = held.places();

        hits.sort_by_cached_key(StageHit::order);

        let best = hits
            .iter()
            .filter(|hit| hit.rank < UNRELATED || !waiting)
            .find(|hit| hit.card().is_some())
            .map(|first| {
                held.best
                    .as_ref()
                    .and_then(|old| hits.iter().find(|hit| hit.identity == old.identity))
                    .filter(|old| {
                        let (old, first) = (old.order(), first.order());

                        (old.0, old.1) <= (first.0, first.1)
                    })
                    .unwrap_or(first)
                    .clone()
            });
        let chosen = best.as_ref().map(|hit| hit.identity.clone());

        hits.retain(|hit| Some(&hit.identity) != chosen.as_ref());
        hits.sort_by_key(|hit| shown.get(&hit.identity).copied().unwrap_or(usize::MAX));

        let library = hits
            .iter()
            .filter(|hit| hit.owned && hit.rank < UNRELATED)
            .take(BESIDE)
            .cloned()
            .collect::<Vec<_>>();
        let beside = library
            .iter()
            .map(|hit| hit.identity.clone())
            .collect::<BTreeSet<_>>();
        let mut shelves = Vec::new();

        for shelf in SearchShelf::ALL {
            let blocked = shelf.slots().iter().any(waits);
            let held = held.shelves.iter().any(|old| old.shelf == *shelf);

            if blocked && !held {
                break;
            }

            let of_shelf = hits
                .iter()
                .filter(|hit| hit.shelf == *shelf && !beside.contains(&hit.identity))
                .collect::<Vec<_>>();

            if !of_shelf.is_empty() {
                shelves.push(StageShelf {
                    shelf: *shelf,
                    total: of_shelf.len(),
                    hits: of_shelf.into_iter().take(SHELF).cloned().collect(),
                });
            }
        }

        Self {
            best,
            library,
            shelves,
            waiting,
        }
    }

    fn places(&self) -> BTreeMap<HitIdentity, usize> {
        self.library
            .iter()
            .chain(self.shelves.iter().flat_map(|shelf| &shelf.hits))
            .enumerate()
            .map(|(place, hit)| (hit.identity.clone(), place))
            .collect()
    }
}

pub fn arrange(
    conditions: &SearchConditions,
    held: &[StageHit],
    answers: Vec<StageHit>,
) -> Vec<StageHit> {
    let known = held
        .iter()
        .map(|hit| hit.identity.clone())
        .collect::<BTreeSet<_>>();
    let mut hits = Vec::<StageHit>::new();
    let mut places = BTreeMap::<HitIdentity, usize>::new();

    for hit in answers
        .into_iter()
        .filter(|hit| !known.contains(&hit.identity))
    {
        if let Some(place) = places.get(&hit.identity) {
            hits[*place].learn(hit);
        } else {
            places.insert(hit.identity.clone(), hits.len());
            hits.push(hit);
        }
    }

    let backwards = conditions.reversed;
    let number = |value: u32| if backwards { value } else { u32::MAX - value };
    let score = |hit: &StageHit| hit.card().and_then(|card| card.score).unwrap_or_default();

    match conditions.sort {
        SearchSort::Relevant if !conditions.text().is_empty() => {
            hits.sort_by_cached_key(StageHit::order);
        }
        SearchSort::Relevant => hits.sort_by_key(|hit| Reverse(score(hit))),
        SearchSort::Score => hits.sort_by_key(|hit| number(score(hit).into())),
        SearchSort::Popular => hits.sort_by_key(|hit| number(hit.popularity)),
        SearchSort::Trending => {}
        SearchSort::Year => {
            hits.sort_by_key(|hit| number(hit.card().map_or(0, |card| card.year).into()))
        }
        SearchSort::Title => {
            hits.sort_by_cached_key(|hit| hit.hit.title().to_lowercase());

            if backwards {
                hits.reverse();
            }
        }
    }
    hits
}

struct Knowledge {
    owned: BTreeMap<TitleKey, Card>,
    sample: bool,
    lists: BTreeMap<TitleKey, (ListChoice, u32)>,
}

impl Knowledge {
    fn holds(&self, card: &Card) -> bool {
        !card.playable_sources.is_empty() || (!self.sample && self.owned.contains_key(&card.key))
    }
}

impl App {
    pub fn search_facets(&self) -> SearchFacets {
        let owned = self.library_titles();
        let genres = owned
            .values()
            .flat_map(|card| card.genres.iter().cloned())
            .collect::<BTreeSet<_>>();
        let servers = self
            .media_profile()
            .map(|(_, profile)| {
                profile
                    .summaries()
                    .into_iter()
                    .map(|server| (server.id, server.name))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let areas = SearchArea::ALL
            .iter()
            .copied()
            .filter(|area| match area {
                SearchArea::Music => self.has_music(),
                SearchArea::Requests => matches!(self.seerr_account(), Ok(Some(_))),
                SearchArea::Extensions => self.extensions().is_ok_and(|store| {
                    store
                        .searchable_extensions()
                        .is_ok_and(|all| !all.is_empty())
                }),
                _ => true,
            })
            .collect();

        SearchFacets {
            genres: genres.into_iter().collect(),
            tags: Vec::new(),
            servers,
            areas,
            adult: self.search_allows_adult(),
            lists: self.search_list_account()
                || !self.listed(AniListKind::Anime).is_empty()
                || !self.listed(AniListKind::Manga).is_empty(),
            this_year: this_year(),
        }
    }

    pub fn search_library(&self) -> Vec<Card> {
        self.library_titles().into_values().collect()
    }

    pub fn search_slots(&self, conditions: &SearchConditions) -> Vec<SearchSlot> {
        SearchSlot::ALL
            .iter()
            .copied()
            .filter(|slot| {
                self.slot_wanted(*slot, conditions) && conditions.unanswered(*slot).is_none()
            })
            .collect()
    }

    pub fn search_skips(&self, conditions: &SearchConditions) -> Vec<SearchSkip> {
        SearchSlot::ALL
            .iter()
            .copied()
            .filter(|slot| {
                *slot != SearchSlot::Extensions || conditions.area == SearchArea::Extensions
            })
            .filter(|slot| self.slot_wanted(*slot, conditions))
            .filter_map(|slot| {
                conditions
                    .unanswered(slot)
                    .map(|filter| SearchSkip { slot, filter })
            })
            .collect()
    }

    pub async fn search_slot(
        &self,
        slot: SearchSlot,
        conditions: &SearchConditions,
        page: u16,
    ) -> SlotAnswer {
        if page > 1 && !slot.pages() {
            return SlotAnswer::default();
        }

        let (source, result) = match slot {
            SearchSlot::Servers => return self.server_answer(conditions, false).await,
            SearchSlot::Music => return self.server_answer(conditions, true).await,
            SearchSlot::Library => (
                SearchSource::LocalLibrary,
                Ok((self.library_hits(conditions), false)),
            ),
            SearchSlot::Anime => (
                SearchSource::AniListAnime,
                with_timeout(self.anilist_hits(conditions, AniListKind::Anime, page)).await,
            ),
            SearchSlot::Manga => (
                SearchSource::AniListManga,
                with_timeout(self.anilist_hits(conditions, AniListKind::Manga, page)).await,
            ),
            SearchSlot::WebNovels => (
                SearchSource::MangaBaka,
                with_timeout(self.web_novel_hits(conditions, page)).await,
            ),
            SearchSlot::Extensions => (
                SearchSource::InstalledExtensions,
                self.extension_hits(conditions).map(|hits| (hits, false)),
            ),
            SearchSlot::Requests => (
                SearchSource::Requests,
                with_timeout(self.request_hits(conditions))
                    .await
                    .map(|hits| (hits, false)),
            ),
        };

        match result {
            Ok((hits, has_more)) => SlotAnswer {
                hits,
                has_more,
                failures: Vec::new(),
            },
            Err(error) => SlotAnswer {
                failures: vec![SearchFailure { source, error }],
                ..Default::default()
            },
        }
    }

    fn slot_wanted(&self, slot: SearchSlot, conditions: &SearchConditions) -> bool {
        let area = conditions.area;
        let typed = !conditions.text().is_empty();
        let online = !self.synthetic_catalog && !self.is_offline_mode();
        let everything = area == SearchArea::Everything;
        let owned = matches!(
            conditions.library,
            Some(LibraryChoice::Owned | LibraryChoice::Device | LibraryChoice::Server(_))
        ) || conditions.downloaded == Some(true);
        let answered = conditions.unanswered(SearchSlot::Library).is_none();

        let remote = online && !(owned && answered);

        match slot {
            SearchSlot::Library => {
                conditions.library != Some(LibraryChoice::Missing)
                    && matches!(
                        area,
                        SearchArea::Everything
                            | SearchArea::Anime
                            | SearchArea::Films
                            | SearchArea::Shows
                    )
            }
            SearchSlot::Servers => {
                online
                    && typed
                    && !matches!(
                        conditions.library,
                        Some(LibraryChoice::Missing | LibraryChoice::Device)
                    )
                    && conditions.downloaded != Some(true)
                    && self.has_servers()
                    && matches!(
                        area,
                        SearchArea::Everything
                            | SearchArea::Anime
                            | SearchArea::Films
                            | SearchArea::Shows
                    )
            }
            SearchSlot::Anime => {
                remote
                    && conditions.has_formats_of(AniListKind::Anime)
                    && matches!(
                        area,
                        SearchArea::Everything | SearchArea::Anime | SearchArea::Films
                    )
            }
            SearchSlot::Manga => {
                remote
                    && conditions.has_formats_of(AniListKind::Manga)
                    && !owned
                    && matches!(
                        area,
                        SearchArea::Everything | SearchArea::Manga | SearchArea::Novels
                    )
            }
            SearchSlot::WebNovels => {
                remote
                    && !owned
                    && typed
                    && matches!(area, SearchArea::Everything | SearchArea::Novels)
                    && (conditions.formats.is_empty()
                        || conditions
                            .formats
                            .contains(&super::conditions::ReleaseFormat::Novel))
            }
            SearchSlot::Music => {
                online
                    && typed
                    && !matches!(
                        conditions.library,
                        Some(LibraryChoice::Missing | LibraryChoice::Device)
                    )
                    && (everything || area == SearchArea::Music)
                    && self.has_music()
            }
            SearchSlot::Extensions => {
                typed && !owned && (everything || area == SearchArea::Extensions)
            }
            SearchSlot::Requests => {
                online
                    && typed
                    && !owned
                    && (everything || area == SearchArea::Requests)
                    && matches!(self.seerr_account(), Ok(Some(_)))
            }
        }
    }

    fn has_servers(&self) -> bool {
        self.media_profile()
            .is_ok_and(|(_, profile)| !profile.summaries().is_empty())
    }

    fn has_music(&self) -> bool {
        self.media_profile().is_ok_and(|(_, profile)| {
            profile.sessions().iter().any(|session| {
                session.source.music().is_some() && session.source.search().is_some()
            })
        })
    }

    fn search_allows_adult(&self) -> bool {
        self.scope
            .current_profile()
            .is_some_and(|profile| profile.settings().interface.content.adult_content)
    }

    fn search_list_account(&self) -> bool {
        self.tracking()
            .and_then(|tracking| tracking.anilist_active_scope())
            .is_ok_and(|scope| scope == ListScope::Account)
    }

    fn library_titles(&self) -> BTreeMap<TitleKey, Card> {
        let profile = self.scope.current_profile();
        let mut cards = if self.synthetic_catalog {
            self.catalog.query(&Default::default())
        } else {
            self.graph_cards(&Default::default())
        };

        if let Some(profile) = &profile {
            for card in &mut cards {
                crate::catalog::apply_server_watch(profile, card);
            }
        }

        cards
            .into_iter()
            .map(|card| (card.key.clone(), card))
            .collect()
    }

    fn knowledge(&self) -> Knowledge {
        Knowledge {
            owned: self.library_titles(),
            sample: self.synthetic_catalog,
            lists: self
                .listed(AniListKind::Anime)
                .into_iter()
                .map(|(id, entry)| (TitleKey::AniList(id), entry))
                .collect(),
        }
    }

    fn listed(&self, kind: AniListKind) -> BTreeMap<AniListId, (ListChoice, u32)> {
        let entries = self.tracking().and_then(|tracking| {
            let scope = tracking.anilist_active_scope()?;

            Ok(tracking.anilist()?.snapshot(scope, kind)?.entries)
        });

        entries
            .unwrap_or_default()
            .into_iter()
            .map(|entry| {
                let choice = match entry.status {
                    ListStatus::Planning => ListChoice::Planned,
                    ListStatus::Current | ListStatus::Repeating => ListChoice::Watching,
                    ListStatus::Completed => ListChoice::Finished,
                    ListStatus::Paused | ListStatus::Dropped => ListChoice::Listed,
                };

                (entry.key.id, (choice, entry.progress))
            })
            .collect()
    }

    fn library_hits(&self, conditions: &SearchConditions) -> Vec<StageHit> {
        let knowledge = self.knowledge();
        let candidates = self.local.candidates.read();
        let needle = normalize(conditions.text());
        let mut scratch = String::new();

        knowledge
            .owned
            .values()
            .filter_map(|card| {
                let listed = knowledge.lists.get(&card.key).copied();
                let owned = knowledge.holds(card);

                let candidate = Candidate {
                    card,
                    owned,
                    list: listed.map(|(choice, _)| choice),
                };

                if !conditions.accepts(&candidate) {
                    return None;
                }

                let aliases = candidates
                    .get(&card.key)
                    .map_or(&[][..], |entry| entry.aliases.as_slice());
                let rank = if needle.is_empty() {
                    UNRELATED
                } else {
                    rank(
                        &needle,
                        &card.title,
                        aliases.iter().map(String::as_str),
                        &mut scratch,
                    )
                };

                if !needle.is_empty() && rank == UNRELATED {
                    return None;
                }

                Some(StageHit {
                    owned,
                    tracked_progress: listed.map(|(_, progress)| progress),
                    ..title_stage_hit(card.clone(), rank)
                })
            })
            .collect()
    }

    async fn anilist_hits(
        &self,
        conditions: &SearchConditions,
        kind: AniListKind,
        page: u16,
    ) -> Result<(Vec<StageHit>, bool), SearchSourceError> {
        let tracking = self.tracking()?;
        let client = tracking.anilist()?;
        let account = self.search_list_account();
        let mut knowledge = self.knowledge();
        let lists = self.listed(kind);
        let mut filter = conditions.browse(kind, self.search_allows_adult());
        let chosen = lists
            .iter()
            .filter(|(_, (choice, _))| {
                conditions.list == Some(*choice)
                    || conditions.watched == Some(true) && *choice == ListChoice::Finished
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();

        if kind == AniListKind::Manga {
            knowledge.owned.clear();
        }

        match conditions.list {
            Some(ListChoice::Listed) if account => filter.on_list = Some(true),
            Some(ListChoice::Unlisted) if account => filter.on_list = Some(false),
            Some(ListChoice::Listed) => filter.ids = Some(lists.keys().copied().collect()),
            Some(ListChoice::Unlisted) => filter.excluded_ids.extend(lists.keys()),
            Some(_) => filter.ids = Some(chosen.clone()),
            None => {}
        }
        match conditions.watched {
            Some(true) => filter.ids = Some(chosen),
            Some(false) => filter.excluded_ids.extend(
                lists
                    .iter()
                    .filter(|(_, (choice, _))| *choice == ListChoice::Finished)
                    .map(|(id, _)| *id),
            ),
            None => {}
        }

        let owned = |choice: Option<&LibraryChoice>, downloaded: bool| {
            knowledge
                .owned
                .values()
                .filter(|card| choice.is_none_or(|choice| choice.fits(card, knowledge.holds(card))))
                .filter(|card| !downloaded || on_device(card))
                .filter_map(|card| match card.key {
                    TitleKey::AniList(id) => Some(id),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        match &conditions.library {
            Some(LibraryChoice::Missing) => {
                filter
                    .excluded_ids
                    .extend(owned(Some(&LibraryChoice::Owned), false));
            }
            Some(choice) => narrow(&mut filter.ids, owned(Some(choice), false)),
            None => {}
        }
        match conditions.downloaded {
            Some(true) => narrow(&mut filter.ids, owned(None, true)),
            Some(false) => filter.excluded_ids.extend(owned(None, true)),
            None => {}
        }

        if filter.ids.as_ref().is_some_and(Vec::is_empty) {
            return Ok((Vec::new(), false));
        }

        let answer = client
            .browse(
                filter,
                Page {
                    number: page,
                    size: LIMIT,
                },
            )
            .await?;
        let has_more = answer
            .page_info
            .and_then(|info| info.has_next_page)
            .unwrap_or_default();
        let needle = normalize(conditions.text());
        let mut scratch = String::new();

        let hits = answer
            .media
            .into_iter()
            .filter_map(|media| {
                let id = media.id();
                let season = media.season;
                let releasing = media.status == Some(akaru_anilist::MediaStatus::Releasing);
                let popularity = media
                    .popularity
                    .and_then(|popularity| u32::try_from(popularity).ok())
                    .unwrap_or_default();
                let novel = media.format == Some(akaru_anilist::MediaFormat::Novel);
                let (mut card, aliases) = anilist_card(media, kind)?;

                let rank = rank(
                    &needle,
                    &card.title,
                    aliases.iter().map(String::as_str),
                    &mut scratch,
                );
                let listed = lists.get(&id).copied();

                if let Some(copy) = knowledge.owned.get(&card.key) {
                    card.playable_sources.clone_from(&copy.playable_sources);
                    card.server_copy.clone_from(&copy.server_copy);
                    card.progress.clone_from(&copy.progress);
                    card.watched = copy.watched;
                }

                let owned = knowledge.holds(&card);
                let candidate = Candidate {
                    card: &card,
                    owned,
                    list: listed.map(|(choice, _)| choice),
                };

                if !conditions.confirms(&candidate) {
                    return None;
                }

                let alternate_title = aliases.into_iter().find(|alias| alias != &card.title);
                let mut hit = title_stage_hit(card, rank);

                if kind == AniListKind::Manga {
                    hit.identity = HitIdentity::Manga(id);
                    hit.shelf = if novel {
                        SearchShelf::Novels
                    } else {
                        SearchShelf::Manga
                    };
                    if let SearchHit::Title { route, .. } = &mut hit.hit {
                        *route = Route::MangaTitle { id };
                    }
                }
                Some(StageHit {
                    owned,
                    popularity,
                    alternate_title,
                    season,
                    releasing,
                    tracked_progress: listed.map(|(_, progress)| progress),
                    ..hit
                })
            })
            .collect();

        Ok((hits, has_more))
    }

    async fn web_novel_hits(
        &self,
        conditions: &SearchConditions,
        page: u16,
    ) -> Result<(Vec<StageHit>, bool), SearchSourceError> {
        let catalogue = self.novel_catalogue(crate::NovelKind::WebNovel).await?;
        let lists = [crate::NovelList::Search(conditions.text().to_owned())];
        let genre = conditions.genres.with.first().map(String::as_str);

        let mut pages = catalogue.pages(&lists, genre, u32::from(page)).await?;

        let Some(results) = pages.pop() else {
            return Ok((Vec::new(), false));
        };
        let needle = normalize(conditions.text());
        let mut scratch = String::new();

        let hits = results
            .books
            .into_iter()
            .filter_map(|book| {
                let crate::CatalogueBook::Web(book) = book else {
                    return None;
                };
                let rank = rank(&needle, &book.title, std::iter::empty(), &mut scratch);
                let card = Card {
                    key: TitleKey::Custom {
                        source: crate::ExtensionId::new("mangabaka"),
                        item: crate::CustomItemId::new(book.id.to_string()),
                    },
                    title: book.title,
                    kind: TitleKind::Manga,
                    year: book.year.parse().unwrap_or_default(),
                    score: book
                        .score
                        .parse::<f32>()
                        .ok()
                        .map(|score| (score * 10.).round() as u8),
                    artwork: ArtworkSet {
                        poster: Some(book.cover),
                        backdrop: (!book.banner.is_empty()).then_some(book.banner),
                        ..Default::default()
                    },
                    genres: book.genres,
                    episode_count: 0,
                    watched: false,
                    progress: None,
                    playable_sources: Vec::new(),
                    server_copy: None,
                    episode: None,
                };

                if !conditions.accepts(&Candidate {
                    card: &card,
                    owned: false,
                    list: None,
                }) {
                    return None;
                }

                let mut hit = plain_hit(
                    HitIdentity::WebNovel(book.id),
                    SearchShelf::Novels,
                    rank,
                    SearchHit::Title {
                        card: Box::new(card),
                        route: Route::Novels,
                    },
                );

                hit.popularity = book.votes;
                Some(hit)
            })
            .collect();

        Ok((hits, results.next.is_some()))
    }

    fn extension_hits(
        &self,
        conditions: &SearchConditions,
    ) -> Result<Vec<StageHit>, SearchSourceError> {
        let needle = normalize(conditions.text());
        let mut scratch = String::new();

        Ok(self
            .extensions()?
            .searchable_extensions()?
            .into_iter()
            .filter_map(|entry| {
                let rank = rank(&needle, &entry.name, [entry.id.as_str()], &mut scratch);

                (rank < UNRELATED).then(|| {
                    plain_hit(
                        HitIdentity::Extension(entry.id.clone()),
                        SearchShelf::Extensions,
                        rank,
                        SearchHit::Extension {
                            id: entry.id,
                            name: entry.name,
                            kind: entry.kind,
                        },
                    )
                })
            })
            .collect())
    }

    async fn request_hits(
        &self,
        conditions: &SearchConditions,
    ) -> Result<Vec<StageHit>, SearchSourceError> {
        let found = self.seerr_search(conditions.text()).await?;
        let needle = normalize(conditions.text());
        let mut scratch = String::new();

        Ok(found
            .into_iter()
            .filter(|summary| request_fits(conditions, summary))
            .map(|summary| {
                let rank = rank(&needle, &summary.title, [], &mut scratch);
                let identity = HitIdentity::Request {
                    show: summary.kind == RequestKind::Show,
                    tmdb: summary.tmdb_id,
                };

                plain_hit(
                    identity,
                    SearchShelf::Requests,
                    rank,
                    SearchHit::Request(Box::new(summary)),
                )
            })
            .collect())
    }

    async fn server_answer(&self, conditions: &SearchConditions, music: bool) -> SlotAnswer {
        let mut answer = SlotAnswer::default();

        let (media, profile) = match self.media_profile() {
            Ok(pair) => pair,
            Err(error) => {
                answer.failures.push(SearchFailure {
                    source: SearchSource::MediaServers,
                    error: error.into(),
                });
                return answer;
            }
        };

        if let Err(error) = with_timeout(async { Ok(profile.restore(&media).await?) }).await {
            answer.failures.push(SearchFailure {
                source: SearchSource::MediaServers,
                error,
            });
            return answer;
        }

        let servers = profile.summaries().into_iter().filter(
            |server| !matches!(&conditions.library, Some(LibraryChoice::Server(id)) if id != &server.id),
        );
        let mut results = stream::iter(servers)
            .map(|server| {
                let profile = &profile;

                async move {
                    let online = server.status == ConnectionStatus::Online;
                    let hits = with_timeout(async {
                        if !online {
                            return Err(MediaError::ServerUnavailable(server.id.clone()).into());
                        }

                        if music {
                            music_items(profile, &server.id, conditions.text()).await
                        } else {
                            title_items(profile, &server.id, conditions).await
                        }
                    })
                    .await;

                    (server, hits)
                }
            })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;

        results.sort_by(|(first, _), (second, _)| first.id.cmp(&second.id));

        let needle = normalize(conditions.text());
        let knowledge = self.knowledge();
        let mut scratch = String::new();

        for (server, result) in results {
            let items = match result {
                Ok(items) => items,
                Err(error) => {
                    answer.failures.push(SearchFailure {
                        source: SearchSource::Server {
                            id: server.id,
                            name: server.name,
                        },
                        error,
                    });
                    continue;
                }
            };

            for item in items {
                let rank = rank(&needle, &item.title, [], &mut scratch);

                if music {
                    if conditions
                        .years
                        .is_open()
                        .then_some(true)
                        .or_else(|| {
                            let year = u16::try_from(item.year?).ok()?;

                            Some(conditions.years.holds(year))
                        })
                        .unwrap_or_default()
                    {
                        answer.hits.extend(music_hit(&server.id, item, rank));
                    }
                    continue;
                }

                let mut card = profile.remember(item);

                card.key = self.canonical_title(&card.key);
                card.kind = crate::catalog_graph::shelf_title_kind(card.kind, &card.key);

                let listed = knowledge.lists.get(&card.key).copied();
                let candidate = Candidate {
                    card: &card,
                    owned: true,
                    list: listed.map(|(choice, _)| choice),
                };

                if conditions.accepts(&candidate) {
                    answer.hits.push(StageHit {
                        owned: true,
                        tracked_progress: listed.map(|(_, progress)| progress),
                        ..title_stage_hit(card, rank)
                    });
                }
            }
        }
        answer
    }
}

fn this_year() -> u16 {
    time::OffsetDateTime::from_unix_timestamp(Timestamp::now().unix_millis() / 1000)
        .ok()
        .and_then(|now| u16::try_from(now.year()).ok())
        .unwrap_or(2026)
}

async fn title_items(
    profile: &MediaProfile,
    server: &ServerId,
    conditions: &SearchConditions,
) -> Result<Vec<Item>, SearchSourceError> {
    let kind = match conditions.area {
        SearchArea::Films => Some(MediaKind::Movie),
        SearchArea::Shows => Some(MediaKind::Series),
        _ => None,
    };
    let items = server_items(profile, server, conditions.text(), kind).await?;

    Ok(items
        .into_iter()
        .filter(|item| matches!(item.kind, MediaKind::Movie | MediaKind::Series))
        .collect())
}

async fn music_items(
    profile: &MediaProfile,
    server: &ServerId,
    text: &str,
) -> Result<Vec<Item>, SearchSourceError> {
    let (artists, albums) = tokio::try_join!(
        server_items(profile, server, text, Some(MediaKind::Artist)),
        server_items(profile, server, text, Some(MediaKind::Album)),
    )?;

    Ok(artists
        .into_iter()
        .filter(|item| item.kind == MediaKind::Artist)
        .chain(
            albums
                .into_iter()
                .filter(|item| item.kind == MediaKind::Album),
        )
        .collect())
}

async fn server_items(
    profile: &MediaProfile,
    server: &ServerId,
    text: &str,
    kind: Option<MediaKind>,
) -> Result<Vec<Item>, SearchSourceError> {
    let session = profile.session(server)?;
    let search = session
        .source
        .search()
        .ok_or_else(|| MediaError::Capability {
            server: session.id.clone(),
            capability: "Search",
        })?;
    let query = SearchQuery {
        term: text.to_owned(),
        library: None,
        kind,
        limit: u32::from(LIMIT),
    };

    Ok(search
        .search_items(&query)
        .await
        .map_err(MediaError::from)?)
}

fn music_hit(server: &ServerId, item: Item, rank: u8) -> Option<StageHit> {
    let route = match item.kind {
        MediaKind::Artist => Route::Artist {
            server: server.clone(),
            item: item.id.clone(),
        },
        MediaKind::Album => Route::Album {
            server: server.clone(),
            item: item.id.clone(),
        },
        _ => return None,
    };
    let credit = match item.kind {
        MediaKind::Artist => "Artist".to_owned(),
        _ => item.series_title.unwrap_or_else(|| "Album".to_owned()),
    };
    let card = Card {
        key: item.key.clone(),
        title: item.title,
        kind: TitleKind::Show,
        year: item
            .year
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or_default(),
        score: None,
        artwork: ArtworkSet {
            backdrop: None,
            ..item.artwork
        },
        genres: item.genres,
        episode_count: 0,
        watched: false,
        progress: None,
        playable_sources: vec![Availability::ServerItem {
            server: server.clone(),
            item: item.id,
            version: None,
        }],
        server_copy: None,
        episode: None,
    };

    Some(StageHit {
        credit: Some(credit),
        owned: true,
        ..plain_hit(
            HitIdentity::Title(item.key),
            SearchShelf::Music,
            rank,
            SearchHit::Title {
                card: Box::new(card),
                route,
            },
        )
    })
}

pub(super) fn title_stage_hit(card: Card, rank: u8) -> StageHit {
    let shelf = match (card.kind, &card.key) {
        (TitleKind::Movie, _) => SearchShelf::Films,
        (TitleKind::Manga, _) => SearchShelf::Manga,
        (TitleKind::Anime, _) | (TitleKind::Show, TitleKey::AniList(_)) => SearchShelf::Anime,
        (TitleKind::Show, _) => SearchShelf::Shows,
    };
    let route = Route::Title {
        key: card.key.clone(),
        tab: TitleTab::Library,
    };

    StageHit {
        owned: !card.playable_sources.is_empty(),
        ..plain_hit(
            HitIdentity::Title(card.key.clone()),
            shelf,
            rank,
            SearchHit::Title {
                card: Box::new(card),
                route,
            },
        )
    }
}

fn plain_hit(identity: HitIdentity, shelf: SearchShelf, rank: u8, hit: SearchHit) -> StageHit {
    StageHit {
        hit,
        identity,
        shelf,
        rank,
        owned: false,
        popularity: 0,
        alternate_title: None,
        credit: None,
        season: None,
        releasing: false,
        tracked_progress: None,
    }
}

fn request_fits(conditions: &SearchConditions, summary: &RequestSummary) -> bool {
    let kind = match conditions.area {
        SearchArea::Films => summary.kind == RequestKind::Movie,
        SearchArea::Shows => summary.kind == RequestKind::Show,
        _ => true,
    };
    let year = conditions.years.is_open()
        || summary
            .year
            .is_some_and(|year| conditions.years.holds(year));
    let score = conditions.score.is_open()
        || conditions
            .score
            .holds((summary.vote_average * 10.0).round() as u16);

    kind && year && score
}

fn narrow(ids: &mut Option<Vec<AniListId>>, allowed: Vec<AniListId>) {
    *ids = Some(match ids.take() {
        Some(ids) => ids.into_iter().filter(|id| allowed.contains(id)).collect(),
        None => allowed,
    });
}

fn fill<T>(place: &mut Option<T>, value: Option<T>) {
    if place.is_none() {
        *place = value;
    }
}
