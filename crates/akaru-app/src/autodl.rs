mod inputs;
mod targets;

#[cfg(test)]
mod tests;

use std::{collections::HashMap, sync::Arc, time::Duration};

use akaru_autodl::{Airing, InvalidTransition, Repository, SETTINGS, Transition, poll_at};
pub use akaru_autodl::{
    Condition, ConditionMode, Configuration, Decision, Destination, EpisodeSelection,
    EvaluationContext, Failure, Feed, Filters, MatchHint, MatchedEpisodes, ProfileCondition,
    QueueItem, QueueState, Release, Rule, ScoringProfile, Settings, Target, Ticket,
    TitleComparison, evaluate,
};
use akaru_core::{ProfileError, ScopeClosed};
use akaru_device::Condition as DeviceCondition;
use akaru_library::LibraryError;
use akaru_net::FetchError;
use akaru_secrets::{SecretError, SecretId, SecretValue};
use akaru_store::{StoreError, TableSpec};
use akaru_types::{ProfileId, Timestamp, TitleKey};
use parking_lot::Mutex;
use tokio::sync::broadcast;
use url::Url;
use uuid::Uuid;

use crate::{
    App, DownloadError, LocalLibraryError, ProfilePreferenceError,
    context::ProfilePreference,
    extensions::ExtensionError,
    streaming::{StreamingError, StreamingSource},
};

const TICK: Duration = Duration::from_secs(30);

impl ProfilePreference for Settings {
    const TABLE: TableSpec<&'static str, Self> = SETTINGS;
}

