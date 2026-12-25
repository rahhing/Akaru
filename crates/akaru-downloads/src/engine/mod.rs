mod coverage;
mod files;
mod http_transfer;
mod offline_log;
mod progress;
mod satra2;
mod scheduler;
mod sync_rules;
mod traffic;
mod web_video;
mod worker;

use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use akaru_net::{AddressPolicy, ClientProfile, FetchRequest, ScopedClient};
use akaru_store::{Record, Store, TableSpec};
use akaru_types::{DebridProvider, EpisodeRef, ProfileId, ServerId, Timestamp, TitleKey};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::{
    runtime::Handle,
    sync::{Notify, broadcast},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use url::Url;

pub use self::{coverage::Coverage, progress::Pace};
use self::{
    files::{clean_reading_requests, delete_job_files, resolve_local_copy},
    http_transfer::request_headers,
    satra2::reconcile_satra2_records,
    scheduler::{scheduler_loop, transition_offline_to_queued, transition_queued_to_offline},
    traffic::{AUTOMATIC, TrafficRules},
};
use crate::{
    error::{DownloadEngineError, DownloadErrorClass},
    model::{
        AutomaticDownload, DownloadEvent, DownloadJob, DownloadOwnerRecord, DownloadProgress,
        DownloadState, EngineSettings, EnqueueOutcome, EnqueueRequest, HttpSource, LocalCopy,
        MobileData, OfflineProgressOp, Payload, QueueHaltReason, SourceAuth, SyncRuleLink,
        SyncRuleRecord, Traffic, WaitReason, WebVideoFile, WebVideoPlan,
    },
    storage::{DiskSpaceProbe, StatvfsProbe, default_downloads_root, download_tag},
    web_video::WebVideoDetails,
};

const JOBS: TableSpec<&str, DownloadJob> = TableSpec::new("download_jobs_v1");
const OWNERS: TableSpec<(&str, &str), DownloadOwnerRecord> = TableSpec::new("download_owners_v1");
const OFFLINE_OPS: TableSpec<u64, OfflineProgressOp> = TableSpec::new("offline_progress_ops_v1");
const SYNC_RULES: TableSpec<(&str, u64), SyncRuleRecord> = TableSpec::new("download_sync_rules_v1");
const SYNC_RULE_LINKS: TableSpec<(u64, &str, &str), SyncRuleLink> =
    TableSpec::new("download_sync_rule_links_v1");
const META: TableSpec<&str, EngineMeta> = TableSpec::new("download_engine_meta_v1");
const META_KEY: &str = "engine";

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EngineMeta {
    next_revision: u64,
    next_rule_id: u64,
    offline_mode: bool,
    settings: EngineSettings,
}

impl Record for EngineMeta {}
impl Record for DownloadJob {}
impl Record for DownloadOwnerRecord {}
impl Record for OfflineProgressOp {}
impl Record for SyncRuleRecord {}
impl Record for SyncRuleLink {}
impl Record for MobileData {}
impl Record for AutomaticDownload {}

impl Default for EngineMeta {
    fn default() -> Self {
        Self {
            next_revision: 1,
            next_rule_id: 1,
            offline_mode: false,
            settings: EngineSettings::default(),
        }
    }
}

struct ActiveWorker {
    token: CancellationToken,
    source_key: String,
    host: String,
    progress: Mutex<Option<DownloadProgress>>,
}

#[derive(Clone)]
struct QueueHalt {
    global_key: String,
    reason: QueueHaltReason,
}

struct EngineInner {
    store: Arc<Store>,
    default_root: PathBuf,
    client: ScopedClient,
    public_client: ScopedClient,
    disk_probe: Arc<dyn DiskSpaceProbe>,
    runtime: Handle,
    meta: RwLock<EngineMeta>,
    rules: RwLock<TrafficRules>,
    pace: RwLock<Pace>,
    coverage: RwLock<Coverage>,
    shares_torrents: AtomicBool,
    queue_halted: RwLock<Option<QueueHalt>>,
    active: Mutex<HashMap<String, Arc<ActiveWorker>>>,
    notify: Notify,
    events: broadcast::Sender<DownloadEvent>,
    shutdown: AtomicBool,
    worker_token: CancellationToken,
    workers: Mutex<Vec<JoinHandle<()>>>,
    credentials: RwLock<Option<Arc<dyn CredentialHeaders>>>,
}

pub trait CredentialHeaders: Send + Sync {
    fn headers(&self, server: &ServerId, url: &Url) -> Option<Vec<(String, String)>>;

    fn reading_request(&self, _secret: &str) -> Option<(Url, Vec<(String, String)>)> {
        None
    }

    fn remove_reading_request(&self, _secret: &str) {}

    fn opds_headers(&self, _secret: &str) -> Option<Vec<(String, String)>> {
        None
    }

    fn torrent_magnet(&self, _secret: &str) -> Option<String> {
        None
    }

    fn debrid_link<'a>(
        &'a self,
        _profile: &'a ProfileId,
        _provider: DebridProvider,
        _torrent: &'a str,
        _file: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Url, DownloadErrorClass>> + Send + 'a>> {
        Box::pin(async { Err(DownloadErrorClass::MissingSource) })
    }
}

