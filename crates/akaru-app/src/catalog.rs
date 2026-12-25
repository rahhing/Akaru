mod anilist_card;

use std::{collections::BTreeSet, future::Future, pin::Pin, sync::Arc, vec::IntoIter};

use akaru_core::{DomainEvent, ProfileSession, ScopeClosed, ViewScope};
use akaru_types::{
    ArtworkSet, Availability, CustomItemId, EpisodeRef, ExtensionId, LocalFileId, MediaDuration,
    TitleKey, TitleKind,
};
use parking_lot::Mutex;
use tokio::sync::broadcast::error::RecvError;

pub(crate) use self::anilist_card::anilist_card;
use crate::{MediaError, Subscription, Vector, View, ViewSubscription, ViewUpdate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub key: TitleKey,
    pub title: String,
    pub kind: TitleKind,
    pub year: u16,
    pub score: Option<u8>,
    pub artwork: ArtworkSet,
    pub genres: Vec<String>,
    pub episode_count: u32,
    pub watched: bool,
    pub progress: Option<Progress>,
    pub playable_sources: Vec<Availability>,
    pub server_copy: Option<TitleKey>,
    pub episode: Option<SeriesEpisode>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeriesEpisode {
    pub series: Option<String>,
    pub season: Option<u32>,
    pub number: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub episode: EpisodeRef,
    pub position: MediaDuration,
    pub duration: MediaDuration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeCard {
    pub title_key: TitleKey,
    pub reference: EpisodeRef,
    pub season: Option<u32>,
    pub title: String,
    pub overview: String,
    pub thumbnail: Option<String>,
    pub duration: Option<MediaDuration>,
    pub availability: Vec<Availability>,
}

impl EpisodeCard {
    pub fn server_items(&self) -> impl Iterator<Item = TitleKey> {
        self.availability.iter().filter_map(|source| match source {
            Availability::ServerItem { server, item, .. } => Some(TitleKey::Server {
                server: server.clone(),
                item: item.clone(),
            }),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryQuery {
    pub search: String,
    pub genre: Option<String>,
    pub kind: Option<TitleKind>,
    pub sort: LibrarySort,
    pub page_size: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySort {
    #[default]
    CatalogOrder,
    Title,
    Newest,
    Score,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub first_visible: usize,
    pub last_visible: usize,
}

#[derive(Clone)]
pub struct CollectionView {
    view: View<Card>,
    paging: Arc<Mutex<Paging>>,
    remote: Option<RemotePaging>,
    total: Arc<Mutex<Option<usize>>>,
}

struct Paging {
    cards: IntoIter<Card>,
    page_size: usize,
    viewport: Option<Viewport>,
    profile: Option<Arc<ProfileSession>>,
}

type PageFuture = Pin<Box<dyn Future<Output = Result<RemotePage, MediaError>> + Send>>;
type PageLoader = Arc<dyn Fn(u32) -> PageFuture + Send + Sync>;

#[derive(Clone, Debug)]
pub enum CollectionStatus {
    Ready,
    Loading,
    Exhausted,
    Failed(Arc<MediaError>),
}

#[derive(Clone)]
struct RemotePaging {
    cursor: Arc<Mutex<Option<u32>>>,
    status: View<CollectionStatus>,
    load: PageLoader,
}

pub(crate) struct RemotePage {
    pub(crate) cards: Vec<Card>,
    pub(crate) next: Option<u32>,
    pub(crate) total: Option<u32>,
}

impl CollectionView {
    pub(crate) fn new(
        scope: ViewScope,
        cards: Vec<Card>,
        page_size: usize,
        profile: Option<Arc<ProfileSession>>,
    ) -> Self {
        Self::build(scope, cards, page_size, profile, false)
    }

    fn build(
        scope: ViewScope,
        mut cards: Vec<Card>,
        page_size: usize,
        profile: Option<Arc<ProfileSession>>,
        server: bool,
    ) -> Self {
        let total = cards.len();
        let events = profile.as_ref().map(|session| session.subscribe_events());
        let page_size = page_size.clamp(1, 1000);
        let remaining = if server {
            Vec::new()
        } else {
            cards.split_off(cards.len().min(page_size))
        };

        if let Some(session) = &profile {
            for card in &mut cards {
                if server {
                    apply_server_watch(session, card);
                } else {
                    card.watched = session.is_watched(&card.key);
                }
            }
        }

        let view = View::new(scope, cards);

        if let (Some(mut events), Some(session)) = (events, profile.as_ref()) {
            let weak = view.weak();
            let session = Arc::clone(session);

            let _task = view.state().scope.spawn(async move {
                loop {
                    let updated = match events.recv().await {
                        Ok(DomainEvent::WatchStateChanged { title, .. }) => Some(title),
                        Ok(_) => continue,
                        Err(RecvError::Lagged(_)) => None,
                        Err(RecvError::Closed) => break,
                    };
                    let Some(view) = weak.upgrade() else { break };
                    let mut values = view.values.lock();

                    let mut transaction = values.transaction();

                    for index in 0..transaction.len() {
                        let card = &transaction[index];

                        if updated.as_ref().is_some_and(|title| title != &card.key) {
                            continue;
                        }

                        let watched = if server {
                            let Some(watched) = session.watched_state(&card.key) else {
                                continue;
                            };

                            watched
                        } else {
                            session.is_watched(&card.key)
                        };

                        let clear_resume =
                            server && watched && session.server_resume_cleared(&card.key);
                        if card.watched != watched || (clear_resume && card.progress.is_some()) {
                            let mut next = card.clone();

                            next.watched = watched;
                            if clear_resume {
                                next.progress = None;
                            }
                            transaction.set(index, next);
                        }
                    }

                    transaction.commit();
                }
            });
        }

        Self {
            view,
            paging: Arc::new(Mutex::new(Paging {
                cards: remaining.into_iter(),
                page_size,
                viewport: None,
                profile: if server { None } else { profile },
            })),
            remote: None,
            total: Arc::new(Mutex::new(Some(total))),
        }
    }

    pub(crate) fn server(scope: ViewScope, cards: Vec<Card>, profile: Arc<ProfileSession>) -> Self {
        Self::build(scope, cards, 1000, Some(profile), true)
    }

    pub(crate) fn paged(
        scope: ViewScope,
        first: RemotePage,
        profile: Arc<ProfileSession>,
        load: PageLoader,
    ) -> Self {
        let status = if first.next.is_some() {
            CollectionStatus::Ready
        } else {
            CollectionStatus::Exhausted
        };
        let status = View::new(scope.child(), [status]);
        let mut collection = Self::server(scope, first.cards, profile);

        *collection.total.lock() = first.total.map(|count| count as usize).or_else(|| {
            first
                .next
                .is_none()
                .then(|| collection.view.snapshot().len())
        });
        collection.remote = Some(RemotePaging {
            cursor: Arc::new(Mutex::new(first.next)),
            status,
            load,
        });

        collection
    }

    pub fn total_count(&self) -> Option<usize> {
        *self.total.lock()
    }

    pub fn paging_status(&self) -> Option<&View<CollectionStatus>> {
        self.remote.as_ref().map(|remote| &remote.status)
    }

    pub(crate) fn replace(&self, cards: Vec<Card>) {
        let mut values = self.view.state().values.lock();

        *self.total.lock() = Some(cards.len());
        values.truncate(cards.len());

        let shown = values.len();
        let mut cards = cards.into_iter();

        for (index, card) in cards.by_ref().take(shown).enumerate() {
            if values[index] != card {
                values.set(index, card);
            }
        }

        let added = cards.collect::<Vector<_>>();

        if !added.is_empty() {
            values.append(added);
        }
    }

    fn load_remote(&self, remote: &RemotePaging) -> bool {
        let mut cursor = remote.cursor.lock();

        let Some(offset) = cursor.take() else {
            return false;
        };

        remote
            .status
            .state()
            .values
            .lock()
            .set(0, CollectionStatus::Loading);

        let remote = remote.clone();
        let weak = self.view.weak();
        let total = self.total.clone();

        let work = self.view.state().scope.spawn(async move {
            let result = (remote.load)(offset).await;
            let Some(view) = weak.upgrade() else { return };
            let mut cursor = remote.cursor.lock();

            let status = match result {
                Ok(page) => {
                    let mut values = view.values.lock();

                    let mut seen: BTreeSet<_> =
                        values.iter().map(|card| card.key.clone()).collect();

                    values.append(
                        page.cards
                            .into_iter()
                            .filter(|card| seen.insert(card.key.clone()))
                            .collect(),
                    );

                    *cursor = page.next;
                    if let Some(count) = page
                        .total
                        .map(|count| count as usize)
                        .or_else(|| page.next.is_none().then(|| values.len()))
                    {
                        *total.lock() = Some(count);
                    }

                    if cursor.is_some() {
                        CollectionStatus::Ready
                    } else {
                        CollectionStatus::Exhausted
                    }
                }
                Err(error) => {
                    *cursor = Some(offset);

                    CollectionStatus::Failed(Arc::new(error))
                }
            };

            remote.status.state().values.lock().set(0, status);
        });

        work.is_ok()
    }

    pub fn view(&self) -> &View<Card> {
        &self.view
    }

    pub fn subscribe(&self) -> Result<ViewSubscription<Card>, ScopeClosed> {
        self.view.subscribe()
    }

    pub fn subscribe_with(
        &self,
        callback: impl FnMut(ViewUpdate<Card>) + Send + 'static,
    ) -> Result<Subscription<Card>, ScopeClosed> {
        self.view.subscribe_with(callback)
    }

    pub fn load_more(&self) -> bool {
        if self.view.state().scope.cancellation().is_cancelled() {
            return false;
        }

        if let Some(remote) = &self.remote {
            return self.load_remote(remote);
        }

        let mut paging = self.paging.lock();
        let mut values = self.view.state().values.lock();
        let count = paging.cards.len().min(paging.page_size);

        if count == 0 {
            return false;
        }

        let profile = paging.profile.clone();
        let cards = paging
            .cards
            .by_ref()
            .take(count)
            .map(|mut card| {
                if let Some(profile) = &profile {
                    card.watched = profile.is_watched(&card.key);
                }

                card
            })
            .collect();

        values.append(cards);

        true
    }

    pub fn set_viewport(&self, first_visible: usize, last_visible: usize) {
        if first_visible > last_visible {
            return;
        }

        self.paging.lock().viewport = Some(Viewport {
            first_visible,
            last_visible,
        });

        let loaded = self.view.state().values.lock().len();

        if last_visible.saturating_add(5) >= loaded {
            self.load_more();
        }
    }

    pub fn viewport(&self) -> Option<Viewport> {
        self.paging.lock().viewport
    }
}

pub(crate) fn apply_server_watch(profile: &ProfileSession, card: &mut Card) {
    if let Some(watched) = profile.watched_state(&card.key) {
        card.watched = watched;

        if watched && profile.server_resume_cleared(&card.key) {
            card.progress = None;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailKind {
    ContinueWatching,
    OnDeck,
    RecentlyAdded,
    Trending,
    NewThisSeason,
    Movies,
}

#[derive(Clone)]
pub struct CatalogRail {
    pub kind: RailKind,
    pub title: String,
    pub cards: CollectionView,
}

pub struct HomeView {
    pub hero: CollectionView,
    pub continue_watching: CollectionView,
    pub trending: CollectionView,
    pub aired_recently: View<EpisodeCard>,
    pub rails: Vec<CatalogRail>,
    pub genres: Vec<String>,
    pub layout: akaru_core::settings::HomeLayout,
}

#[derive(Clone)]
pub struct TitleView {
    pub card: Card,
    pub overview: String,
    pub episodes: View<EpisodeCard>,
}

pub struct SpotlightView {
    pub results: CollectionView,
}

const SYNTHETIC_COUNT: usize = 1_000;

pub(crate) struct Catalog {
    entries: Vec<Card>,
}

struct Seed {
    title: &'static str,
    kind: TitleKind,
    genres: &'static [&'static str],
    overview: &'static str,
}

const SEEDS: &[Seed] = &[
    Seed {
        title: "Glass Harbor",
        kind: TitleKind::Anime,
        genres: &["Mystery", "Fantasy"],
        overview: "A dockside courier follows a string of impossible deliveries to the city beneath the tide.",
    },
    Seed {
        title: "Orbit of Ash",
        kind: TitleKind::Anime,
        genres: &["Action", "Science Fiction"],
        overview: "A salvager and an obsolete navigation program race to decode the signal left by a missing fleet.",
    },
    Seed {
        title: "The Last Lantern",
        kind: TitleKind::Movie,
        genres: &["Adventure", "Drama"],
        overview: "Two estranged siblings carry a lantern across the mountains to keep an old promise.",
    },
    Seed {
        title: "Paper Moons",
        kind: TitleKind::Anime,
        genres: &["Romance", "Slice of Life"],
        overview: "The volunteers who reopen a neighborhood planetarium discover how much can change over one summer.",
    },
    Seed {
        title: "Rook Line",
        kind: TitleKind::Show,
        genres: &["Mystery", "Thriller"],
        overview: "A night-shift dispatcher pieces together what happened on a train that never reached its next stop.",
    },
    Seed {
        title: "Garden of Borrowed Hours",
        kind: TitleKind::Anime,
        genres: &["Fantasy", "Drama"],
        overview: "A gardener can save an hour of someone else's day, but every hour has to go somewhere.",
    },
    Seed {
        title: "Signal from Tomorrow",
        kind: TitleKind::Movie,
        genres: &["Science Fiction", "Thriller"],
        overview: "A weather station intercepts warnings dated one day ahead.",
    },
    Seed {
        title: "Halfway to Winter",
        kind: TitleKind::Anime,
        genres: &["Comedy", "Slice of Life"],
        overview: "Two cooks keep a mountain hostel open through an unusually long winter.",
    },
    Seed {
        title: "Blue Meridian",
        kind: TitleKind::Show,
        genres: &["Adventure", "Action"],
        overview: "A crew maps the currents between remote islands and finds a coastline missing from every chart.",
    },
    Seed {
        title: "Under the Quiet Sky",
        kind: TitleKind::Movie,
        genres: &["Romance", "Drama"],
        overview: "An astronomer comes home for an eclipse that lasts as long as an unfinished conversation.",
    },
    Seed {
        title: "Clockwork District",
        kind: TitleKind::Anime,
        genres: &["Action", "Comedy"],
        overview: "An apprentice mechanic keeps a district running while its machines develop opinions of their own.",
    },
    Seed {
        title: "Echo Atlas",
        kind: TitleKind::Anime,
        genres: &["Adventure", "Fantasy"],
        overview: "A mapmaker records echoes that reveal places the city has forgotten.",
    },
];

const EPISODE_NAMES: &[&str] = &[
    "A Door Left Open",
    "The First Signal",
    "Long Way Home",
    "A Name on the Map",
    "Low Water",
    "An Hour to Spare",
    "A Perfect Circle",
    "Out of Range",
    "After the Storm",
    "The Quiet Part",
    "No Way Back",
    "First Light",
];

pub(crate) fn filter_cards(
    cards: impl IntoIterator<Item = Card>,
    query: &LibraryQuery,
) -> Vec<Card> {
    let search = query.search.trim().to_lowercase();
    let mut cards: Vec<_> = cards
        .into_iter()
        .filter(|card| {
            query.kind.is_none_or(|kind| card.kind == kind)
                && query.genre.as_ref().is_none_or(|genre| {
                    card.genres
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(genre))
                })
                && (search.is_empty() || card.title.to_lowercase().contains(&search))
        })
        .collect();

    match query.sort {
        LibrarySort::CatalogOrder => {}
        LibrarySort::Title => cards.sort_by(|first, second| first.title.cmp(&second.title)),
        LibrarySort::Newest => cards.sort_by_key(|card| std::cmp::Reverse(card.year)),
        LibrarySort::Score => cards.sort_by_key(|card| std::cmp::Reverse(card.score)),
    }

    cards
}

impl Catalog {
    pub(crate) fn new(synthetic: bool) -> Self {
        let count = if synthetic { SYNTHETIC_COUNT } else { 0 };
        let entries = (0..count).map(Self::make_card).collect();

        Self { entries }
    }

    fn key(index: usize) -> TitleKey {
        TitleKey::Custom {
            source: ExtensionId::new("akaru-synthetic"),
            item: CustomItemId::new(index.to_string()),
        }
    }

    fn make_card(index: usize) -> Card {
        let seed = &SEEDS[index % SEEDS.len()];
        let collection = index / SEEDS.len();

        let title = if collection == 0 {
            seed.title.to_owned()
        } else {
            format!("{} · Volume {}", seed.title, collection + 1)
        };
        let season_episodes = if seed.kind == TitleKind::Show { 8 } else { 12 };
        let episode_count = if seed.kind == TitleKind::Movie {
            1
        } else {
            season_episodes
        };
        let reference = if seed.kind == TitleKind::Movie {
            EpisodeRef::Movie
        } else {
            EpisodeRef::Main {
                number: 2 + index as u32 % 5,
            }
        };
        let progress = (index < 8).then_some(Progress {
            episode: reference,
            position: MediaDuration::from_millis(130_000 + 72_000 * index as u64),
            duration: Self::duration(seed.kind),
        });
        let artwork = ArtworkSet {
            poster: Some(format!("https://picsum.photos/seed/akaru-{index}/360/540")),
            backdrop: Some(format!("https://picsum.photos/seed/akaru-{index}/1440/640")),
            logo: None,
        };
        let playable_sources = if index.is_multiple_of(5) {
            Vec::new()
        } else {
            vec![Availability::LocalFile(LocalFileId::new(format!(
                "synthetic-title-{index}"
            )))]
        };

        Card {
            key: Self::key(index),
            title,
            kind: seed.kind,
            year: 2026 - index as u16 % 18,
            score: Some(98 - (index * 7 % 33) as u8),
            artwork,
            genres: seed
                .genres
                .iter()
                .map(|genre| (*genre).to_owned())
                .collect(),
            episode_count,
            watched: false,
            progress,
            playable_sources,
            server_copy: None,
            episode: None,
        }
    }

    pub(crate) fn duration(kind: TitleKind) -> MediaDuration {
        let minutes = match kind {
            TitleKind::Movie => 104,
            TitleKind::Show => 42,
            TitleKind::Anime | TitleKind::Manga => 24,
        };

        MediaDuration::from_millis(minutes * 60_000)
    }

    fn make_episode(card: &Card, index: usize, number: u32) -> EpisodeCard {
        let reference = if card.kind == TitleKind::Movie {
            EpisodeRef::Movie
        } else {
            EpisodeRef::Main { number }
        };
        let title = if card.kind == TitleKind::Movie {
            card.title.clone()
        } else {
            EPISODE_NAMES[number as usize - 1].to_owned()
        };
        let availability = card
            .playable_sources
            .iter()
            .map(|source| match source {
                Availability::LocalFile(_) => Availability::LocalFile(LocalFileId::new(format!(
                    "synthetic-title-{index}-episode-{number}"
                ))),
                other => other.clone(),
            })
            .collect();

        EpisodeCard {
            title_key: card.key.clone(),
            reference,
            season: None,
            title,
            overview: SEEDS[index % SEEDS.len()].overview.to_owned(),
            thumbnail: Some(format!(
                "https://picsum.photos/seed/akaru-{index}-episode-{number}/480/270"
            )),
            duration: Some(Self::duration(card.kind)),
            availability,
        }
    }

    fn entry_index(&self, key: &TitleKey) -> Option<usize> {
        let TitleKey::Custom { source, item } = key else {
            return None;
        };
        let index = item.as_str().parse::<usize>().ok()?;

        (source.as_str() == "akaru-synthetic"
            && self.entries.get(index).is_some_and(|card| &card.key == key))
        .then_some(index)
    }

    pub(crate) fn title(
        &self,
        key: &TitleKey,
        scope: ViewScope,
        profile: Option<&ProfileSession>,
    ) -> Option<TitleView> {
        let index = self.entry_index(key)?;
        let mut card = self.entries[index].clone();

        if let Some(profile) = profile {
            card.watched = profile.is_watched(key);
        }

        let episodes =
            (1..=card.episode_count).map(|number| Self::make_episode(&card, index, number));

        Some(TitleView {
            episodes: View::new(scope, episodes),
            overview: SEEDS[index % SEEDS.len()].overview.to_owned(),
            card,
        })
    }

    pub(crate) fn query(&self, query: &LibraryQuery) -> Vec<Card> {
        filter_cards(self.entries.iter().cloned(), query)
    }

    pub(crate) fn rail(&self, kind: RailKind) -> Vec<Card> {
        self.entries
            .iter()
            .filter(|card| match kind {
                RailKind::ContinueWatching => card.progress.is_some(),
                RailKind::Trending => true,
                RailKind::OnDeck | RailKind::RecentlyAdded => false,
                RailKind::NewThisSeason => card.year == 2026,
                RailKind::Movies => card.kind == TitleKind::Movie,
            })
            .take(24)
            .cloned()
            .collect()
    }

    pub(crate) fn genres(&self) -> Vec<String> {
        self.entries
            .iter()
            .flat_map(|card| card.genres.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(crate) fn recent_episodes(&self) -> Vec<EpisodeCard> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, card)| card.kind != TitleKind::Movie)
            .take(12)
            .map(|(index, card)| Self::make_episode(card, index, 2 + index as u32 % 5))
            .collect()
    }
}