#[derive(Debug, thiserror::Error)]
pub enum AutoDownloadError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Preference(#[from] ProfilePreferenceError),
    #[error("you switched profile, so this stopped")]
    ProfileChanged,
    #[error(transparent)]
    Storage(#[from] StoreError),
    #[error("couldn’t read the saved password. Unlock your keyring and try again")]
    Secret(#[from] SecretError),
    #[error("enter an RSS address starting with http:// or https://")]
    FeedUrl,
    #[error("enter an AniList number and a title")]
    RuleTitle,
    #[error("the last episode can’t be lower than the first")]
    RuleRange { first: u32, last: u32 },
    #[error("the largest size can’t be smaller than the smallest size")]
    RuleSize { min: u64, max: u64 },
    #[error("that scoring profile no longer exists. Choose another one")]
    UnknownScoringProfile,
    #[error("some rules still use this scoring profile. Change them before you delete it")]
    ProfileInUse,
    #[error("that download is no longer in the queue")]
    UnknownItem,
    #[error(transparent)]
    Queue(#[from] InvalidTransition),
    #[error("turn on a torrent provider or add an RSS feed first")]
    SourcesRequired,
    #[error("none of the sources answered. Check your connection and try again")]
    SourcesFailed,
    #[error("add a folder in Settings → Library and servers first")]
    RootRequired,
    #[error("the chosen library folder is gone. Choose another one")]
    UnknownRoot,
    #[error("turn off offline mode to use Auto downloader")]
    Offline,
    #[error(transparent)]
    Root(#[from] LocalLibraryError),
    #[error("couldn’t check the finished file")]
    Fingerprint(#[source] std::io::Error),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("Auto downloader couldn’t start. Restart Akaru")]
    Network(#[source] FetchError),
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    #[error(transparent)]
    Streaming(#[from] StreamingError),
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error(transparent)]
    DownloadsEngine(#[from] akaru_downloads::DownloadEngineError),
    #[error("enter a name for the scoring profile")]
    ProfileName,
    #[error("enter a name for the RSS feed")]
    FeedName,
}

#[derive(Clone, Debug)]
pub struct AutoDownloadSnapshot {
    pub configuration: Configuration,
    pub settings: Settings,
    pub queue: Vec<QueueItem>,
    pub providers: Vec<(String, String)>,
    pub library_folders: Vec<(String, String)>,
}

impl AutoDownloadSnapshot {
    pub fn available(&self) -> bool {
        !self.library_folders.is_empty() && !self.providers.is_empty()
    }

    pub fn pending(&self) -> usize {
        self.queue
            .iter()
            .filter(|item| item.state.pending())
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoDownloadEventKind {
    Queued,
    Started,
    Finished,
    Failed(akaru_autodl::Failure),
    Changed,
}

#[derive(Clone, Debug)]
pub struct AutoDownloadEvent {
    pub profile: ProfileId,
    pub title: Option<TitleKey>,
    pub name: String,
    pub kind: AutoDownloadEventKind,
}

pub(crate) struct AutoDownloader {
    task: Mutex<Option<tokio::task::JoinHandle<Option<()>>>>,
    tick: tokio::sync::Mutex<()>,
    events: broadcast::Sender<AutoDownloadEvent>,
    previous: Mutex<HashMap<(ProfileId, u64), Timestamp>>,
    airings: tokio::sync::Mutex<Option<inputs::AiringCache>>,
}

impl Default for AutoDownloader {
    fn default() -> Self {
        Self {
            task: Mutex::default(),
            tick: tokio::sync::Mutex::new(()),
            events: broadcast::channel(128).0,
            previous: Mutex::default(),
            airings: tokio::sync::Mutex::default(),
        }
    }
}

impl App {
    pub fn auto_download_snapshot(&self) -> Result<AutoDownloadSnapshot, AutoDownloadError> {
        let profile = self.autodl_profile()?;
        let store = self.scope.store();

        let records = Repository::new(&store, &profile);
        let settings: Settings = self.preference()?;
        let mut providers: Vec<_> = self
            .streaming_providers(StreamingSource::Torrent)?
            .into_iter()
            .map(|provider| (provider.id, provider.name))
            .collect();
        let library_folders = self
            .library_roots()?
            .into_iter()
            .map(|root| {
                (
                    root.id.as_str().to_owned(),
                    root.directory.to_string_lossy().into_owned(),
                )
            })
            .collect();
        let mut queue = records.queue()?;

        providers.extend(
            settings
                .feeds
                .iter()
                .map(|feed| (feed.provider(), feed.name.clone())),
        );
        queue.sort_by_key(|item| {
            (
                !item.state.pending(),
                std::cmp::Reverse(item.added_at),
                item.id,
            )
        });

        Ok(AutoDownloadSnapshot {
            configuration: records.configuration()?,
            settings,
            queue,
            providers,
            library_folders,
        })
    }

    pub fn subscribe_auto_downloads(&self) -> broadcast::Receiver<AutoDownloadEvent> {
        self.autodl.events.subscribe()
    }

    pub fn start_auto_downloader(self: &Arc<Self>) -> Result<(), ScopeClosed> {
        let mut task = self.autodl.task.lock();

        if task.is_some() {
            return Ok(());
        }

        let weak = Arc::downgrade(self);
        let device = self.device.clone();

        let scheduler = self.scope.spawn(async move {
            loop {
                device.until(DeviceCondition::downloads_unasked).await;

                let Some(app) = weak.upgrade() else { break };

                if let Some(session) = app.scope.current_profile() {
                    let cancellation = session.cancellation();
                    let owner = &session.profile().id;

                    tokio::select! {
                        _ = cancellation.cancelled() => {},
                        _ = app.auto_download_tick(owner, false) => {},
                    }
                }

                drop(app);
                device.pause_between_refreshes(TICK).await;
            }
        })?;

        *task = Some(scheduler);

        Ok(())
    }

    pub(crate) async fn stop_auto_downloader(&self) {
        let task = self.autodl.task.lock().take();

        if let Some(task) = task {
            task.abort();

            let _ = task.await;
        }
    }

    pub async fn save_auto_download_rule(
        &self,
        owner: ProfileId,
        mut rule: Rule,
    ) -> Result<u64, AutoDownloadError> {
        validate_rule(&rule)?;

        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        let store = self.scope.store();
        let records = Repository::new(&store, &owner);

        if let Some(id) = rule.profile
            && !records
                .configuration()?
                .profiles
                .iter()
                .any(|profile| profile.id == id)
        {
            return Err(AutoDownloadError::UnknownScoringProfile);
        }
        if rule.id == 0 {
            rule.id = new_id();
        }

        records.save_rule(&rule)?;
        self.autodl
            .previous
            .lock()
            .remove(&(owner.clone(), rule.id));
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(rule.id)
    }

    pub async fn delete_auto_download_rule(
        &self,
        owner: ProfileId,
        id: u64,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        Repository::new(&self.scope.store(), &owner).remove_rule(id)?;
        self.autodl.previous.lock().remove(&(owner.clone(), id));
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(())
    }

    pub async fn save_auto_download_profile(
        &self,
        owner: ProfileId,
        mut profile: ScoringProfile,
    ) -> Result<u64, AutoDownloadError> {
        if profile.name.trim().is_empty() {
            return Err(AutoDownloadError::ProfileName);
        }
        if profile.id == 0 {
            profile.id = new_id();
        }

        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;
        Repository::new(&self.scope.store(), &owner).save_profile(&profile)?;
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(profile.id)
    }

    pub async fn delete_auto_download_profile(
        &self,
        owner: ProfileId,
        id: u64,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        let store = self.scope.store();
        let records = Repository::new(&store, &owner);

        if records
            .configuration()?
            .rules
            .iter()
            .any(|rule| rule.profile == Some(id))
        {
            return Err(AutoDownloadError::ProfileInUse);
        }

        records.remove_profile(id)?;
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(())
    }

    pub async fn set_auto_download_settings(
        &self,
        owner: ProfileId,
        mut settings: Settings,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        settings.feeds = self.preference::<Settings>()?.feeds;

        if settings.library_root.is_some() {
            self.autodl_destination(&settings)?;
        }

        self.store_autodl_settings(&owner, &settings)?;
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(())
    }

    pub async fn save_auto_download_feed(
        &self,
        owner: ProfileId,
        name: String,
        url: String,
    ) -> Result<u64, AutoDownloadError> {
        let url = Url::parse(url.trim()).map_err(|_| AutoDownloadError::FeedUrl)?;

        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(AutoDownloadError::FeedUrl);
        }
        if name.trim().is_empty() {
            return Err(AutoDownloadError::FeedName);
        }

        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        let id = new_id();
        let mut settings: Settings = self.preference()?;
        let key = feed_secret(&owner, id)?;

        self.streaming
            .secrets
            .set(&key, &SecretValue::new(url.as_str().as_bytes().to_vec()))?;
        settings.feeds.push(akaru_autodl::Feed { id, name });

        if let Err(error) = self.store_autodl_settings(&owner, &settings) {
            let _ = self.streaming.secrets.delete(&key);

            return Err(error);
        }

        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(id)
    }

    pub async fn delete_auto_download_feed(
        &self,
        owner: ProfileId,
        id: u64,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        let mut settings: Settings = self.preference()?;

        settings.feeds.retain(|feed| feed.id != id);
        self.store_autodl_settings(&owner, &settings)?;
        self.streaming.secrets.delete(&feed_secret(&owner, id)?)?;
        self.autodl_event(&owner, None, AutoDownloadEventKind::Changed);

        Ok(())
    }

    pub async fn run_auto_downloader_now(&self) -> Result<(), AutoDownloadError> {
        let owner = self.autodl_profile()?;

        self.auto_download_tick(&owner, true).await
    }

    pub async fn retry_auto_download(
        &self,
        owner: ProfileId,
        id: u64,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(&owner)?;

        let store = self.scope.store();
        let records = Repository::new(&store, &owner);
        let mut item = records
            .queue()?
            .into_iter()
            .find(|item| item.id == id)
            .ok_or(AutoDownloadError::UnknownItem)?;

        item.transition(Transition::Retry, Timestamp::now())?;

        if let QueueState::Running(akaru_autodl::Ticket::Downloads(keys)) = &item.state {
            for key in keys {
                if self.downloads.get(key)?.is_some_and(|job| {
                    matches!(job.state, akaru_downloads::DownloadState::Failed { .. })
                }) {
                    self.downloads.resume(key)?;
                }
            }
        }

        records.save_item(&item)?;
        self.autodl_event(&owner, Some(&item), AutoDownloadEventKind::Changed);

        Ok(())
    }

    fn store_autodl_settings(
        &self,
        owner: &ProfileId,
        settings: &Settings,
    ) -> Result<(), AutoDownloadError> {
        self.scope
            .store()
            .save(&Settings::TABLE, owner.as_str(), settings)?;

        self.autodl
            .previous
            .lock()
            .retain(|(profile, _), _| profile != owner);

        Ok(())
    }

    fn autodl_ensure(&self, expected: &ProfileId) -> Result<(), AutoDownloadError> {
        if &self.autodl_profile()? != expected {
            return Err(AutoDownloadError::ProfileChanged);
        }

        Ok(())
    }

    fn autodl_profile(&self) -> Result<ProfileId, AutoDownloadError> {
        Ok(self
            .active_profile()
            .ok_or(ProfileError::NoActiveProfile)?
            .id)
    }

    fn autodl_destination(&self, settings: &Settings) -> Result<Destination, AutoDownloadError> {
        let roots = self.library_roots()?;
        let root = match &settings.library_root {
            Some(id) => roots
                .into_iter()
                .find(|root| root.id.as_str() == id)
                .ok_or(AutoDownloadError::UnknownRoot)?,
            None => roots
                .into_iter()
                .next()
                .ok_or(AutoDownloadError::RootRequired)?,
        };

        Ok(Destination {
            target: settings.target,
            root: matches!(settings.target, Target::QBittorrent | Target::Transmission)
                .then_some(root.directory),
            client_directory: settings.client_directory.clone(),
        })
    }

    async fn auto_download_tick(
        &self,
        owner: &ProfileId,
        forced: bool,
    ) -> Result<(), AutoDownloadError> {
        let _tick = self.autodl.tick.lock().await;

        self.autodl_ensure(owner)?;

        if self.is_offline_mode() || self.synthetic_catalog {
            return Err(AutoDownloadError::Offline);
        }

        let snapshot = self.auto_download_snapshot()?;

        let launch = forced || snapshot.settings.enabled;
        let scan = if launch {
            self.autodl_scan(owner, &snapshot, forced).await
        } else {
            Ok(())
        };
        let queue = self.autodl_process(owner, launch).await;

        scan.and(queue)
    }

    async fn autodl_scan(
        &self,
        owner: &ProfileId,
        snapshot: &AutoDownloadSnapshot,
        forced: bool,
    ) -> Result<(), AutoDownloadError> {
        if !snapshot.configuration.rules.iter().any(|rule| rule.enabled) {
            return Ok(());
        }

        let destination = self.autodl_destination(&snapshot.settings)?;
        let airings = self.autodl_airing_cache(owner).await?;
        let now = Timestamp::now();
        let due: Vec<_> = snapshot
            .configuration
            .rules
            .iter()
            .filter(|rule| {
                let previous = self
                    .autodl
                    .previous
                    .lock()
                    .get(&(owner.clone(), rule.id))
                    .copied();
                let airings = airings
                    .get(&rule.title)
                    .map_or(&[] as &[Airing], |entries| entries.as_slice());

                rule.enabled && (forced || poll_at(now, previous, airings) <= now)
            })
            .collect();

        if due.is_empty() {
            return Ok(());
        }

        self.autodl
            .previous
            .lock()
            .extend(due.iter().map(|rule| ((owner.clone(), rule.id), now)));

        let inputs = self.autodl_inputs(owner, &snapshot.settings, &due).await?;

        for rule in due {
            let context = self.autodl_context(owner, rule, &airings, now);
            let selected = snapshot
                .configuration
                .profiles
                .iter()
                .find(|profile| Some(profile.id) == rule.profile);
            let candidates = inputs.for_rule(rule.id);

            let decisions = akaru_autodl::evaluate(rule, selected, &candidates, context);

            for decision in decisions {
                if let Some(source) = inputs.source(rule.id, &decision.release).await {
                    self.autodl_queue(
                        owner,
                        rule,
                        &snapshot.settings,
                        &destination,
                        decision,
                        source,
                    )
                    .await?;
                }
            }
        }

        Ok(())
    }

    async fn autodl_queue(
        &self,
        owner: &ProfileId,
        rule: &Rule,
        settings: &Settings,
        destination: &Destination,
        decision: Decision,
        source: String,
    ) -> Result<(), AutoDownloadError> {
        let _switch = self.profile_switch.lock().await;

        self.autodl_ensure(owner)?;

        let store = self.scope.store();
        let records = Repository::new(&store, owner);
        let current: Settings = self.preference()?;

        if &current != settings || !records.configuration()?.rules.contains(rule) {
            return Ok(());
        }

        let now = Timestamp::now();
        let previous = records
            .queue()?
            .into_iter()
            .find(|item| item.same_episode(&decision.hint));

        if let Some(previous) = &previous
            && (!matches!(previous.state, QueueState::Queued)
                || now >= previous.ready_at
                || (previous.score, previous.seeders) >= (decision.score, decision.release.seeders))
        {
            return Ok(());
        }

        let id = previous.as_ref().map_or_else(new_id, |item| item.id);
        let secret = SecretId::new(format!("autodl/{}/item/{}", owner.as_str(), new_id()))?;

        let item = QueueItem {
            id,
            rule: rule.id,
            title: rule.name.clone(),
            release: decision.release.name,
            provider: decision.release.provider,
            resolution: decision.release.resolution,
            hint: decision.hint,
            score: decision.score,
            seeders: decision.release.seeders,
            ready_at: previous.as_ref().map_or(decision.ready_at, |item| {
                item.ready_at.min(decision.ready_at)
            }),
            added_at: previous.as_ref().map_or(now, |item| item.added_at),
            updated_at: now,
            source_secret: secret.as_str().to_owned(),
            destination: destination.clone(),
            state: QueueState::Queued,
        };

        self.streaming
            .secrets
            .set(&secret, &SecretValue::new(source.into_bytes()))?;

        if let Err(error) = records.save_item(&item) {
            let _ = self.streaming.secrets.delete(&secret);

            return Err(error.into());
        }

        let kind = match previous {
            Some(previous) => {
                let _ = self
                    .streaming
                    .secrets
                    .delete(&SecretId::new(previous.source_secret)?);

                AutoDownloadEventKind::Changed
            }
            None => AutoDownloadEventKind::Queued,
        };

        self.autodl_event(owner, Some(&item), kind);

        Ok(())
    }

    pub(crate) fn auto_download_inputs_changed(&self) {
        if let Some(profile) = self.active_profile() {
            self.autodl_event(&profile.id, None, AutoDownloadEventKind::Changed);
        }
    }

    fn autodl_event(
        &self,
        owner: &ProfileId,
        item: Option<&QueueItem>,
        kind: AutoDownloadEventKind,
    ) {
        let _ = self.autodl.events.send(AutoDownloadEvent {
            profile: owner.clone(),
            title: item.map(|item| item.hint.title.clone()),
            name: item.map_or_else(String::new, |item| item.title.clone()),
            kind,
        });
    }
}

fn feed_secret(owner: &ProfileId, id: u64) -> Result<SecretId, SecretError> {
    SecretId::new(format!("autodl/{}/feed/{id}", owner.as_str()))
}

fn new_id() -> u64 {
    u64::try_from(Uuid::new_v4().as_u128() >> 64)
        .unwrap_or(1)
        .max(1)
}

fn validate_rule(rule: &Rule) -> Result<(), AutoDownloadError> {
    if rule.name.trim().is_empty() || matches!(rule.title, TitleKey::AniList(id) if id.get() == 0) {
        return Err(AutoDownloadError::RuleTitle);
    }
    if let EpisodeSelection::Range { first, last } = rule.episodes
        && first > last
    {
        return Err(AutoDownloadError::RuleRange { first, last });
    }
    if let (Some(min), Some(max)) = (rule.filters.min_bytes, rule.filters.max_bytes)
        && min > max
    {
        return Err(AutoDownloadError::RuleSize { min, max });
    }

    Ok(())
}