pub struct DownloadEngine {
    inner: Arc<EngineInner>,
    scheduler: Mutex<Option<JoinHandle<()>>>,
}

impl DownloadEngine {
    pub fn open(
        store: Arc<Store>,
        runtime: Handle,
        default_root: Option<PathBuf>,
        address_policy: AddressPolicy,
    ) -> Result<Self, DownloadEngineError> {
        Self::with_probe(
            store,
            runtime,
            default_root,
            address_policy,
            Arc::new(StatvfsProbe),
        )
    }

    pub fn open_until_traffic_is_known(
        store: Arc<Store>,
        runtime: Handle,
        default_root: Option<PathBuf>,
        address_policy: AddressPolicy,
    ) -> Result<Self, DownloadEngineError> {
        Self::start(
            store,
            runtime,
            default_root,
            address_policy,
            Arc::new(StatvfsProbe),
            None,
        )
    }

    pub fn with_probe(
        store: Arc<Store>,
        runtime: Handle,
        default_root: Option<PathBuf>,
        address_policy: AddressPolicy,
        disk_probe: Arc<dyn DiskSpaceProbe>,
    ) -> Result<Self, DownloadEngineError> {
        Self::start(
            store,
            runtime,
            default_root,
            address_policy,
            disk_probe,
            Some(Traffic::default()),
        )
    }

