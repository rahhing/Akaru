use std::{array, sync::Arc, time::Duration};

use akaru_anilist::{AniList, AuthConfig, AuthError, PlaybackSession, ProgressTarget};
use akaru_core::ProfileSession;
use akaru_ids::Index;
use akaru_net::{ClientProfile, ScopedClient};
use akaru_store::{Record, Store, StoreError, TableSpec};
use akaru_trackers::{
    ClientConfig, HistoryEntry, HistoryTracker, MalTracker, TrackerAccount, TrackerClient,
    TrackerError, TrackerQueue,
};
pub use akaru_trackers::{
    DeviceAuthorization, DevicePoll, ListEntry as MalListEntry, ListPatch as MalListPatch,
    ListStatus as MalListStatus, MalAuthorization, MediaIds, MediaTarget, OAuthTokens,
    TrackerService,
};
use akaru_types::MalId;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::Notify,
    time::{Instant, sleep_until},
};

use crate::{
    App, Continuity, ContinuityError, EpisodeRef, ProfileId, ScopeClosed, SecretStore, Timestamp,
    TitleKey, View,
    anilist::{AniListEntry, AniListKind, AniListScope, RewatchMode, WatchThreshold, seed_lists},
    continuity,
    playback_tracking::{PlaybackIdentity, TrackingPlayback},
};

#[cfg(test)]
mod tests;

