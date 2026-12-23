use std::{
    collections::{BTreeMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use akaru_types::{AniListId, MalId, Timestamp};
use cynic::{Operation, OperationBuilder, QueryBuilder};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    AiringEpisode, AiringPage, AniList, AuthError, BrowsePage, Error, FavouritePage, ListCardMedia,
    MediaComplete, MediaDetails, MediaFormat, MediaKind, MediaSeason, MediaSort, MediaSource,
    MediaStatus, MediaSummary, MediaTag, MediaTitleInfo, RequestError, StudioDetails, UserStats,
    Viewer,
    auth::Token,
    graphql::{
        AiringQuery, AiringSort, AiringVariables, BaseById, BrowseQuery, BrowseVariables,
        CompleteAnimeById, CountryCode, DetailsById, Facets, FavouriteVariables, FavouritesQuery,
        FuzzyDateInt, GetViewer, IdByMedia, ListCardsQuery, ListCardsVariables, PageForId,
        StudioDetailsQuery, TitleInfoById, ToggleFavourite, ToggleVariables, TrendingMangaQuery,
        ViewerStats,
    },
};

const TITLE_FRESH: Duration = Duration::from_secs(24 * 3600);
const TRENDING_FRESH: Duration = Duration::from_secs(6 * 3600);
const PUBLIC_STALE: Duration = Duration::from_secs(30 * 86400);
const MEDIA_BATCH: usize = 20;
const MAX_PAGE_SIZE: u8 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub number: u16,
    pub size: u8,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            number: 1,
            size: 20,
        }
    }
}

