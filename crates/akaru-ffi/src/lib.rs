mod errors;
mod media;
mod types;

use std::sync::Arc;

use akaru_app::{
    App, LibraryQuery as AppLibraryQuery, LibrarySort as AppLibrarySort, ProfilePin,
    SearchError as AppSearchError, SearchHit, SearchScope, SecretError, SecretId, SecretStore,
    SecretValue, VectorDiff, ViewUpdate,
};
pub use errors::*;
pub use media::*;
pub use types::*;

uniffi::setup_scaffolding!();

#[derive(uniffi::Record)]
pub struct StartConfig {
    pub database_path: String,
    pub synthetic_catalog: bool,
}

#[uniffi::export(with_foreign)]
pub trait PlatformServices: Send + Sync {
    fn read_secret(&self, id: String) -> Result<Option<Vec<u8>>, PlatformError>;
    fn write_secret(&self, id: String, value: Vec<u8>) -> Result<(), PlatformError>;
    fn delete_secret(&self, id: String) -> Result<(), PlatformError>;
}

struct PlatformSecretStore(Arc<dyn PlatformServices>);

impl SecretStore for PlatformSecretStore {
    fn get(&self, id: &SecretId) -> Result<Option<SecretValue>, SecretError> {
        self.0
            .read_secret(id.as_str().to_owned())
            .map(|bytes| bytes.map(SecretValue::new))
            .map_err(|error| map_platform(error, SecretError::PlatformRead))
    }

    fn set(&self, id: &SecretId, value: &SecretValue) -> Result<(), SecretError> {
        self.0
            .write_secret(id.as_str().to_owned(), value.expose().to_vec())
            .map_err(|error| map_platform(error, SecretError::PlatformWrite))
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
        self.0
            .delete_secret(id.as_str().to_owned())
            .map_err(|error| map_platform(error, SecretError::PlatformDelete))
    }
}

fn map_platform(error: PlatformError, operation: SecretError) -> SecretError {
    match error {
        PlatformError::Unavailable => SecretError::Unavailable,
        PlatformError::Rejected | PlatformError::Callback => operation,
    }
}

#[derive(uniffi::Object)]
pub struct Akaru {
    app: App,
}

#[uniffi::export(async_runtime = "tokio")]
impl Akaru {
    #[uniffi::constructor]
    pub async fn start(
        config: StartConfig,
        platform: Arc<dyn PlatformServices>,
    ) -> Result<Arc<Self>, StartError> {
        let config = akaru_app::StartConfig {
            database_path: config.database_path.into(),
            synthetic_catalog: config.synthetic_catalog,
        };
        let app = App::start(config, Arc::new(PlatformSecretStore(platform))).await?;

        Ok(Arc::new(Self { app }))
    }

    #[uniffi::constructor]
    pub fn synthetic() -> Result<Arc<Self>, StartError> {
        Ok(Arc::new(Self {
            app: App::synthetic()?,
        }))
    }

    pub fn home(&self) -> Arc<HomeView> {
        Arc::new(HomeView(self.app.home()))
    }

    pub fn library(&self, query: LibraryQuery) -> Arc<CollectionView> {
        Arc::new(CollectionView(self.app.library(query.into())))
    }

    pub fn title(&self, key: TitleKey) -> Option<Arc<TitleView>> {
        self.app.title(&key).map(|view| Arc::new(TitleView(view)))
    }

    pub async fn spotlight_overview(&self, key: TitleKey) -> Option<String> {
        if matches!(key, TitleKey::Server { .. }) {
            return self
                .app
                .load_spotlight_title(key)
                .await
                .map(|(_, overview)| overview);
        }

        self.app.title(&key).map(|view| view.overview)
    }

    pub fn spotlight(&self, query: String) -> Arc<SpotlightView> {
        Arc::new(SpotlightView(self.app.spotlight(query)))
    }

    pub fn actions(&self, key: TitleKey) -> Result<Vec<ItemAction>, ActionError> {
        Ok(self
            .app
            .actions(&key)?
            .into_iter()
            .map(|item| ItemAction {
                action: item.action,
                unavailable: item.availability.err(),
            })
            .collect())
    }

    pub async fn perform(&self, action: MediaAction) -> Result<ActionOutcome, ActionError> {
        Ok(self.app.perform(action).await?)
    }

    pub fn resolve_route(&self, url: String) -> Result<Route, RouteError> {
        Ok(self.app.resolve_route(&url)?)
    }

    pub fn active_profile(&self) -> Option<Profile> {
        self.app.active_profile()
    }