    fn start(
        store: Arc<Store>,
        runtime: Handle,
        default_root: Option<PathBuf>,
        address_policy: AddressPolicy,
        disk_probe: Arc<dyn DiskSpaceProbe>,
        traffic: Option<Traffic>,
    ) -> Result<Self, DownloadEngineError> {
        let default_root = match default_root {
            Some(path) => path,
            None => default_downloads_root()?,
        };
        let profile = ClientProfile {
            address_policy,
            request_timeout: Duration::from_secs(60),
            ..ClientProfile::default()
        };
        let public_client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::PublicOnly,
            ..profile.clone()
        })?;
        let client = ScopedClient::new(profile)?;
        let meta = load_or_init_meta(&store)?;

        recover_on_startup(&store, meta.offline_mode)?;
        reconcile_satra2_records(&store)?;

        let rules = TrafficRules::load(&store, traffic)?;
        let (events, _) = broadcast::channel(256);

        let inner = Arc::new(EngineInner {
            store,
            default_root,
            client,
            public_client,
            disk_probe,
            runtime: runtime.clone(),
            meta: RwLock::new(meta),
            rules: RwLock::new(rules),
            pace: RwLock::default(),
            coverage: RwLock::default(),
            shares_torrents: AtomicBool::new(true),
            queue_halted: RwLock::new(None),
            active: Mutex::new(HashMap::new()),
            notify: Notify::new(),
            events,
            shutdown: AtomicBool::new(false),
            worker_token: CancellationToken::new(),
            workers: Mutex::new(Vec::new()),
            credentials: RwLock::new(None),
        });
        let loop_inner = Arc::clone(&inner);
        let scheduler = runtime.spawn(async move {
            scheduler_loop(loop_inner).await;
        });

        inner.notify.notify_one();

        Ok(Self {
            inner,
            scheduler: Mutex::new(Some(scheduler)),
        })
    }

    pub fn set_credentials(&self, credentials: Arc<dyn CredentialHeaders>) {
        *self.inner.credentials.write() = Some(credentials);
        self.inner.notify.notify_one();
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DownloadEvent> {
        self.inner.events.subscribe()
    }

    pub fn set_pace(&self, pace: Pace) {
        *self.inner.pace.write() = pace;
    }

    pub fn set_coverage(&self, coverage: Coverage) {
        *self.inner.coverage.write() = coverage;
    }

    pub fn share_torrents(&self, allowed: bool) {
        self.inner.shares_torrents.store(allowed, Ordering::Relaxed);
    }

    pub fn root(&self) -> PathBuf {
        self.inner
            .meta
            .read()
            .settings
            .custom_root
            .clone()
            .unwrap_or_else(|| self.inner.default_root.clone())
    }

    pub async fn server_part_size(&self, source: &HttpSource) -> Option<u64> {
        if self.is_offline_mode() || !matches!(source.auth, SourceAuth::Server(_)) {
            return None;
        }

        let url = Url::parse(&source.url).ok()?;
        let response = self
            .inner
            .client
            .fetch_stream(FetchRequest {
                url: source.url.clone(),
                method: "HEAD".into(),
                headers: request_headers(&self.inner, source, &url).ok()?,
                redirect: akaru_net::RedirectMode::Error,
                timeout: Some(Duration::from_secs(5)),
                ..FetchRequest::default()
            })
            .await
            .ok()?;

        if response.status != 200 {
            return None;
        }
        response
            .header("content-length")?
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|bytes| *bytes > 0)
    }

    pub fn settings(&self) -> EngineSettings {
        self.inner.meta.read().settings.clone()
    }

    pub fn update_settings(&self, settings: EngineSettings) -> Result<(), DownloadEngineError> {
        if settings.global_concurrency == 0
            || settings.host_concurrency == 0
            || settings.server_concurrency == 0
            || settings.plex_concurrency == 0
        {
            return Err(DownloadEngineError::InvalidSettings);
        }

        let write = self.inner.store.write()?;
        let mut table = write.open(&META)?;
        let mut meta = self.inner.meta.write();

        meta.settings = settings;
        table.insert(META_KEY, &*meta)?;
        drop(table);
        write.commit()?;
        drop(meta);

        self.inner.notify.notify_one();

        Ok(())
    }

    pub fn is_offline_mode(&self) -> bool {
        self.inner.meta.read().offline_mode
    }

    pub fn set_offline_mode(&self, offline: bool) -> Result<(), DownloadEngineError> {
        let changed = {
            let write = self.inner.store.write()?;
            let mut table = write.open(&META)?;
            let mut meta = self.inner.meta.write();

            let changed = meta.offline_mode != offline;

            meta.offline_mode = offline;
            table.insert(META_KEY, &*meta)?;
            drop(table);
            write.commit()?;

            changed
        };

        if changed {
            if offline {
                let active: Vec<_> = self.inner.active.lock().values().cloned().collect();

                for worker in active {
                    worker.token.cancel();
                }

                transition_queued_to_offline(&self.inner)?;
            } else {
                transition_offline_to_queued(&self.inner)?;
            }

            let _ = self
                .inner
                .events
                .send(DownloadEvent::OfflineModeChanged { offline });

            self.inner.notify.notify_one();
        }

        Ok(())
    }

    pub fn queue_halt(&self) -> Option<QueueHaltReason> {
        self.inner
            .queue_halted
            .read()
            .as_ref()
            .map(|halt| halt.reason.clone())
    }

    pub fn enqueue(&self, request: EnqueueRequest) -> Result<EnqueueOutcome, DownloadEngineError> {
        let now = now_timestamp();
        let write = self.inner.store.write()?;
        let mut jobs = write.open(&JOBS)?;
        let mut owners = write.open(&OWNERS)?;

        if let Some(existing) = find_existing_job(&jobs, &request)? {
            let owner_key = (request.profile_id.as_str(), existing.global_key.as_str());
            let added_owner = owners.get(owner_key)?.is_none();

            if added_owner {
                owners.insert(
                    owner_key,
                    &DownloadOwnerRecord {
                        profile_id: request.profile_id.clone(),
                        global_key: existing.global_key.clone(),
                        created_at: now,
                    },
                )?;
            }

            drop(owners);
            drop(jobs);
            write.commit()?;

            if added_owner {
                let _ = self.inner.events.send(DownloadEvent::OwnershipChanged {
                    global_key: existing.global_key.clone(),
                });
            }

            return Ok(EnqueueOutcome::Deduplicated {
                existing: Box::new(existing),
                added_owner,
            });
        }

        let md5_tag = download_tag(&request.global_key);
        let offline = self.is_offline_mode();
        let total_bytes = expected_payload_bytes(&request.payload);
        let total_units = match &request.payload {
            Payload::FileSet(set) => Some(u32::try_from(set.files.len()).unwrap_or(u32::MAX)),
            Payload::HttpFile(http) => {
                Some(1 + u32::try_from(http.additional_parts.len()).unwrap_or(0))
            }
            Payload::WebVideo(_)
            | Payload::HlsVod(_)
            | Payload::TorrentFile(_)
            | Payload::InlineFile { .. } => None,
        };
        let state = if offline {
            DownloadState::Waiting {
                reason: WaitReason::Offline,
            }
        } else {
            DownloadState::Queued
        };

        let job = DownloadJob {
            global_key: request.global_key.clone(),
            canonical_title: request.canonical_title,
            canonical_episode: request.canonical_episode,
            md5_tag,
            source: request.source,
            metadata: request.metadata,
            payload: request.payload,
            attachments: request.attachments,
            state,
            progress: DownloadProgress {
                downloaded_bytes: 0,
                total_bytes,
                completed_units: 0,
                total_units,
                speed_bytes_per_sec: 0,
            },
            resolved_primary_path: None,
            resolved_part_paths: Vec::new(),
            resolved_attachment_paths: Vec::new(),
            created_at: now,
            updated_at: now,
            completed_at: None,
            is_legacy_bridge: false,
        };

        jobs.insert(job.global_key.as_str(), &job)?;
        owners.insert(
            (request.profile_id.as_str(), job.global_key.as_str()),
            &DownloadOwnerRecord {
                profile_id: request.profile_id.clone(),
                global_key: job.global_key.clone(),
                created_at: now,
            },
        )?;
        drop(owners);
        drop(jobs);
        write.open(&AUTOMATIC)?.remove(job.global_key.as_str())?;
        write.commit()?;

        self.inner.rules.write().forget_automatic(&job.global_key);

        let _ = self
            .inner
            .events
            .send(DownloadEvent::Updated(Box::new(job.clone())));

        self.inner.notify.notify_one();

        Ok(EnqueueOutcome::Enqueued(Box::new(job)))
    }

    pub fn pause(&self, global_key: &str) -> Result<DownloadJob, DownloadEngineError> {
        if let Some(worker) = self.inner.active.lock().get(global_key).cloned() {
            worker.token.cancel();
        }

        let job = update_job(&self.inner.store, global_key, |job| {
            if job.state != DownloadState::Completed {
                job.state = DownloadState::Paused;
                job.progress.speed_bytes_per_sec = 0;
                job.updated_at = now_timestamp();
            }
        })?;

        let _ = self
            .inner
            .events
            .send(DownloadEvent::Updated(Box::new(job.clone())));

        self.inner.notify.notify_one();

        Ok(job)
    }

    pub fn resume(&self, global_key: &str) -> Result<DownloadJob, DownloadEngineError> {
        let offline = self.is_offline_mode();
        let job = update_job(&self.inner.store, global_key, |job| {
            if job.state != DownloadState::Completed {
                job.state = if offline {
                    DownloadState::Waiting {
                        reason: WaitReason::Offline,
                    }
                } else {
                    DownloadState::Queued
                };
                job.updated_at = now_timestamp();
            }
        })?;

        let _ = self
            .inner
            .events
            .send(DownloadEvent::Updated(Box::new(job.clone())));

        self.inner.notify.notify_one();

        Ok(job)
    }

    pub fn cancel(&self, global_key: &str) -> Result<(), DownloadEngineError> {
        if let Some(worker) = self.inner.active.lock().get(global_key).cloned() {
            worker.token.cancel();
        }

        let root = self.root();
        let removed = {
            let write = self.inner.store.write()?;
            let mut jobs = write.open(&JOBS)?;
            let mut owners = write.open(&OWNERS)?;
            let existing = jobs
                .get(global_key)?
                .ok_or_else(|| DownloadEngineError::NotFound(global_key.to_owned()))?;

            jobs.remove(global_key)?;

            let owner_keys: Vec<_> = owners
                .range(..)?
                .filter_map(|row| {
                    let (key, owner) = row.ok()?;
                    let (profile, item) = key.value();

                    (owner.global_key == global_key).then(|| (profile.to_owned(), item.to_owned()))
                })
                .collect();

            for (profile, item) in owner_keys {
                owners.remove((profile.as_str(), item.as_str()))?;
            }

            drop(owners);
            drop(jobs);
            write.commit()?;

            existing
        };

        delete_job_files(&self.inner, &root, &removed);
        clean_reading_requests(&self.inner, &removed);

        let _ = self.inner.events.send(DownloadEvent::Removed {
            global_key: global_key.to_owned(),
        });

        self.inner.notify.notify_one();

        Ok(())
    }

    pub fn remove_for_profile(
        &self,
        profile_id: &ProfileId,
        global_key: &str,
    ) -> Result<bool, DownloadEngineError> {
        let root = self.root();
        let mut deleted_files = false;

        let removed_job = {
            let write = self.inner.store.write()?;
            let mut owners = write.open(&OWNERS)?;
            let mut jobs = write.open(&JOBS)?;
            let mut links = write.open(&SYNC_RULE_LINKS)?;

            let owned = owners.remove((profile_id.as_str(), global_key))?;

            let link_keys: Vec<_> = links
                .range(..)?
                .filter_map(|row| {
                    let (key, _) = row.ok()?;
                    let (rule_id, prof, item) = key.value();

                    (prof == profile_id.as_str() && item == global_key)
                        .then(|| (rule_id, prof.to_owned(), item.to_owned()))
                })
                .collect();

            for (rule_id, prof, item) in link_keys {
                links.remove((rule_id, prof.as_str(), item.as_str()))?;
            }

            let remaining_owners = owners
                .range(..)?
                .filter_map(Result::ok)
                .any(|(_, owner)| owner.global_key == global_key);
            let existing = if remaining_owners {
                None
            } else {
                let job = jobs.get(global_key)?;

                if job.is_some() {
                    jobs.remove(global_key)?;
                }

                job
            };

            drop(links);
            drop(jobs);
            drop(owners);
            write.commit()?;

            if owned && remaining_owners {
                let _ = self.inner.events.send(DownloadEvent::OwnershipChanged {
                    global_key: global_key.to_owned(),
                });
            }

            existing
        };

        if let Some(job) = removed_job {
            if let Some(worker) = self.inner.active.lock().get(global_key).cloned() {
                worker.token.cancel();
            }

            delete_job_files(&self.inner, &root, &job);
            clean_reading_requests(&self.inner, &job);
            deleted_files = true;

            let _ = self.inner.events.send(DownloadEvent::Removed {
                global_key: global_key.to_owned(),
            });

            self.inner.notify.notify_one();
        }

        Ok(deleted_files)
    }

    pub fn get(&self, global_key: &str) -> Result<Option<DownloadJob>, DownloadEngineError> {
        Ok(load_job(&self.inner.store, global_key)?.map(|job| self.up_to_date(job)))
    }

    fn up_to_date(&self, mut job: DownloadJob) -> DownloadJob {
        if job.state == DownloadState::Running
            && let Some(worker) = self.inner.active.lock().get(&job.global_key)
            && let Some(progress) = &*worker.progress.lock()
        {
            job.progress = progress.clone();
        }

        job
    }

    pub fn list(&self) -> Result<Vec<DownloadJob>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&JOBS)? else {
            return Ok(Vec::new());
        };
        let mut jobs: Vec<_> = table
            .range(..)?
            .map(|row| row.map(|(_, job)| self.up_to_date(job)))
            .collect::<Result<_, _>>()?;

        jobs.sort_by_key(|job| job.created_at);

        Ok(jobs)
    }

    pub fn list_for_profile(
        &self,
        profile_id: &ProfileId,
    ) -> Result<Vec<DownloadJob>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(owners_table) = read.open_if_exists(&OWNERS)? else {
            return Ok(Vec::new());
        };
        let Some(jobs_table) = read.open_if_exists(&JOBS)? else {
            return Ok(Vec::new());
        };
        let prefix = profile_id.as_str();
        let mut jobs = Vec::new();

        for row in owners_table.range((prefix, "")..)? {
            let (key, owner) = row?;

            if key.value().0 != prefix {
                break;
            }

            if let Some(job) = jobs_table.get(owner.global_key.as_str())? {
                jobs.push(self.up_to_date(job));
            }
        }

        jobs.sort_by_key(|job| job.created_at);

        Ok(jobs)
    }

    pub fn owners_for(&self, global_key: &str) -> Result<Vec<ProfileId>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&OWNERS)? else {
            return Ok(Vec::new());
        };
        let mut profiles = Vec::new();

        for row in table.range(..)? {
            let (_, owner) = row?;

            if owner.global_key == global_key {
                profiles.push(owner.profile_id);
            }
        }

        Ok(profiles)
    }

    pub fn local_copy(
        &self,
        profile_id: &ProfileId,
        key: &TitleKey,
        episode: Option<&EpisodeRef>,
    ) -> Result<Option<LocalCopy>, DownloadEngineError> {
        let episode = episode.unwrap_or(&EpisodeRef::Movie);

        self.find_local_copy(profile_id, |job| {
            job.metadata.server_item().as_ref() == Some(key)
                || job.canonical_title.as_ref() == Some(key)
                    && job
                        .canonical_episode
                        .as_ref()
                        .is_none_or(|saved| saved == episode)
        })
    }

    pub fn find_local_copy(
        &self,
        profile_id: &ProfileId,
        wanted: impl Fn(&DownloadJob) -> bool,
    ) -> Result<Option<LocalCopy>, DownloadEngineError> {
        let root = self.root();

        Ok(self
            .list_for_profile(profile_id)?
            .iter()
            .filter(|job| job.state == DownloadState::Completed && wanted(job))
            .find_map(|job| resolve_local_copy(&root, job)))
    }

    pub fn local_copies(
        &self,
        profile_id: &ProfileId,
    ) -> Result<Vec<LocalCopy>, DownloadEngineError> {
        let root = self.root();

        Ok(self
            .list_for_profile(profile_id)?
            .iter()
            .filter(|job| job.state == DownloadState::Completed)
            .filter_map(|job| resolve_local_copy(&root, job))
            .collect())
    }

    pub fn get_for_profile(
        &self,
        profile_id: &ProfileId,
        global_key: &str,
    ) -> Result<Option<DownloadJob>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(owners) = read.open_if_exists(&OWNERS)? else {
            return Ok(None);
        };

        if owners.get((profile_id.as_str(), global_key))?.is_none() {
            return Ok(None);
        }

        let Some(jobs) = read.open_if_exists(&JOBS)? else {
            return Ok(None);
        };
        Ok(jobs.get(global_key)?.map(|job| self.up_to_date(job)))
    }

    pub fn local_copy_by_key(
        &self,
        profile_id: &ProfileId,
        global_key: &str,
    ) -> Result<Option<LocalCopy>, DownloadEngineError> {
        let root = self.root();
        let Some(job) = self.get_for_profile(profile_id, global_key)? else {
            return Ok(None);
        };

        if job.state != DownloadState::Completed {
            return Ok(None);
        }

        Ok(resolve_local_copy(&root, &job))
    }

    pub async fn shutdown(&self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);

        let active: Vec<_> = self.inner.active.lock().values().cloned().collect();

        for worker in active {
            worker.token.cancel();
        }

        self.inner.worker_token.cancel();
        self.inner.notify.notify_waiters();

        let handle = self.scheduler.lock().take();

        if let Some(handle) = handle {
            let _ = handle.await;
        }

        let worker_handles: Vec<_> = self.inner.workers.lock().drain(..).collect();

        for handle in worker_handles {
            let _ = handle.await;
        }
    }
}