impl Page {
    pub(crate) fn values(self) -> (i32, i32) {
        (
            i32::from(self.number.max(1)),
            i32::from(self.size.clamp(1, MAX_PAGE_SIZE)),
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct BrowseFilter {
    pub kind: MediaKind,
    pub search: Option<String>,
    pub season: Option<MediaSeason>,
    pub year: Option<u16>,
    pub formats: Vec<MediaFormat>,
    pub statuses: Vec<MediaStatus>,
    pub genres: Vec<String>,
    pub excluded_genres: Vec<String>,
    pub tags: Vec<String>,
    pub excluded_tags: Vec<String>,
    pub minimum_tag_rank: Option<u8>,
    pub minimum_score: Option<u8>,
    pub is_adult: bool,
    pub only_adult: bool,
    pub on_list: Option<bool>,
    pub sort: Vec<MediaSort>,
    pub ids: Option<Vec<AniListId>>,
    pub excluded_ids: Vec<AniListId>,
    pub first_year: Option<u16>,
    pub last_year: Option<u16>,
    pub episodes: Bounds,
    pub chapters: Bounds,
    pub minutes: Bounds,
    pub maximum_score: Option<u8>,
    pub materials: Vec<MediaSource>,
    pub countries: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub least: Option<u16>,
    pub most: Option<u16>,
}

impl Bounds {
    fn above(self) -> Option<i32> {
        self.least.map(|least| i32::from(least) - 1)
    }

    fn below(self) -> Option<i32> {
        self.most.map(|most| i32::from(most) + 1)
    }
}

#[derive(Clone, Debug, Default)]
pub struct AiringFilter {
    pub media_ids: Option<Vec<AniListId>>,
    pub after: Option<Timestamp>,
    pub before: Option<Timestamp>,
    pub upcoming_only: bool,
    pub newest_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Favourite {
    Anime(AniListId),
    Manga(AniListId),
    Character(i32),
    Staff(i32),
    Studio(i32),
}

#[derive(Clone, Debug)]
pub struct BrowseFacets {
    pub genres: Vec<String>,
    pub tags: Vec<MediaTag>,
}

impl MediaSummary {
    pub fn id(&self) -> AniListId {
        AniListId::new(u32::try_from(self.id).unwrap_or_default())
    }

    pub fn mal_id(&self) -> Option<MalId> {
        self.id_mal
            .and_then(|id| u32::try_from(id).ok())
            .filter(|id| *id != 0)
            .map(MalId::new)
    }
}

impl AiringEpisode {
    pub fn media_id(&self) -> AniListId {
        AniListId::new(u32::try_from(self.media_id).unwrap_or_default())
    }

    pub fn airing_time(&self) -> Timestamp {
        Timestamp::from_unix_millis(i64::from(self.airing_at) * 1000)
    }
}

impl Viewer {
    pub fn id(&self) -> i32 {
        self.id
    }
}

impl AniList {
    pub async fn base_media(
        &self,
        id: AniListId,
        kind: MediaKind,
    ) -> Result<Option<MediaSummary>, Error> {
        let name = match kind {
            MediaKind::Anime => "BaseAnimeById",
            MediaKind::Manga => "BaseMangaById",
        };
        let operation = OperationBuilder::<BaseById, _>::query()
            .with_operation_name(name)
            .with_variables(IdByMedia {
                id: media_id(id)?,
                kind,
            })
            .build()
            .map_err(RequestError::Build)?;

        match self.query(operation, self.optional_token().as_ref()).await {
            Ok(data) => Ok(data.media),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn complete_anime(&self, id: AniListId) -> Result<Option<MediaComplete>, Error> {
        let operation = CompleteAnimeById::build(IdByMedia {
            id: media_id(id)?,
            kind: MediaKind::Anime,
        });

        match self.query(operation, self.optional_token().as_ref()).await {
            Ok(data) => Ok(data.media),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Reuse the public, unauthenticated cache. Offline misses do not
    /// start requests, including when a stale entry is no longer usable.
    pub async fn watch_relations(
        &self,
        id: AniListId,
        offline: bool,
    ) -> Result<Option<crate::WatchRelations>, Error> {
        use crate::graphql::WatchRelationsById;

        let operation = WatchRelationsById::build(IdByMedia {
            id: media_id(id)?,
            kind: MediaKind::Anime,
        });

        if offline {
            let request = serde_json::to_string(&operation).map_err(RequestError::Encode)?;
            let key = format!("{}\n{request}", self.transport.endpoint());

            return Ok(self
                .public_cache
                .get(&key, PUBLIC_STALE)
                .and_then(|bytes| serde_json::from_slice::<WatchRelationsById>(&bytes).ok())
                .and_then(|data| data.media));
        }
        Ok(self.public_query(operation, TITLE_FRESH).await?.media)
    }

    pub async fn public_title_info(
        &self,
        id: AniListId,
        kind: MediaKind,
    ) -> Result<Option<MediaTitleInfo>, Error> {
        let operation = TitleInfoById::build(IdByMedia {
            id: media_id(id)?,
            kind,
        });
        match self.public_query(operation, TITLE_FRESH).await {
            Ok(data) => Ok(data.media),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn trending_manga(&self) -> Result<Vec<MediaSummary>, Error> {
        // Sending generic browse operators with null arguments may be
        // rejected by the upstream Manga feed. Nothing here needs a token.
        self.public_query(TrendingMangaQuery::build(()), TRENDING_FRESH)
            .await?
            .page
            .map(|page| page.media)
            .ok_or_else(|| missing("TrendingManga"))
    }

    pub async fn details(
        &self,
        id: AniListId,
        kind: MediaKind,
        page: Page,
    ) -> Result<Option<MediaDetails>, Error> {
        let name = match kind {
            MediaKind::Anime => "AnimeDetailsById",
            MediaKind::Manga => "MangaDetailsById",
        };
        let (page, per_page) = page.values();

        let operation = OperationBuilder::<DetailsById, _>::query()
            .with_operation_name(name)
            .with_variables(PageForId {
                id: media_id(id)?,
                kind,
                page,
                per_page,
            })
            .build()
            .map_err(RequestError::Build)?;

        match self.query(operation, self.optional_token().as_ref()).await {
            Ok(data) => Ok(data.media),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn batch_media(
        &self,
        ids: &[AniListId],
        kind: MediaKind,
    ) -> Result<Vec<Option<MediaSummary>>, Error> {
        let mapped = ids
            .iter()
            .copied()
            .map(media_id)
            .collect::<Result<Vec<_>, _>>()?;
        let token = self.optional_token();
        let mut results = Vec::with_capacity(ids.len());

        let mut batches: VecDeque<_> = mapped.chunks(MEDIA_BATCH).collect();

        while let Some(ids) = batches.pop_front() {
            let operation = batch_query(ids, kind)?;
            let response = self
                .transport
                .batch::<BatchMedia, _, _>(operation, token.as_ref().map(|token| &token.value))
                .await;

            match self.check_request(response, token.as_ref()) {
                Ok(data) => {
                    let mut rows = data.ok_or_else(|| missing("BatchMedia"))?;

                    results.extend(
                        (0..ids.len())
                            .map(|index| rows.remove(&format!("media_{index}")).flatten()),
                    );
                }
                Err(Error::Request(error)) if error.is_not_found() && ids.len() == 1 => {
                    results.push(None)
                }
                Err(Error::Request(error)) if error.is_not_found() => {
                    let (first, second) = ids.split_at(ids.len() / 2);

                    batches.push_front(second);
                    batches.push_front(first);
                }
                Err(error) => return Err(error),
            }
        }

        Ok(results)
    }

    /// Fetch catalogue metadata for existing list entries without changing the saved list schema.
    pub async fn list_card_media(
        &self,
        ids: &[AniListId],
        kind: MediaKind,
    ) -> Result<Vec<ListCardMedia>, Error> {
        let mut ids = ids
            .iter()
            .copied()
            .map(media_id)
            .collect::<Result<Vec<_>, _>>()?;

        ids.sort_unstable();
        ids.dedup();

        let mut media = Vec::new();

        for batch in ids.chunks(40) {
            let query = ListCardsQuery::build(ListCardsVariables {
                ids: Some(batch.iter().copied().map(Some).collect()),
                kind,
                per_page: batch.len() as i32,
            });
            let data = self.public_query(query, TITLE_FRESH).await?;

            media.extend(data.page.ok_or_else(|| missing("ListCardsQuery"))?.media);
        }

        Ok(media)
    }

    pub async fn browse(&self, filter: BrowseFilter, page: Page) -> Result<BrowsePage, Error> {
        let token = if filter.on_list.is_some() {
            Some(self.account_and_token()?.1)
        } else {
            self.optional_token()
        };

        let (page, per_page) = page.values();
        let name = match filter.kind {
            MediaKind::Anime => "ListAnime",
            MediaKind::Manga => "ListManga",
        };
        let (year, start_date_like) = match (filter.season, filter.year) {
            (Some(_), year) => (year.map(i32::from), None),
            (None, year) => (None, year.map(|year| format!("{year:04}%"))),
        };
        let sort = if filter.sort.is_empty() {
            vec![if filter.search.is_some() {
                MediaSort::SearchMatch
            } else {
                MediaSort::PopularityDesc
            }]
        } else {
            filter.sort
        };

        let variables = BrowseVariables {
            page,
            per_page,
            year,
            start_date_like,
            kind: filter.kind,
            search: filter.search,
            season: filter.season,
            formats: nonempty(filter.formats),
            statuses: nonempty(filter.statuses),
            genres: nonempty(filter.genres),
            excluded_genres: nonempty(filter.excluded_genres),
            tags: nonempty(filter.tags),
            excluded_tags: nonempty(filter.excluded_tags),
            minimum_tag_rank: filter.minimum_tag_rank.map(|rank| i32::from(rank.min(100))),
            minimum_score_exclusive: filter.minimum_score.map(|score| i32::from(score) - 1),
            is_adult: match (filter.is_adult, filter.only_adult) {
                (false, _) => Some(false),
                (true, true) => Some(true),
                (true, false) => None,
            },
            on_list: filter.on_list,
            sort: Some(sort),
            ids: filter.ids.map(id_numbers),
            excluded_ids: nonempty(id_numbers(filter.excluded_ids)),
            started_after: filter
                .first_year
                .map(|year| FuzzyDateInt(i32::from(year) * 10_000 - 1)),
            started_before: filter
                .last_year
                .map(|year| FuzzyDateInt((i32::from(year) + 1) * 10_000)),
            episodes_above: filter.episodes.above(),
            episodes_below: filter.episodes.below(),
            chapters_above: filter.chapters.above(),
            chapters_below: filter.chapters.below(),
            minutes_above: filter.minutes.above(),
            minutes_below: filter.minutes.below(),
            score_below: filter.maximum_score.map(|score| i32::from(score) + 1),
            materials: nonempty(filter.materials),
            countries: nonempty(filter.countries.into_iter().map(CountryCode).collect()),
        };
        let operation = OperationBuilder::<BrowseQuery, _>::query()
            .with_operation_name(name)
            .with_variables(variables)
            .build()
            .map_err(RequestError::Build)?;

        self.query(operation, token.as_ref())
            .await?
            .page
            .ok_or_else(|| missing(name))
    }

    pub async fn facets(&self) -> Result<BrowseFacets, Error> {
        let result = self.query(Facets::build(()), None).await?;

        Ok(BrowseFacets {
            genres: result.genres,
            tags: result.tags,
        })
    }

    pub async fn airing(&self, filter: AiringFilter, page: Page) -> Result<AiringPage, Error> {
        if filter.media_ids.as_ref().is_some_and(Vec::is_empty) {
            return Ok(AiringPage {
                page_info: None,
                airing_schedules: Vec::new(),
            });
        }

        let (page, per_page) = page.values();
        let (name, sort) = if filter.newest_first {
            ("ListRecentAnime", AiringSort::TimeDesc)
        } else {
            ("AnimeAiringSchedule", AiringSort::Time)
        };

        let variables = AiringVariables {
            page,
            per_page,
            media_ids: filter
                .media_ids
                .as_ref()
                .map(|ids| ids.iter().copied().map(media_id).collect())
                .transpose()?,
            after: filter.after.map(unix_seconds).transpose()?,
            before: filter.before.map(unix_seconds).transpose()?,
            not_yet_aired: filter.upcoming_only.then_some(true),
            sort: Some(vec![sort]),
        };
        let operation = OperationBuilder::<AiringQuery, _>::query()
            .with_operation_name(name)
            .with_variables(variables)
            .build()
            .map_err(RequestError::Build)?;

        self.query(operation, self.optional_token().as_ref())
            .await?
            .page
            .ok_or_else(|| missing(name))
    }

    pub async fn studio(&self, id: i32, page: Page) -> Result<Option<StudioDetails>, Error> {
        let (page, per_page) = page.values();

        let operation = StudioDetailsQuery::build(PageForId {
            id: positive_id(id)?,
            kind: MediaKind::Anime,
            page,
            per_page,
        });

        match self.query(operation, self.optional_token().as_ref()).await {
            Ok(data) => Ok(data.studio),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn viewer(&self) -> Result<Viewer, Error> {
        let (_, token) = self.account_and_token()?;
        let result = self.query(GetViewer::build(()), Some(&token)).await?;

        result.viewer.ok_or_else(|| missing("GetViewer"))
    }

    pub async fn viewer_statistics(&self) -> Result<UserStats, Error> {
        let (_, token) = self.account_and_token()?;
        let result = self.query(ViewerStats::build(()), Some(&token)).await?;

        result
            .viewer
            .and_then(|viewer| viewer.statistics)
            .ok_or_else(|| missing("ViewerStats"))
    }

    pub async fn favourites(&self, page: Page) -> Result<FavouritePage, Error> {
        let (_, token) = self.account_and_token()?;
        let (page, per_page) = page.values();

        let operation = FavouritesQuery::build(FavouriteVariables { page, per_page });
        let result = self.query(operation, Some(&token)).await?;

        result
            .viewer
            .and_then(|viewer| viewer.favourites)
            .ok_or_else(|| missing("Favourites"))
    }

    pub async fn toggle_favourite(&self, favourite: Favourite) -> Result<(), Error> {
        let (_, token) = self.account_and_token()?;
        let mut variables = ToggleVariables::default();

        match favourite {
            Favourite::Anime(id) => variables.anime_id = Some(media_id(id)?),
            Favourite::Manga(id) => variables.manga_id = Some(media_id(id)?),
            Favourite::Character(id) => variables.character_id = Some(positive_id(id)?),
            Favourite::Staff(id) => variables.staff_id = Some(positive_id(id)?),
            Favourite::Studio(id) => variables.studio_id = Some(positive_id(id)?),
        }

        let result = self
            .query(cynic::MutationBuilder::build(variables), Some(&token))
            .await?;
        let ToggleFavourite { result } = result;

        result.ok_or_else(|| missing("ToggleFavourite"))?;

        Ok(())
    }

    pub(crate) async fn validate_token(&self, token: &Token) -> Result<Viewer, AuthError> {
        let data = self
            .transport
            .query(GetViewer::build(()), Some(&token.value))
            .await?;

        data.viewer.ok_or(AuthError::ViewerMissing)
    }

    // Only the explicitly public read methods use this cache. Signed-in queries
    // and all mutations still go through their normal account and sync paths.
    async fn public_query<T: DeserializeOwned, V: Serialize>(
        &self,
        operation: Operation<T, V>,
        fresh: Duration,
    ) -> Result<T, Error> {
        let request = serde_json::to_string(&operation).map_err(RequestError::Encode)?;
        let key = format!("{}\n{request}", self.transport.endpoint());
        let load = |age| {
            let bytes = self.public_cache.get(&key, age)?;
            serde_json::from_slice::<T>(&bytes).ok()
        };

        if let Some(value) = load(fresh) {
            return Ok(value);
        }

        let mut hash = DefaultHasher::new();

        key.hash(&mut hash);

        let _fetch = self.public_fetch[(hash.finish() as usize) % self.public_fetch.len()]
            .lock()
            .await;

        if let Some(value) = load(fresh) {
            return Ok(value);
        }

        match self.transport.query_value(operation).await {
            Ok(raw) => {
                let value = serde_json::from_slice::<T>(&raw).map_err(RequestError::Decode)?;

                self.public_cache.put(&key, raw);
                Ok(value)
            }
            Err(error) if error.allows_cached_public_data() => {
                load(PUBLIC_STALE).ok_or_else(|| error.into())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) async fn query<T: DeserializeOwned, V: Serialize>(
        &self,
        operation: Operation<T, V>,
        token: Option<&Arc<Token>>,
    ) -> Result<T, Error> {
        let result = self
            .transport
            .query(operation, token.map(|token| &token.value))
            .await;

        self.check_request(result, token)
    }

    fn check_request<T>(
        &self,
        result: Result<T, RequestError>,
        token: Option<&Arc<Token>>,
    ) -> Result<T, Error> {
        if matches!(result, Err(RequestError::Unauthorized))
            && let Some(token) = token
        {
            self.auth.revoke(token)?;
        }

        Ok(result?)
    }

    fn optional_token(&self) -> Option<Arc<Token>> {
        self.auth.token().map(|(_, token)| token)
    }
}

type BatchMedia = BTreeMap<String, Option<MediaSummary>>;

fn batch_query(ids: &[i32], kind: MediaKind) -> Result<Operation<BaseById>, RequestError> {
    let mut query = String::from("query BatchMedia {\n");

    for (index, id) in ids.iter().copied().enumerate() {
        let checked = OperationBuilder::<BaseById, _>::query()
            .with_variables(IdByMedia { id, kind })
            .build_with_variables_inlined()?;
        let (_, root) = checked
            .query
            .split_once('{')
            .ok_or(RequestError::BatchQuery)?;
        let (selection, _) = root.rsplit_once('}').ok_or(RequestError::BatchQuery)?;

        query.push_str(&format!("media_{index}: {}\n", selection.trim()));
    }

    query.push('}');

    Ok(Operation::new(query, ()))
}

fn nonempty<T>(values: Vec<T>) -> Option<Vec<T>> {
    (!values.is_empty()).then_some(values)
}

pub(crate) fn media_id(id: AniListId) -> Result<i32, Error> {
    i32::try_from(id.get())
        .ok()
        .filter(|id| *id > 0)
        .ok_or(Error::InvalidMediaId { id })
}

pub(crate) fn positive_id(id: i32) -> Result<i32, Error> {
    (id > 0).then_some(id).ok_or(Error::InvalidRemoteId { id })
}

pub(crate) fn unix_seconds(timestamp: Timestamp) -> Result<i32, Error> {
    i32::try_from(timestamp.unix_millis().div_euclid(1000))
        .map_err(|_| Error::TimestampOutOfRange { timestamp })
}

pub(crate) fn missing(operation: &'static str) -> Error {
    Error::Request(RequestError::MissingData { operation })
}

fn id_numbers(ids: Vec<AniListId>) -> Vec<i32> {
    ids.into_iter()
        .filter_map(|id| i32::try_from(id.get()).ok())
        .collect()
}