    pub async fn create_profile(
        &self,
        name: String,
        pin: Option<String>,
    ) -> Result<Profile, ProfileError> {
        Ok(self
            .app
            .create_profile(name, pin.map(ProfilePin::new))
            .await?)
    }

    pub async fn list_profiles(&self) -> Result<Vec<Profile>, ProfileError> {
        Ok(self.app.list_profiles().await?)
    }

    pub async fn switch_profile(
        &self,
        id: ProfileId,
        pin: Option<String>,
    ) -> Result<Profile, ProfileError> {
        Ok(self
            .app
            .switch_profile(id, pin.map(ProfilePin::new))
            .await?)
    }

    pub async fn rename_profile(&self, name: String) -> Result<Profile, ProfileError> {
        Ok(self.app.rename_profile(name).await?)
    }

    pub async fn set_profile_pin(&self, pin: Option<String>) -> Result<Profile, ProfileError> {
        Ok(self.app.set_profile_pin(pin.map(ProfilePin::new)).await?)
    }

    pub async fn finish_profile_setup(&self) -> Result<Profile, ProfileError> {
        Ok(self.app.finish_profile_setup().await?)
    }

    pub async fn search_server(
        &self,
        server: ServerId,
        query: String,
    ) -> Result<Vec<Card>, ServerSearchError> {
        let filters = SearchFilters {
            query,
            ..SearchFilters::default()
        };
        let response = self
            .app
            .search(filters, SearchScope::Server(server))
            .await
            .map_err(|error| match error {
                AppSearchError::ProfileRequired => ServerSearchError::ProfileRequired,
                AppSearchError::ProfileClosed => ServerSearchError::ProfileClosed,
            })?;

        if !response.failures.is_empty() {
            return Err(ServerSearchError::ServerUnavailable);
        }

        Ok(response
            .groups
            .into_iter()
            .flat_map(|group| group.hits)
            .filter_map(|hit| match hit {
                SearchHit::Title { card, .. } => Some(*card),
                SearchHit::Extension { .. } | SearchHit::Request(_) => None,
            })
            .collect())
    }

    pub fn settings(&self) -> Result<ProfileSettings, ProfileError> {
        Ok(self.app.settings()?)
    }

    pub async fn set_settings(&self, settings: ProfileSettings) -> Result<(), ProfileError> {
        Ok(self.app.set_settings(settings).await?)
    }

