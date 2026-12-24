pub mod bridge;
mod data_directory;
pub mod diagnostics;
mod events;
mod moving_home;
mod profiles;
pub mod records;
mod scope;
pub mod settings;

use std::{future::Future, path::PathBuf, sync::Arc, thread};

use akaru_secrets::SecretStore;
use akaru_store::{Store, StoreError};
use akaru_types::{ProfileId, TitleKey};
#[cfg(target_os = "android")]
pub use data_directory::keep_data_in;
pub use data_directory::{
    DataDirectoryError, cache_directory, data_directory, downloads_directory, pictures_directory,
    runtime_directory,
};
pub use events::DomainEvent;
pub use moving_home::{present_path, remembered_path};
use parking_lot::RwLock;
pub use profiles::{
    MAX_AVATAR_BYTES, Profile, ProfileDetails, ProfileError, ProfileKind, ProfilePin,
    ProfileSession,
};
pub use scope::{ScopeClosed, ViewScope};
pub use settings::{ProfileSettings, SettingsError};
use tokio::{
    runtime::{Builder, Runtime},
    sync::{Mutex, broadcast},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{events::EventBus, profiles::Profiles, scope::ScopeTasks};

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not initialize the application runtime")]
    Runtime(#[source] std::io::Error),
    #[error("could not open application storage")]
    Store(#[from] StoreError),
    #[error("could not initialize profiles")]
    Profiles(#[from] ProfileError),
    #[error("startup task failed")]
    StartupTask(#[from] tokio::task::JoinError),
    #[error("could not open the download engine")]
    Downloads(#[source] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum BridgeStartError {
    #[error(transparent)]
    Start(#[from] StartError),
    #[error("could not import the first-launch bridge bundle")]
    Import(#[from] bridge::BridgeError),
}

struct CoreRuntime(Option<Runtime>);

impl CoreRuntime {
    fn new() -> Result<Self, StartError> {
        let workers = thread::available_parallelism()
            .map_or(2, |cores| cores.get().saturating_sub(1).clamp(2, 6));
        let runtime = Builder::new_multi_thread()
            .worker_threads(workers)
            .thread_name("akaru-core")
            .enable_all()
            .build()
            .map_err(StartError::Runtime)?;

        Ok(Self(Some(runtime)))
    }

    fn runtime(&self) -> &Runtime {
        self.0.as_ref().expect("application runtime is live")
    }
}

impl Drop for CoreRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

struct ApplicationState {
    tasks: ScopeTasks,
    profiles: Arc<Profiles>,
    store: Arc<Store>,
    active: RwLock<Option<Arc<ProfileSession>>>,
    operations: Mutex<()>,
    events: EventBus,
}

pub struct AppScope {
    state: Arc<ApplicationState>,
    _runtime: CoreRuntime,
}

impl AppScope {
    pub async fn open(path: PathBuf, secrets: Arc<dyn SecretStore>) -> Result<Self, StartError> {
        let (scope, ()) = Self::open_inner(path, secrets, |_| Ok::<_, StartError>(())).await?;

        Ok(scope)
    }

    pub async fn open_with_bridge(
        path: PathBuf,
        secrets: Arc<dyn SecretStore>,
        data_directory: PathBuf,
    ) -> Result<(Self, Option<bridge::FirstLaunchImport>), BridgeStartError> {
        Self::open_inner(path, secrets, move |store| {
            Ok(bridge::first_launch(store, &data_directory)?)
        })
        .await
    }

    async fn open_inner<T, E>(
        path: PathBuf,
        secrets: Arc<dyn SecretStore>,
        before_profiles: impl FnOnce(&Store) -> Result<T, E> + Send + 'static,
    ) -> Result<(Self, T), E>
    where
        T: Send + 'static,
        E: From<StartError> + Send + 'static,
    {
        let runtime = CoreRuntime::new()?;
        let tasks = ScopeTasks::new(runtime.runtime().handle().clone());

        let (state, imported) = runtime
            .runtime()
            .spawn_blocking(move || -> Result<_, E> {
                let store = Store::open(path).map_err(StartError::Store)?;
                let imported = before_profiles(&store)?;
                let state = Self::initialize(tasks, store, secrets)?;

                Ok((state, imported))
            })
            .await
            .map_err(StartError::StartupTask)??;

        Ok((
            Self {
                state,
                _runtime: runtime,
            },
            imported,
        ))
    }

    pub fn in_memory(secrets: Arc<dyn SecretStore>) -> Result<Self, StartError> {
        let runtime = CoreRuntime::new()?;
        let tasks = ScopeTasks::new(runtime.runtime().handle().clone());
        let state = Self::initialize(tasks, Store::in_memory()?, secrets)?;

        Ok(Self {
            state,
            _runtime: runtime,
        })
    }

    fn initialize(
        tasks: ScopeTasks,
        store: Store,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Arc<ApplicationState>, StartError> {
        let store = Arc::new(store);
        let profiles = Arc::new(Profiles::new(store.clone(), secrets)?);
        let stored_profiles = profiles.list()?;
        let default_profile = stored_profiles
            .iter()
            .filter(|profile| !profile.pin_required)
            .max_by_key(|profile| profile.last_used_at);
        let preference_owner = stored_profiles
            .iter()
            .find(|profile| !profile.pin_required)
            .or_else(|| stored_profiles.first());

        if let Some(owner) = preference_owner {
            records::migrate_player_preferences(&store, &owner.id)?;
        }

        let active = default_profile
            .map(|profile| {
                profiles
                    .open_session(tasks.child(), &profile.id, None)
                    .map(Arc::new)
            })
            .transpose()?;

        Ok(Arc::new(ApplicationState {
            tasks,
            profiles,
            store,
            active: RwLock::new(active),
            operations: Mutex::new(()),
            events: EventBus::default(),
        }))
    }

    pub fn current_profile(&self) -> Option<Arc<ProfileSession>> {
        self.state.active.read().clone()
    }

    pub fn store(&self) -> Arc<Store> {
        self.state.store.clone()
    }

    pub fn records(&self) -> Result<records::CoreRecords, StoreError> {
        records::CoreRecords::new(&self.state.store)
    }

    pub fn view_scope(&self) -> ViewScope {
        ViewScope::new(&self.state.tasks)
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.state.tasks.cancellation()
    }

    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.state.tasks.runtime()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<DomainEvent> {
        self.state.events.subscribe()
    }

    pub fn emit(&self, event: DomainEvent) {
        self.state.events.emit(event);
    }

    pub fn event_sink(&self) -> impl Fn(DomainEvent) + Send + Sync + 'static {
        let events = self.state.events.clone();

        move |event| events.emit(event)
    }

    pub fn spawn<F>(&self, future: F) -> Result<JoinHandle<Option<F::Output>>, ScopeClosed>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.state.tasks.spawn(future)
    }

    pub async fn shutdown(&self) {
        self.state.tasks.shutdown().await;
    }

    pub async fn create_profile(
        &self,
        name: String,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        let state = Arc::clone(&self.state);

        self.run(async move {
            let profiles = Arc::clone(&state.profiles);
            let profile = state
                .tasks
                .spawn_blocking(move || profiles.create(name, pin))?
                .await??;

            state.events.emit(DomainEvent::ProfileCreated {
                profile: profile.id.clone(),
            });

            Ok(profile)
        })
        .await
    }

    pub async fn list_profiles(&self) -> Result<Vec<Profile>, ProfileError> {
        let profiles = Arc::clone(&self.state.profiles);

        self.state
            .tasks
            .spawn_blocking(move || profiles.list())?
            .await?
    }

    pub async fn switch_profile(
        &self,
        id: ProfileId,
        pin: Option<ProfilePin>,
    ) -> Result<Profile, ProfileError> {
        let state = Arc::clone(&self.state);

        self.run(async move {
            let _operation = state.operations.lock().await;
            let profiles = Arc::clone(&state.profiles);
            let store = Arc::clone(&state.store);
            let child = state.tasks.child();

            let next = state
                .tasks
                .spawn_blocking(move || {
                    let session = profiles.open_session(child, &id, pin)?;

                    records::migrate_player_preferences(&store, &id)?;
                    session.refresh(profiles.touch(&id)?);

                    Ok::<_, ProfileError>(session)
                })?
                .await??;
            let profile = next.summary();
            let previous = state.active.read().clone();

            if let Some(previous) = &previous {
                previous.tasks.shutdown().await;
            }

            *state.active.write() = Some(Arc::new(next));

            state.events.emit(DomainEvent::ProfileSwitched {
                previous: previous.map(|session| session.profile().id.clone()),
                current: profile.id.clone(),
            });

            Ok(profile)
        })
        .await
    }

    pub async fn rename_profile(&self, name: String) -> Result<Profile, ProfileError> {
        self.edit_current(move |profiles, id| profiles.rename(id, &name))
            .await
    }

    pub async fn set_profile_pin(&self, pin: Option<ProfilePin>) -> Result<Profile, ProfileError> {
        self.edit_current(move |profiles, id| profiles.set_pin(id, pin))
            .await
    }

    pub async fn set_profile_avatar(
        &self,
        image: Option<Vec<u8>>,
    ) -> Result<Profile, ProfileError> {
        self.edit_current(move |profiles, id| profiles.set_avatar(id, image))
            .await
    }

    pub async fn finish_profile_setup(&self) -> Result<Profile, ProfileError> {
        self.edit_current(|profiles, id| profiles.finish_setup(id))
            .await
    }

    pub async fn profile_avatar(&self, id: ProfileId) -> Result<Option<Vec<u8>>, ProfileError> {
        let profiles = Arc::clone(&self.state.profiles);

        self.state
            .tasks
            .spawn_blocking(move || profiles.avatar(&id))?
            .await?
    }

    pub async fn delete_profile(&self) -> Result<ProfileId, ProfileError> {
        let session = self
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?;
        let state = Arc::clone(&self.state);

        self.run(async move {
            let _operation = state.operations.lock().await;
            let profiles = Arc::clone(&state.profiles);
            let id = session.profile().id.clone();
            let deleting = id.clone();

            state
                .tasks
                .spawn_blocking(move || profiles.delete(&deleting))?
                .await??;
            session.tasks.shutdown().await;

            {
                let mut active = state.active.write();

                if active
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &session))
                {
                    *active = None;
                }
            }

            state.events.emit(DomainEvent::ProfileDeleted {
                profile: id.clone(),
            });

            Ok(id)
        })
        .await
    }

    async fn edit_current(
        &self,
        edit: impl FnOnce(&Profiles, &ProfileId) -> Result<Profile, ProfileError> + Send + 'static,
    ) -> Result<Profile, ProfileError> {
        let session = self
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?;
        let state = Arc::clone(&self.state);

        self.run(async move {
            let _operation = state.operations.lock().await;
            let profiles = Arc::clone(&state.profiles);
            let id = session.profile().id.clone();

            let profile = state
                .tasks
                .spawn_blocking(move || edit(&profiles, &id))?
                .await??;

            session.refresh(profile.clone());
            state.events.emit(DomainEvent::ProfileUpdated {
                profile: profile.id.clone(),
            });

            Ok(profile)
        })
        .await
    }

    pub async fn set_settings(&self, settings: ProfileSettings) -> Result<(), ProfileError> {
        let profile = self
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?
            .profile()
            .id
            .clone();

        self.update_settings(profile, |_| settings)
            .await
            .map(|_| ())
    }

    pub async fn update_settings(
        &self,
        expected: ProfileId,
        update: impl FnOnce(ProfileSettings) -> ProfileSettings + Send + 'static,
    ) -> Result<ProfileSettings, ProfileError> {
        let session = self
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?;
        let state = Arc::clone(&self.state);

        self.run(async move {
            let _operation = state.operations.lock().await;
            let profile = session.profile().id.clone();

            if profile != expected {
                return Err(ProfileError::InactiveProfile(expected));
            }

            let settings = update(session.settings());
            let saved = settings.clone();
            let profiles = Arc::clone(&state.profiles);
            let updating = Arc::clone(&session);

            session
                .tasks
                .spawn_blocking(move || profiles.save_settings(&updating, settings))
                .map_err(|_| ProfileError::InactiveProfile(profile.clone()))?
                .await??;

            let event = DomainEvent::SettingsChanged { profile };

            session.emit(event.clone());
            state.events.emit(event);

            Ok(saved)
        })
        .await
    }

    pub async fn mark_watched(&self, title: TitleKey, watched: bool) -> Result<(), ProfileError> {
        let session = self
            .current_profile()
            .ok_or(ProfileError::NoActiveProfile)?;
        let state = Arc::clone(&self.state);

        self.run(async move {
            let _operation = state.operations.lock().await;
            let profile = session.profile().id.clone();
            let profiles = Arc::clone(&state.profiles);
            let updating = Arc::clone(&session);
            let key = title.clone();

            session
                .tasks
                .spawn_blocking(move || profiles.mark_watched(&updating, key, watched))
                .map_err(|_| ProfileError::InactiveProfile(profile.clone()))?
                .await??;

            let event = DomainEvent::WatchStateChanged {
                profile,
                title,
                watched,
            };

            session.emit(event.clone());
            state.events.emit(event);

            Ok(())
        })
        .await
    }

    async fn run<T, F>(&self, future: F) -> Result<T, ProfileError>
    where
        F: Future<Output = Result<T, ProfileError>> + Send + 'static,
        T: Send + 'static,
    {
        self.spawn(future)?.await?.ok_or(ScopeClosed)?
    }
}

impl Drop for AppScope {
    fn drop(&mut self) {
        self.state.tasks.close();
    }
}