impl Drop for DownloadEngine {
    fn drop(&mut self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);

        for worker in self.inner.active.lock().values() {
            worker.token.cancel();
        }

        self.inner.worker_token.cancel();
        self.inner.notify.notify_waiters();
    }
}

fn load_or_init_meta(store: &Store) -> Result<EngineMeta, DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&META)?;

    if let Some(meta) = table.get(META_KEY)? {
        return Ok(meta);
    }

    let meta = EngineMeta::default();

    table.insert(META_KEY, &meta)?;
    drop(table);
    write.commit()?;

    Ok(meta)
}

fn recover_on_startup(store: &Store, offline_mode: bool) -> Result<(), DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut to_update = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Running | DownloadState::Waiting { .. }
        ) {
            job.state = if offline_mode {
                DownloadState::Waiting {
                    reason: WaitReason::Offline,
                }
            } else {
                DownloadState::Queued
            };
            job.progress.speed_bytes_per_sec = 0;
            job.updated_at = now_timestamp();
            to_update.push(job);
        }
    }

    for job in to_update {
        table.insert(job.global_key.as_str(), &job)?;
    }

    drop(table);
    write.commit()?;

    Ok(())
}

fn find_existing_job(
    table: &akaru_store::WriteTable<'_, &str, DownloadJob>,
    request: &EnqueueRequest,
) -> Result<Option<DownloadJob>, DownloadEngineError> {
    if let Some(exact) = table.get(request.global_key.as_str())? {
        return Ok(Some(exact));
    }

    if let Payload::WebVideo(web) = &request.payload {
        if let Some(file) = web.file() {
            ensure_free_path(table, &request.global_key, file)?;
        }
        return Ok(None);
    }

    let Some(title) = &request.canonical_title else {
        return Ok(None);
    };

    if request.metadata.media_kind.is_reading() {
        return Ok(None);
    }

    for row in table.range(..)? {
        let (_, job) = row?;

        if !job.metadata.media_kind.is_reading()
            && job.canonical_title.as_ref() == Some(title)
            && job.canonical_episode == request.canonical_episode
            && job.metadata.may_be_the_same_episode(&request.metadata)
        {
            return Ok(Some(job));
        }
    }

    Ok(None)
}