    pub async fn shutdown(&self) {
        self.app.shutdown().await;
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ServerSearchError {
    #[error("select a profile to search")]
    ProfileRequired,
    #[error("the search profile closed")]
    ProfileClosed,
    #[error("the media server could not complete the search")]
    ServerUnavailable,
}

#[derive(uniffi::Record)]
pub struct ItemAction {
    pub action: MediaAction,
    pub unavailable: Option<ActionUnavailable>,
}

#[derive(uniffi::Enum)]
pub enum CatalogSort {
    CatalogOrder,
    Title,
    Newest,
    Score,
}

#[derive(uniffi::Record)]
pub struct LibraryQuery {
    pub search: String,
    pub genre: Option<String>,
    pub kind: Option<TitleKind>,
    pub sort: CatalogSort,
    pub page_size: Option<u32>,
}

impl From<LibraryQuery> for AppLibraryQuery {
    fn from(query: LibraryQuery) -> Self {
        Self {
            search: query.search,
            genre: query.genre,
            kind: query.kind,
            sort: match query.sort {
                CatalogSort::CatalogOrder => AppLibrarySort::CatalogOrder,
                CatalogSort::Title => AppLibrarySort::Title,
                CatalogSort::Newest => AppLibrarySort::Newest,
                CatalogSort::Score => AppLibrarySort::Score,
            },
            page_size: query.page_size.map(|size| size as usize),
        }
    }
}

#[derive(uniffi::Object)]
pub struct HomeView(akaru_app::HomeView);

#[derive(uniffi::Record)]
pub struct CatalogRail {
    pub kind: RailKind,
    pub title: String,
    pub cards: Arc<CollectionView>,
}

#[uniffi::export]
impl HomeView {
    pub fn hero(&self) -> Arc<CollectionView> {
        Arc::new(CollectionView(self.0.hero.clone()))
    }

    pub fn continue_watching(&self) -> Arc<CollectionView> {
        Arc::new(CollectionView(self.0.continue_watching.clone()))
    }

    pub fn trending(&self) -> Arc<CollectionView> {
        Arc::new(CollectionView(self.0.trending.clone()))
    }

    pub fn aired_recently(&self) -> Vec<EpisodeCard> {
        self.0.aired_recently.snapshot().into_iter().collect()
    }

    pub fn rails(&self) -> Vec<CatalogRail> {
        self.0
            .rails
            .iter()
            .map(|rail| CatalogRail {
                kind: rail.kind,
                title: rail.title.clone(),
                cards: Arc::new(CollectionView(rail.cards.clone())),
            })
            .collect()
    }

    pub fn genres(&self) -> Vec<String> {
        self.0.genres.clone()
    }

    pub fn layout(&self) -> HomeLayout {
        self.0.layout.clone()
    }
}

#[derive(uniffi::Object)]
pub struct TitleView(akaru_app::TitleView);

#[uniffi::export]
impl TitleView {
    pub fn card(&self) -> Card {
        self.0.card.clone()
    }

    pub fn overview(&self) -> String {
        self.0.overview.clone()
    }

    pub fn episodes(&self) -> Vec<EpisodeCard> {
        self.0.episodes.snapshot().into_iter().collect()
    }
}

#[derive(uniffi::Object)]
pub struct SpotlightView(akaru_app::SpotlightView);

#[uniffi::export]
impl SpotlightView {
    pub fn results(&self) -> Arc<CollectionView> {
        Arc::new(CollectionView(self.0.results.clone()))
    }
}

#[derive(uniffi::Object)]
pub struct CollectionView(akaru_app::CollectionView);

#[uniffi::export]
impl CollectionView {
    pub fn subscribe(
        &self,
        listener: Arc<dyn CollectionListener>,
    ) -> Result<Arc<Subscription>, SubscriptionError> {
        let mut length = 0;

        let subscription = self
            .0
            .subscribe_with(move |update| {
                listener.on_batch(card_batch(update, &mut length));
            })
            .map_err(|_| SubscriptionError::ScopeClosed)?;

        Ok(Arc::new(Subscription(subscription)))
    }

    pub fn load_more(&self) -> bool {
        self.0.load_more()
    }

    pub fn set_viewport(&self, first_visible: u32, last_visible: u32) {
        self.0
            .set_viewport(first_visible as usize, last_visible as usize);
    }
}

#[derive(uniffi::Object)]
pub struct Subscription(akaru_app::Subscription<Card>);

#[uniffi::export]
impl Subscription {
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SubscriptionError {
    #[error("collection view scope is closed")]
    ScopeClosed,
}

#[uniffi::export(with_foreign)]
pub trait CollectionListener: Send + Sync {
    fn on_batch(&self, diffs: Vec<CardDiff>);
}

#[derive(uniffi::Enum)]
pub enum CardDiff {
    Reset { cards: Vec<Card> },
    Append { cards: Vec<Card> },
    Insert { index: u32, card: Card },
    Set { index: u32, card: Card },
    Remove { index: u32 },
    Truncate { length: u32 },
    Clear,
}

fn index_u32(index: usize) -> u32 {
    u32::try_from(index).expect("collection indices fit in a u32")
}

fn card_batch(update: ViewUpdate<Card>, length: &mut u32) -> Vec<CardDiff> {
    let diffs = match update {
        ViewUpdate::Snapshot(values) => vec![VectorDiff::Reset { values }],
        ViewUpdate::Diffs(diffs) => diffs,
    };

    diffs
        .into_iter()
        .map(|diff| match diff {
            VectorDiff::Reset { values } => {
                *length = index_u32(values.len());
                CardDiff::Reset {
                    cards: values.into_iter().collect(),
                }
            }

            VectorDiff::Append { values } => {
                *length += index_u32(values.len());
                CardDiff::Append {
                    cards: values.into_iter().collect(),
                }
            }

            VectorDiff::Clear => {
                *length = 0;
                CardDiff::Clear
            }

            VectorDiff::PushFront { value } => {
                *length += 1;
                CardDiff::Insert {
                    index: 0,
                    card: value,
                }
            }

            VectorDiff::PushBack { value } => {
                *length += 1;
                CardDiff::Append { cards: vec![value] }
            }

            VectorDiff::PopFront => {
                *length -= 1;
                CardDiff::Remove { index: 0 }
            }

            VectorDiff::PopBack => {
                *length -= 1;
                CardDiff::Truncate { length: *length }
            }

            VectorDiff::Insert { index, value } => {
                *length += 1;
                CardDiff::Insert {
                    index: index_u32(index),
                    card: value,
                }
            }

            VectorDiff::Set { index, value } => CardDiff::Set {
                index: index_u32(index),
                card: value,
            },

            VectorDiff::Remove { index } => {
                *length -= 1;
                CardDiff::Remove {
                    index: index_u32(index),
                }
            }

            VectorDiff::Truncate { length: next } => {
                *length = index_u32(next);
                CardDiff::Truncate { length: *length }
            }
        })
        .collect()
}