const TRACKING_SETTINGS: TableSpec<&str, TrackingSettings> = TableSpec::new("tracking_settings");
const MAL_LIST: TableSpec<(&str, u32), SavedMalEntry> = TableSpec::new("mal_list");
pub(crate) const SERVICES: [TrackerService; 4] = [
    TrackerService::Mal,
    TrackerService::Trakt,
    TrackerService::Simkl,
    TrackerService::Mdblist,
];
const ANILIST_CLIENT_ID: &str = "59711";
const ANILIST_PIN_CLIENT_ID: &str = "59713";
const IDLE_INTERVAL: Duration = Duration::from_secs(600);
const RETRY_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TrackerSettings {
    pub client_id: String,
    pub simkl_v1_client_id: String,
    pub trakt_relay_url: String,
    pub playback_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TrackingSettings {
    pub anilist_client_id: String,
    pub anilist_pin_client_id: String,
    pub watch_threshold_percent: u8,
    pub anilist_rewatch: RewatchMode,
    pub mal: TrackerSettings,
    pub trakt: TrackerSettings,
    pub simkl: TrackerSettings,
    pub mdblist: TrackerSettings,
}

impl Default for TrackingSettings {
    fn default() -> Self {
        Self {
            anilist_client_id: String::new(),
            anilist_pin_client_id: String::new(),
            watch_threshold_percent: WatchThreshold::default().percent(),
            anilist_rewatch: RewatchMode::default(),
            mal: TrackerSettings::default(),
            trakt: TrackerSettings::default(),
            simkl: TrackerSettings::default(),
            mdblist: TrackerSettings::default(),
        }
    }
}

impl Record for TrackingSettings {}

impl TrackingSettings {
    pub fn tracker(&self, service: TrackerService) -> &TrackerSettings {
        match service {
            TrackerService::Mal => &self.mal,
            TrackerService::Trakt => &self.trakt,
            TrackerService::Simkl => &self.simkl,
            TrackerService::Mdblist => &self.mdblist,
        }
    }

    pub(crate) fn anilist_auth(&self) -> AuthConfig {
        AuthConfig {
            client_id: chosen(&self.anilist_client_id, ANILIST_CLIENT_ID),
            pin_client_id: Some(chosen(&self.anilist_pin_client_id, ANILIST_PIN_CLIENT_ID)),
        }
    }
}

impl TrackingError {
    pub fn is_foreign_anilist_callback(&self) -> bool {
        matches!(self, Self::AniListAuth(error) if error.is_foreign_callback())
    }
}

fn chosen(configured: &str, built_in: &str) -> String {
    let configured = configured.trim();

    if configured.is_empty() {
        built_in
    } else {
        configured
    }
    .to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerConnection {
    Unconfigured,
    Disconnected,
    Connected,
}

#[derive(Debug, thiserror::Error)]
pub enum TrackingError {
    #[error("select a profile to access lists and tracking")]
    ProfileRequired,
    #[error("this tracking profile has closed")]
    Closed(#[from] ScopeClosed),
    #[error("could not initialize tracker HTTP")]
    Network(#[from] akaru_net::FetchError),
    #[error("could not store tracking settings or lists")]
    Store(#[from] StoreError),
    #[error(transparent)]
    AniList(#[from] akaru_anilist::Error),
    #[error(transparent)]
    AniListAuth(#[from] AuthError),
    #[error("watch threshold {0}% must be between 1 and 100")]
    InvalidThreshold(u8),
    #[error(transparent)]
    Tracker(#[from] TrackerError),
    #[error(transparent)]
    Continuity(#[from] ContinuityError),
}

struct Client {
    settings: TrackerSettings,
    client: TrackerClient,
}

#[derive(Deserialize, Serialize)]
struct SavedMalEntry(MalListEntry);

impl Record for SavedMalEntry {}

pub(crate) struct TrackingHub {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    active: Mutex<Option<Arc<TrackingProfile>>>,
    pub(crate) index: RwLock<Option<Arc<Index>>>,
    pub(crate) server_anime: RwLock<Option<Arc<crate::server_anime::ServerAnime>>>,
    synthetic: bool,
}

impl TrackingHub {
    pub(crate) fn new(store: Arc<Store>, secrets: Arc<dyn SecretStore>, synthetic: bool) -> Self {
        Self {
            store,
            secrets,
            active: Mutex::default(),
            index: RwLock::default(),
            server_anime: RwLock::default(),
            synthetic,
        }
    }

    pub(crate) fn activate(
        &self,
        profile: Option<Arc<ProfileSession>>,
    ) -> Option<Arc<TrackingProfile>> {
        let mut active = self.active.lock();
        let Some(profile) = profile.filter(|profile| !profile.cancellation().is_cancelled()) else {
            active.take();
            return None;
        };

        if let Some(active) = active
            .as_ref()
            .filter(|active| Arc::ptr_eq(&active.profile, &profile))
        {
            return Some(active.clone());
        }

        let tracking = Arc::new(self.profile_tracking(profile));

        let _anilist = tracking
            .scope
            .spawn(TrackingProfile::maintain_anilist(tracking.clone()));

        if !self.synthetic {
            for service in SERVICES {
                let _tracker = tracking
                    .scope
                    .spawn(tracking.clone().maintain_tracker(service));
            }
        }

        *active = Some(tracking.clone());

        Some(tracking)
    }

    fn profile_tracking(&self, profile: Arc<ProfileSession>) -> TrackingProfile {
        TrackingProfile {
            scope: profile.view_scope(),
            profile,
            store: self.store.clone(),
            secrets: self.secrets.clone(),
            synthetic: self.synthetic,
            anilist: Mutex::default(),
            anilist_lists: Mutex::default(),
            anilist_wake: Notify::new(),
            tracker_wake: array::from_fn(|_| Notify::new()),
            tracker_clients: Mutex::default(),
            tracker_http: Mutex::default(),
            queue: TrackerQueue::new(self.store.clone()),
            mal_view: Mutex::default(),
            mal_sync: tokio::sync::Mutex::default(),
        }
    }

    pub(crate) async fn shutdown(&self) {
        let active = self.active.lock().take();

        if let Some(active) = active {
            active.scope.shutdown().await;
        }
    }
}

type AniListViews = Vec<(AniListScope, AniListKind, View<AniListEntry>)>;

pub struct TrackingProfile {
    profile: Arc<ProfileSession>,
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    pub(crate) synthetic: bool,
    pub(crate) scope: akaru_core::ViewScope,
    pub(crate) anilist: Mutex<Option<Arc<AniList>>>,
    pub(crate) anilist_lists: Mutex<AniListViews>,
    pub(crate) anilist_wake: Notify,
    tracker_wake: [Notify; 4],
    tracker_clients: Mutex<[Option<Client>; 4]>,
    tracker_http: Mutex<Option<ScopedClient>>,
    queue: TrackerQueue,
    mal_view: Mutex<Option<View<MalListEntry>>>,
    mal_sync: tokio::sync::Mutex<()>,
}

impl App {
    pub fn tracking(&self) -> Result<Arc<TrackingProfile>, TrackingError> {
        self.tracking
            .activate(self.scope.current_profile())
            .ok_or(TrackingError::ProfileRequired)
    }

    pub fn set_tracking_index(&self, index: Arc<Index>) {
        *self.tracking.index.write() = Some(index);
    }
}

impl TrackingProfile {
    pub fn profile_id(&self) -> &ProfileId {
        &self.profile.profile().id
    }

    pub(crate) fn allows_adult_content(&self) -> bool {
        self.profile.settings().interface.content.adult_content
    }

    pub(crate) fn check_open(&self) -> Result<(), ScopeClosed> {
        if self.scope.cancellation().is_cancelled() {
            return Err(ScopeClosed);
        }

        Ok(())
    }

    pub(crate) fn anilist(&self) -> Result<Arc<AniList>, TrackingError> {
        self.check_open()?;

        let mut slot = self.anilist.lock();

        if let Some(anilist) = slot.as_ref() {
            return Ok(anilist.clone());
        }

        let anilist = Arc::new(AniList::new(
            self.profile_id().clone(),
            self.store.clone(),
            self.secrets.clone(),
        )?);

        if self.synthetic {
            seed_lists(&anilist)?;
        }

        *slot = Some(anilist.clone());

        Ok(anilist)
    }

    pub fn settings(&self) -> Result<TrackingSettings, TrackingError> {
        self.check_open()?;

        let transaction = self.store.read()?;

        Ok(transaction
            .open_if_exists(&TRACKING_SETTINGS)?
            .map(|table| table.get(self.profile_id().as_str()))
            .transpose()?
            .flatten()
            .unwrap_or_default())
    }

    pub fn set_settings(&self, settings: &TrackingSettings) -> Result<(), TrackingError> {
        self.check_open()?;

        WatchThreshold::new(settings.watch_threshold_percent).ok_or(
            TrackingError::InvalidThreshold(settings.watch_threshold_percent),
        )?;

        let transaction = self.store.write()?;

        transaction
            .open(&TRACKING_SETTINGS)?
            .insert(self.profile_id().as_str(), settings)?;
        transaction.commit()?;

        for wake in &self.tracker_wake {
            wake.notify_one();
        }

        Ok(())
    }

    pub fn continuity(
        &self,
        title: &TitleKey,
        episode: &EpisodeRef,
    ) -> Result<Continuity, TrackingError> {
        self.check_open()?;

        Ok(continuity::read(
            &self.store,
            self.profile_id(),
            title,
            episode,
        )?)
    }

    pub fn playback(
        self: &Arc<Self>,
        identity: PlaybackIdentity,
    ) -> Result<TrackingPlayback, TrackingError> {
        self.playback_with_target(identity, None)
    }

    pub(crate) fn playback_with_target(
        self: &Arc<Self>,
        identity: PlaybackIdentity,
        target: Option<ProgressTarget>,
    ) -> Result<TrackingPlayback, TrackingError> {
        self.check_open()?;

        let settings = self.settings()?;
        let threshold = WatchThreshold::new(settings.watch_threshold_percent).ok_or(
            TrackingError::InvalidThreshold(settings.watch_threshold_percent),
        )?;
        let anilist = target
            .or_else(|| {
                identity.anilist.and_then(|id| {
                    ProgressTarget::from_episode(
                        crate::AniListKey::anime(id),
                        &identity.episode,
                        identity.episode_total,
                    )
                })
            })
            .map(|target| PlaybackSession::new(target, threshold));

        Ok(TrackingPlayback::new(
            self.clone(),
            identity,
            settings,
            threshold,
            anilist,
        ))
    }

    pub(crate) fn store(&self) -> &Store {
        &self.store
    }

    pub fn tracker_connection(
        &self,
        service: TrackerService,
    ) -> Result<TrackerConnection, TrackingError> {
        let settings = self.settings()?;

        if settings.tracker(service).client_id.trim().is_empty() {
            return Ok(TrackerConnection::Unconfigured);
        }

        Ok(if self.tracker_client(service)?.is_connected() {
            TrackerConnection::Connected
        } else {
            TrackerConnection::Disconnected
        })
    }

    pub fn tracker_client(&self, service: TrackerService) -> Result<TrackerClient, TrackingError> {
        self.check_open()?;

        let settings = self.settings()?.tracker(service).clone();
        let mut clients = self.tracker_clients.lock();

        let slot = &mut clients[slot(service)];

        if let Some(client) = slot
            .as_ref()
            .filter(|client| same_registration(&client.settings, &settings))
        {
            return Ok(client.client.clone());
        }

        let mut config = ClientConfig::new(service);

        config.client_id.clone_from(&settings.client_id);
        config
            .simkl_v1_client_id
            .clone_from(&settings.simkl_v1_client_id);
        config.trakt_relay_url.clone_from(&settings.trakt_relay_url);

        let account = TrackerAccount::new(self.profile_id().clone(), "primary");
        let mut http = self.tracker_http.lock();

        let client_http = match http.as_ref() {
            Some(client) => client.clone(),
            None => {
                let client = ScopedClient::new(ClientProfile::default())?;

                *http = Some(client.clone());

                client
            }
        };
        let client = TrackerClient::new(config, account, client_http, self.secrets.clone())?;

        *slot = Some(Client {
            settings,
            client: client.clone(),
        });

        Ok(client)
    }

    pub fn tracker_connected(&self, service: TrackerService) -> Result<(), TrackingError> {
        self.check_open()?;

        self.tracker_wake[slot(service)].notify_one();

        Ok(())
    }

    pub async fn tracker_disconnect(&self, service: TrackerService) -> Result<(), TrackingError> {
        let client = self.tracker_client(service)?;

        client.disconnect()?;
        self.queue.purge(client.account(), service).await?;

        if service == TrackerService::Mal {
            let _guard = self.mal_sync.lock().await;

            self.save_mal_list(Vec::new())?;
        }

        self.tracker_connected(service)
    }

    pub fn mal_list(&self) -> Result<View<MalListEntry>, TrackingError> {
        self.check_open()?;

        let mut cached = self.mal_view.lock();

        if let Some(view) = cached.as_ref() {
            return Ok(view.clone());
        }

        let read = self.store.read()?;
        let profile = self.profile_id().as_str();

        let entries = if let Some(table) = read.open_if_exists(&MAL_LIST)? {
            table
                .range((profile, 0)..=(profile, u32::MAX))?
                .map(|row| row.map(|(_, entry)| entry.0))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let view = View::new(self.scope.child(), entries);

        *cached = Some(view.clone());
        self.tracker_wake[slot(TrackerService::Mal)].notify_one();

        Ok(view)
    }

    pub async fn mal_refresh(&self) -> Result<(), TrackingError> {
        let client = self.tracker_client(TrackerService::Mal)?;
        let tracker = MalTracker::new(client)?;
        let _guard = self.mal_sync.lock().await;

        self.save_mal_list(tracker.pull_list().await?)
    }

    pub async fn mal_edit(&self, id: MalId, patch: MalListPatch) -> Result<(), TrackingError> {
        let tracker = MalTracker::new(self.tracker_client(TrackerService::Mal)?)?;
        let _guard = self.mal_sync.lock().await;

        tracker.update_list(id, patch).await?;
        self.save_mal_list(tracker.pull_list().await?)
    }

    pub async fn mal_delete(&self, id: MalId) -> Result<(), TrackingError> {
        let tracker = MalTracker::new(self.tracker_client(TrackerService::Mal)?)?;
        let _guard = self.mal_sync.lock().await;

        tracker.remove_from_list(id).await?;
        self.save_mal_list(tracker.pull_list().await?)
    }

    fn save_mal_list(&self, mut entries: Vec<MalListEntry>) -> Result<(), TrackingError> {
        self.check_open()?;

        let view = self.mal_view.lock();
        let transaction = self.store.write()?;
        let profile = self.profile_id().as_str();

        entries.sort_by_key(|entry| entry.id);

        {
            let mut table = transaction.open(&MAL_LIST)?;

            let ids = table
                .range((profile, 0)..=(profile, u32::MAX))?
                .map(|row| row.map(|(key, _)| key.value().1))
                .collect::<Result<Vec<_>, _>>()?;

            for id in ids {
                table.remove((profile, id))?;
            }

            for entry in &entries {
                table.insert((profile, entry.id.get()), &SavedMalEntry(entry.clone()))?;
            }
        }

        transaction.commit()?;

        if let Some(view) = view.as_ref() {
            update_view(view, entries);
        }

        Ok(())
    }

    pub(crate) fn wake_trackers(&self) {
        for wake in &self.tracker_wake {
            wake.notify_one();
        }
    }

    pub(crate) fn queue_completion(
        &self,
        service: TrackerService,
        identity: &PlaybackIdentity,
        watched_at: Timestamp,
        registration: &TrackerSettings,
    ) -> Result<(), TrackingError> {
        let settings = self.settings()?;

        if self.synthetic
            || !registration.playback_enabled
            || !same_registration(registration, settings.tracker(service))
            || !settings.tracker(service).playback_enabled
            || self.tracker_connection(service)? != TrackerConnection::Connected
        {
            return Ok(());
        }

        let client = self.tracker_client(service)?;

        if service == TrackerService::Mal {
            if let Some(progress) = identity.mal_progress() {
                self.queue
                    .enqueue_progress(client.account(), progress, true, Some(watched_at))?;
            }
        } else if let Some(target) = identity.history.clone() {
            self.queue.enqueue_history(
                client.account(),
                service,
                [HistoryEntry::new(target, Some(watched_at))],
                true,
            )?;
        }

        self.tracker_wake[slot(service)].notify_one();

        Ok(())
    }

    async fn maintain_tracker(self: Arc<Self>, service: TrackerService) {
        loop {
            let delay = self.tracker_cycle(service).await.unwrap_or(RETRY_INTERVAL);

            tokio::select! {
                () = sleep_until(Instant::now() + delay) => {},
                () = self.tracker_wake[slot(service)].notified() => {},
            }
        }
    }

    async fn tracker_cycle(&self, service: TrackerService) -> Result<Duration, TrackingError> {
        if self.tracker_connection(service)? != TrackerConnection::Connected {
            return Ok(IDLE_INTERVAL);
        }

        let client = self.tracker_client(service)?;
        let report = if service == TrackerService::Mal {
            let tracker = MalTracker::new(client)?;
            let _guard = self.mal_sync.lock().await;
            let report = self.queue.replay_progress(&tracker, 32).await?;

            if report.sent > 0 || self.mal_view.lock().is_some() && report.remaining == 0 {
                self.save_mal_list(tracker.pull_list().await?)?;
            }

            report
        } else {
            let tracker = HistoryTracker::new(client)?;

            self.queue.replay_history(&tracker, 32).await?
        };

        Ok(if let Some(retry) = report.retry_at {
            Duration::from_millis(
                retry
                    .unix_millis()
                    .saturating_sub(Timestamp::now().unix_millis())
                    .max(0) as u64,
            )
        } else if report.failure.is_some() {
            RETRY_INTERVAL
        } else if report.remaining > 0 {
            Duration::ZERO
        } else {
            IDLE_INTERVAL
        })
    }
}

pub(crate) fn update_view<T: Clone + Send + Sync + PartialEq + 'static>(
    view: &View<T>,
    entries: Vec<T>,
) {
    let mut current = view.state().values.lock();

    if current.len() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if current.get(index) != Some(&entry) {
                current.set(index, entry);
            }
        }
    } else {
        current.clear();
        current.append(entries.into_iter().collect());
    }
}

fn same_registration(a: &TrackerSettings, b: &TrackerSettings) -> bool {
    a.client_id == b.client_id
        && a.simkl_v1_client_id == b.simkl_v1_client_id
        && a.trakt_relay_url == b.trakt_relay_url
}

fn slot(service: TrackerService) -> usize {
    match service {
        TrackerService::Mal => 0,
        TrackerService::Trakt => 1,
        TrackerService::Simkl => 2,
        TrackerService::Mdblist => 3,
    }
}