fn ensure_free_path(
    table: &akaru_store::WriteTable<'_, &str, DownloadJob>,
    global_key: &str,
    file: &WebVideoFile,
) -> Result<(), DownloadEngineError> {
    let stem =
        |file: &WebVideoFile| Path::new(&file.relative_path.to_lowercase()).with_extension("");
    let wanted = stem(file);

    for row in table.range(..)? {
        let (_, job) = row?;

        if let Payload::WebVideo(other) = &job.payload
            && job.global_key != global_key
            && other.file().is_some_and(|other| stem(other) == wanted)
        {
            return Err(DownloadEngineError::PathInUse);
        }
    }

    Ok(())
}

fn settle_web_video(
    store: &Store,
    global_key: &str,
    details: WebVideoDetails,
) -> Result<DownloadJob, DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&JOBS)?;

    let mut job = table
        .get(global_key)?
        .ok_or_else(|| DownloadEngineError::NotFound(global_key.to_owned()))?;

    ensure_free_path(&table, global_key, &details.file)?;

    job.metadata = details.metadata;
    job.attachments = details.attachments;
    job.progress.total_bytes = details.file.bytes;
    job.updated_at = now_timestamp();
    if let Payload::WebVideo(web) = &mut job.payload {
        web.plan = WebVideoPlan::File(details.file);
    }

    table.insert(global_key, &job)?;
    drop(table);
    write.commit()?;

    Ok(job)
}

fn load_job(store: &Store, global_key: &str) -> Result<Option<DownloadJob>, DownloadEngineError> {
    let read = store.read()?;
    let Some(table) = read.open_if_exists(&JOBS)? else {
        return Ok(None);
    };

    Ok(table.get(global_key)?)
}

fn update_job(
    store: &Store,
    global_key: &str,
    mutate: impl FnOnce(&mut DownloadJob),
) -> Result<DownloadJob, DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&JOBS)?;

    let mut job = table
        .get(global_key)?
        .ok_or_else(|| DownloadEngineError::NotFound(global_key.to_owned()))?;

    mutate(&mut job);
    table.insert(global_key, &job)?;
    drop(table);
    write.commit()?;

    Ok(job)
}

fn expected_payload_bytes(payload: &Payload) -> Option<u64> {
    match payload {
        Payload::HttpFile(http) => {
            let mut sum = 0_u64;

            for part in http.parts() {
                sum = sum.saturating_add(part.source.expected_bytes?);
            }

            Some(sum)
        }
        Payload::WebVideo(web) => web.file().and_then(|file| file.bytes),
        Payload::HlsVod(_) => None,
        Payload::TorrentFile(torrent) => Some(torrent.bytes),
        Payload::InlineFile { bytes, .. } => Some(bytes.len() as u64),
        Payload::FileSet(set) => {
            let mut sum = 0_u64;

            for file in &set.files {
                sum = sum.saturating_add(file.source.expected_bytes?);
            }

            Some(sum)
        }
    }
}

fn now_timestamp() -> Timestamp {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    Timestamp::from_unix_millis(millis)
}

pub fn summarize_by_title(jobs: &[DownloadJob]) -> BTreeMap<String, Vec<DownloadJob>> {
    let mut groups: BTreeMap<String, Vec<DownloadJob>> = BTreeMap::new();

    for job in jobs {
        let group_key = job
            .metadata
            .series_title
            .clone()
            .unwrap_or_else(|| job.metadata.title.clone());

        groups.entry(group_key).or_default().push(job.clone());
    }

    groups
}
