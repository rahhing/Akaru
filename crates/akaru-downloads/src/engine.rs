use std::{
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use akaru_core::records::CoreRecords;
use akaru_net::{AddressPolicy, ClientProfile, FetchRequest, ScopedClient};
use akaru_store::{Record, Store, TableSpec};
use akaru_types::{
    DebridProvider, EpisodeRef, ProfileId, ServerBackend, ServerId, Timestamp, TitleKey,
};
use md5::Md5;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    fs::{self, OpenOptions},
    io::AsyncWriteExt,
    runtime::Handle,
    sync::{Notify, broadcast},
    task::JoinHandle,
    time::sleep,
};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::{
    error::{DownloadEngineError, DownloadErrorClass, IoErrorKind},
    hls::{download_hls_vod, hls_output_extension, parse_retry_after_ms},
    model::{
        Attachment, AttachmentKind, AttachmentSource, Checksum, DownloadEvent,
        DownloadItemMetadata, DownloadJob, DownloadMediaKind, DownloadOwnerRecord,
        DownloadProgress, DownloadState, EngineSettings, EnqueueOutcome, EnqueueRequest,
        FileSetPayload, HlsVodPayload, HttpFilePayload, HttpSource, LocalAttachment, LocalCopy,
        NewOfflineOp, OfflineOpAction, OfflineProgressOp, Payload, QueueHaltReason, SourceAuth,
        SourceKind, SyncRuleLink, SyncRuleRecord, TorrentFilePayload, WaitReason,
    },
    storage::{
        DiskSpaceProbe, StatvfsProbe, default_downloads_root, download_tag, hls_state_path,
        part_temp_path, prune_empty_parents, resolve_relative,
    },
};

const JOBS: TableSpec<&str, DownloadJob> = TableSpec::new("download_jobs_v1");
const OWNERS: TableSpec<(&str, &str), DownloadOwnerRecord> = TableSpec::new("download_owners_v1");
const OFFLINE_OPS: TableSpec<u64, OfflineProgressOp> = TableSpec::new("offline_progress_ops_v1");
const SYNC_RULES: TableSpec<(&str, u64), SyncRuleRecord> = TableSpec::new("download_sync_rules_v1");
const SYNC_RULE_LINKS: TableSpec<(u64, &str, &str), SyncRuleLink> =
    TableSpec::new("download_sync_rule_links_v1");
const META: TableSpec<&str, EngineMeta> = TableSpec::new("download_engine_meta_v1");
const META_KEY: &str = "engine";
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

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
}

struct EngineInner {
    store: Arc<Store>,
    default_root: PathBuf,
    client: ScopedClient,
    public_client: ScopedClient,
    disk_probe: Arc<dyn DiskSpaceProbe>,
    runtime: Handle,
    meta: RwLock<EngineMeta>,
    queue_halted: RwLock<Option<QueueHaltReason>>,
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

    pub fn with_probe(
        store: Arc<Store>,
        runtime: Handle,
        default_root: Option<PathBuf>,
        address_policy: AddressPolicy,
        disk_probe: Arc<dyn DiskSpaceProbe>,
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

        let (events, _) = broadcast::channel(256);
        let inner = Arc::new(EngineInner {
            store,
            default_root,
            client,
            public_client,
            disk_probe,
            runtime: runtime.clone(),
            meta: RwLock::new(meta),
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

    pub fn root(&self) -> PathBuf {
        self.inner
            .meta
            .read()
            .settings
            .custom_root
            .clone()
            .unwrap_or_else(|| self.inner.default_root.clone())
    }

    /// Measure a resolved server part without starting a transfer or following
    /// redirects. Use the same credential and address checks as the queue.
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
        self.inner.queue_halted.read().clone()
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
            Payload::HlsVod(_) | Payload::TorrentFile(_) | Payload::InlineFile { .. } => None,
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
        write.commit()?;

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

        // The scheduler checks free space and wakes all disk waiters together.
        // Clearing the global halt here would strand other waiting jobs.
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

        delete_job_files(&root, &removed);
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

            delete_job_files(&root, &job);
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
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&JOBS)? else {
            return Ok(None);
        };

        Ok(table.get(global_key)?)
    }

    pub fn list(&self) -> Result<Vec<DownloadJob>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&JOBS)? else {
            return Ok(Vec::new());
        };
        let mut jobs: Vec<_> = table
            .range(..)?
            .map(|row| row.map(|(_, job)| job))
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
                jobs.push(job);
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
        let root = self.root();
        let jobs = self.list_for_profile(profile_id)?;

        for job in jobs {
            if job.state != DownloadState::Completed {
                continue;
            }

            let key_matches = job.canonical_title.as_ref() == Some(key)
                || match key {
                    TitleKey::Server { server, item } => {
                        job.metadata.server_id.as_ref() == Some(server)
                            && job.metadata.server_item_id.as_ref() == Some(item)
                    }
                    _ => false,
                };

            if !key_matches {
                continue;
            }

            if let Some(expected_ep) = episode
                && job.canonical_episode.as_ref() != Some(expected_ep)
                && job.canonical_episode.is_some()
            {
                continue;
            }

            if let Some(copy) = resolve_local_copy(&root, &job) {
                return Ok(Some(copy));
            }
        }

        Ok(None)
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
        Ok(jobs.get(global_key)?)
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

    pub fn record_offline_op(
        &self,
        input: NewOfflineOp,
    ) -> Result<OfflineProgressOp, DownloadEngineError> {
        Ok(self.replace_offline_progress(input, None)?)
    }

    pub fn replace_offline_progress(
        &self,
        input: NewOfflineOp,
        previous: Option<u64>,
    ) -> Result<OfflineProgressOp, akaru_store::StoreError> {
        let write = self.inner.store.write()?;
        let mut meta_table = write.open(&META)?;
        let mut ops_table = write.open(&OFFLINE_OPS)?;
        let mut meta = self.inner.meta.write();

        let revision = meta.next_revision;

        meta.next_revision = meta.next_revision.saturating_add(1);

        let op = OfflineProgressOp {
            revision,
            profile_id: input.profile_id,
            item: input.item,
            server_id: input.server_id,
            server_item_id: input.server_item_id,
            scope: input.scope,
            action: input.action,
            occurred_at: input.occurred_at,
        };

        meta_table.insert(META_KEY, &*meta)?;
        if let Some(previous) = previous
            && let Some(old) = ops_table.get(previous)?
            && matches!(old.action, OfflineOpAction::Progress { .. })
            && old.profile_id == op.profile_id
            && old.server_id == op.server_id
            && old.server_item_id == op.server_item_id
            && old.item == op.item
            && old.scope == op.scope
        {
            ops_table.remove(previous)?;
        }
        ops_table.insert(revision, &op)?;
        drop(ops_table);
        drop(meta_table);
        write.commit()?;

        Ok(op)
    }

    pub fn pending_offline_ops(
        &self,
        profile_id: Option<&ProfileId>,
    ) -> Result<Vec<OfflineProgressOp>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&OFFLINE_OPS)? else {
            return Ok(Vec::new());
        };
        let mut ops = Vec::new();

        for row in table.range(..)? {
            let (_, op) = row?;

            if profile_id.is_none_or(|id| &op.profile_id == id) {
                ops.push(op);
            }
        }

        Ok(ops)
    }

    pub fn remove_offline_ops(&self, revisions: &[u64]) -> Result<(), DownloadEngineError> {
        if revisions.is_empty() {
            return Ok(());
        }

        let write = self.inner.store.write()?;
        let mut table = write.open(&OFFLINE_OPS)?;

        for &revision in revisions {
            table.remove(revision)?;
        }

        drop(table);
        write.commit()?;

        Ok(())
    }

    pub fn list_sync_rules(
        &self,
        profile_id: &ProfileId,
    ) -> Result<Vec<SyncRuleRecord>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&SYNC_RULES)? else {
            return Ok(Vec::new());
        };
        let prefix = profile_id.as_str();
        let mut rules = Vec::new();

        for row in table.range((prefix, 0)..)? {
            let (key, rule) = row?;

            if key.value().0 != prefix {
                break;
            }

            rules.push(rule);
        }

        Ok(rules)
    }

    pub fn upsert_sync_rule(
        &self,
        mut rule: SyncRuleRecord,
    ) -> Result<SyncRuleRecord, DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut meta_table = write.open(&META)?;
        let mut rules_table = write.open(&SYNC_RULES)?;

        if rule.id == 0 {
            let mut meta = self.inner.meta.write();

            rule.id = meta.next_rule_id;
            meta.next_rule_id = meta.next_rule_id.saturating_add(1);
            meta_table.insert(META_KEY, &*meta)?;
        }

        rules_table.insert((rule.profile_id.as_str(), rule.id), &rule)?;
        drop(rules_table);
        drop(meta_table);
        write.commit()?;

        Ok(rule)
    }

    pub fn delete_sync_rule(
        &self,
        profile_id: &ProfileId,
        rule_id: u64,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut rules_table = write.open(&SYNC_RULES)?;
        let mut links_table = write.open(&SYNC_RULE_LINKS)?;

        if !rules_table.remove((profile_id.as_str(), rule_id))? {
            return Err(DownloadEngineError::SyncRuleNotFound(rule_id));
        }

        let link_keys: Vec<_> = links_table
            .range((rule_id, "", "")..)?
            .take_while(|row| row.as_ref().is_ok_and(|(key, _)| key.value().0 == rule_id))
            .filter_map(|row| {
                let (key, _) = row.ok()?;
                let (id, prof, item) = key.value();

                Some((id, prof.to_owned(), item.to_owned()))
            })
            .collect();

        for (id, prof, item) in link_keys {
            links_table.remove((id, prof.as_str(), item.as_str()))?;
        }

        drop(links_table);
        drop(rules_table);
        write.commit()?;

        Ok(())
    }

    pub fn link_sync_rule_download(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
        download_global_key: &str,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut links = write.open(&SYNC_RULE_LINKS)?;

        links.insert(
            (rule_id, profile_id.as_str(), download_global_key),
            &SyncRuleLink {
                sync_rule_id: rule_id,
                profile_id: profile_id.clone(),
                download_global_key: download_global_key.to_owned(),
            },
        )?;
        drop(links);
        write.commit()?;

        Ok(())
    }

    pub fn sync_rule_downloads(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
    ) -> Result<Vec<String>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&SYNC_RULE_LINKS)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();

        for row in table.range((rule_id, profile_id.as_str(), "")..)? {
            let (key, link) = row?;

            if key.value().0 != rule_id || key.value().1 != profile_id.as_str() {
                break;
            }

            out.push(link.download_global_key);
        }

        Ok(out)
    }

    pub fn unlink_sync_rule_download(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
        download_global_key: &str,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut links = write.open(&SYNC_RULE_LINKS)?;

        links.remove((rule_id, profile_id.as_str(), download_global_key))?;
        drop(links);
        write.commit()?;

        Ok(())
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

fn reconcile_satra2_records(store: &Store) -> Result<(), DownloadEngineError> {
    let core = CoreRecords::new(store)?;
    let legacy_downloads = core.downloads()?;
    let legacy_owners = core.download_owners()?;
    let legacy_rules = core.sync_rules()?;
    let legacy_links = core.sync_rule_downloads()?;

    if legacy_downloads.is_empty()
        && legacy_owners.is_empty()
        && legacy_rules.is_empty()
        && legacy_links.is_empty()
    {
        return Ok(());
    }

    let write = store.write()?;
    let mut jobs = write.open(&JOBS)?;
    let mut owners = write.open(&OWNERS)?;
    let mut rules = write.open(&SYNC_RULES)?;
    let mut links = write.open(&SYNC_RULE_LINKS)?;
    let mut meta_table = write.open(&META)?;

    let mut meta = meta_table.get(META_KEY)?.unwrap_or_default();
    let mut owner_backend = HashMap::new();

    for owner in legacy_owners {
        owner_backend.insert(owner.global_key.clone(), owner.backend);

        let key = (owner.profile_id.as_str(), owner.global_key.as_str());

        if owners.get(key)?.is_none() {
            owners.insert(
                key,
                &DownloadOwnerRecord {
                    profile_id: owner.profile_id.clone(),
                    global_key: owner.global_key.clone(),
                    created_at: owner.created_at,
                },
            )?;
        }
    }

    for legacy in legacy_downloads {
        if jobs.get(legacy.global_key.as_str())?.is_some() {
            continue;
        }

        let backend = owner_backend
            .get(&legacy.global_key)
            .copied()
            .flatten()
            .unwrap_or(ServerBackend::Jellyfin);
        let state = match legacy.status {
            3 => DownloadState::Completed,
            2 => DownloadState::Paused,
            4..=6 => DownloadState::Failed {
                error: DownloadErrorClass::Transport,
                attempts: legacy.retry_count,
                next_retry_at: None,
            },
            _ => DownloadState::Queued,
        };
        let media_kind = match legacy.media_type.as_str() {
            "movie" => DownloadMediaKind::Movie,
            "episode" => DownloadMediaKind::Episode,
            _ => DownloadMediaKind::Other,
        };
        let additional_parts: Vec<String> =
            legacy.additional_part_paths.into_iter().flatten().collect();
        let primary_path = legacy.video_file_path.clone().unwrap_or_default();
        let part_payloads = additional_parts
            .iter()
            .map(|path| crate::model::HttpPartPayload {
                source: HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: String::new(),
                    headers: Vec::new(),
                    expected_bytes: None,
                    checksum: None,
                },
                relative_path: path.clone(),
                duration_ms: None,
                offset_ms: 0,
            })
            .collect();
        let mut resolved_attachments = Vec::new();

        if let Some(thumb) = &legacy.thumb_path {
            resolved_attachments.push(thumb.clone());
        }

        let job = DownloadJob {
            global_key: legacy.global_key.clone(),
            canonical_title: Some(TitleKey::Server {
                server: legacy.server_id.clone(),
                item: legacy.rating_key.clone(),
            }),
            canonical_episode: if media_kind == DownloadMediaKind::Movie {
                Some(EpisodeRef::Movie)
            } else if legacy.media_index > 0 {
                Some(EpisodeRef::Main {
                    number: legacy.media_index,
                })
            } else {
                None
            },
            md5_tag: legacy
                .md5_tag
                .unwrap_or_else(|| download_tag(&legacy.global_key)),
            source: SourceKind::MediaServer {
                server_id: legacy.server_id.clone(),
                backend,
                server_name: backend.as_str().to_owned(),
            },
            metadata: DownloadItemMetadata {
                title: legacy
                    .library_title
                    .clone()
                    .unwrap_or_else(|| legacy.rating_key.to_string()),
                series_title: None,
                media_kind,
                season: None,
                episode: (legacy.media_index > 0).then_some(legacy.media_index),
                chapter: None,
                year: None,
                duration_ms: None,
                server_id: Some(legacy.server_id),
                server_item_id: Some(legacy.rating_key),
                library_id: legacy.library_id,
                library_title: legacy.library_title,
                media_source_id: legacy.media_source_id,
                quality_label: None,
            },
            payload: Payload::HttpFile(HttpFilePayload {
                primary: crate::model::HttpPartPayload {
                    source: HttpSource {
                        auth: SourceAuth::Anonymous,
                        url: String::new(),
                        headers: Vec::new(),
                        expected_bytes: legacy.total_bytes,
                        checksum: None,
                    },
                    relative_path: primary_path,
                    duration_ms: None,
                    offset_ms: 0,
                },
                additional_parts: part_payloads,
            }),
            attachments: Vec::new(),
            state,
            progress: DownloadProgress {
                downloaded_bytes: legacy.downloaded_bytes,
                total_bytes: legacy.total_bytes,
                completed_units: u32::from(legacy.status == 3),
                total_units: Some(1 + u32::try_from(additional_parts.len()).unwrap_or(0)),
                speed_bytes_per_sec: 0,
            },
            resolved_primary_path: legacy.video_file_path,
            resolved_part_paths: additional_parts,
            resolved_attachment_paths: resolved_attachments,
            created_at: legacy.downloaded_at.unwrap_or_else(now_timestamp),
            updated_at: legacy.downloaded_at.unwrap_or_else(now_timestamp),
            completed_at: legacy.downloaded_at,
            is_legacy_bridge: true,
        };

        jobs.insert(job.global_key.as_str(), &job)?;
    }

    for rule in legacy_rules {
        let Some(profile_id) = rule.profile_id else {
            continue;
        };
        let key = (profile_id.as_str(), rule.id);

        if rules.get(key)?.is_some() {
            continue;
        }

        meta.next_rule_id = meta.next_rule_id.max(rule.id.saturating_add(1));

        let record = SyncRuleRecord {
            id: rule.id,
            profile_id: profile_id.clone(),
            title_key: TitleKey::Server {
                server: rule.server_id.clone(),
                item: rule.rating_key.clone(),
            },
            title_name: format!("Item {}", rule.rating_key),
            server_id: rule.server_id,
            rating_key: rule.rating_key,
            global_key: rule.global_key,
            target_type: rule.target_type,
            episode_count: rule.episode_count,
            enabled: rule.enabled,
            download_filter: rule.download_filter,
            include_specials: rule.include_specials,
            created_at: rule.created_at,
            last_executed_at: rule.last_executed_at,
            is_legacy_bridge: true,
        };

        rules.insert(key, &record)?;
    }

    for link in legacy_links {
        let key = (
            link.sync_rule_id,
            link.profile_id.as_str(),
            link.download_global_key.as_str(),
        );

        if links.get(key)?.is_none() {
            links.insert(
                key,
                &SyncRuleLink {
                    sync_rule_id: link.sync_rule_id,
                    profile_id: link.profile_id.clone(),
                    download_global_key: link.download_global_key.clone(),
                },
            )?;
        }
    }

    meta_table.insert(META_KEY, &meta)?;
    drop(meta_table);
    drop(links);
    drop(rules);
    drop(owners);
    drop(jobs);
    write.commit()?;

    Ok(())
}

async fn scheduler_loop(inner: Arc<EngineInner>) {
    loop {
        if inner.shutdown.load(Ordering::SeqCst) {
            break;
        }

        let next_wakeup = schedule_pass(&inner);

        tokio::select! {
            _ = inner.notify.notified() => {}
            _ = inner.worker_token.cancelled() => break,
            _ = async {
                match next_wakeup {
                    Some(delay) => sleep(delay).await,
                    None => std::future::pending::<()>().await,
                }
            } => {}
        }
    }
}

fn schedule_pass(inner: &Arc<EngineInner>) -> Option<Duration> {
    if inner.shutdown.load(Ordering::SeqCst) {
        return None;
    }

    let meta = inner.meta.read().clone();

    if meta.offline_mode {
        return None;
    }

    let root = meta
        .settings
        .custom_root
        .clone()
        .unwrap_or_else(|| inner.default_root.clone());
    let now = now_timestamp();
    let mut earliest_retry: Option<i64> = None;

    // Drop the read guard before attempting to clear the halt with a write lock.
    let halt = inner.queue_halted.read().clone();

    if let Some(QueueHaltReason::DiskFull {
        required_bytes,
        available_bytes,
    }) = halt
    {
        let Ok(available) = inner.disk_probe.available_bytes(&root) else {
            return Some(Duration::from_secs(5));
        };
        // For an OS-level out-of-space error without a known requirement,
        // never retry immediately against the same free-space reading.
        let recovered = match required_bytes {
            Some(bytes) => available >= bytes.saturating_add(meta.settings.min_free_bytes),
            None => available > available_bytes && available >= meta.settings.min_free_bytes,
        };

        if !recovered || transition_disk_full_to_queued(inner).is_err() {
            return Some(Duration::from_secs(5));
        }
        *inner.queue_halted.write() = None;

        let _ = inner.events.send(DownloadEvent::QueueResumed);
    }

    let Ok(jobs) = load_all_jobs(&inner.store) else {
        return None;
    };

    let mut runnable = Vec::new();

    for job in jobs {
        match &job.state {
            DownloadState::Queued
            | DownloadState::Waiting {
                reason:
                    WaitReason::ServerLimit { .. }
                    | WaitReason::HostLimit { .. }
                    | WaitReason::GlobalLimit
                    | WaitReason::Offline,
            } => runnable.push(job),
            DownloadState::Failed {
                next_retry_at: Some(at),
                ..
            } => {
                if at.unix_millis() <= now.unix_millis() {
                    // Keep the failure count until a worker can take this job. A
                    // Queued write loses the count and adds a commit per retry.
                    runnable.push(job);
                } else {
                    let wait = at.unix_millis().saturating_sub(now.unix_millis());

                    earliest_retry = Some(earliest_retry.map_or(wait, |prev| prev.min(wait)));
                }
            }
            _ => {}
        }
    }

    runnable.sort_by_key(|job| job.created_at);

    let active_snapshot = {
        let active = inner.active.lock();
        let mut by_source: HashMap<String, usize> = HashMap::new();
        let mut by_host: HashMap<String, usize> = HashMap::new();

        for worker in active.values() {
            *by_source.entry(worker.source_key.clone()).or_insert(0) += 1;
            *by_host.entry(worker.host.clone()).or_insert(0) += 1;
        }

        (active.len(), by_source, by_host)
    };
    let (mut active_total, mut by_source, mut by_host) = active_snapshot;

    for job in runnable {
        if inner.active.lock().contains_key(&job.global_key) {
            continue;
        }

        let source_key = job.source.concurrency_key();
        let host = primary_host(&job.payload);
        let source_limit = job.source.per_source_limit(&meta.settings);

        let wait_reason = if active_total >= meta.settings.global_concurrency {
            Some(WaitReason::GlobalLimit)
        } else if by_source.get(&source_key).copied().unwrap_or(0) >= source_limit {
            Some(WaitReason::ServerLimit {
                server_name: job.source.display_name(),
            })
        } else if !host.is_empty()
            && by_host.get(&host).copied().unwrap_or(0) >= meta.settings.host_concurrency
        {
            Some(WaitReason::HostLimit { host: host.clone() })
        } else {
            None
        };

        let previous_attempts = match &job.state {
            DownloadState::Failed { attempts, .. } => *attempts,
            _ => 0,
        };

        if let Some(reason) = wait_reason {
            // A worker finishing will wake the scheduler. Leave a due retry in
            // Failed until then so a concurrency limit cannot reset its budget.
            let waiting = DownloadState::Waiting { reason };

            if previous_attempts == 0
                && job.state != waiting
                && let Ok(Some(updated)) = schedule_transition(&inner.store, &job, waiting, now)
            {
                let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
            }

            continue;
        }

        let remaining_required = expected_payload_bytes(&job.payload)
            .map(|total| total.saturating_sub(job.progress.downloaded_bytes));

        if let Some(required) = remaining_required
            && let Ok(available) = inner.disk_probe.available_bytes(&root)
            && available < required.saturating_add(meta.settings.min_free_bytes)
        {
            let reason = WaitReason::DiskFull {
                available_bytes: available,
                required_bytes: Some(required),
            };
            let halt = QueueHaltReason::DiskFull {
                available_bytes: available,
                required_bytes: Some(required),
            };

            let updated = if previous_attempts == 0 {
                let Ok(Some(updated)) =
                    schedule_transition(&inner.store, &job, DownloadState::Waiting { reason }, now)
                else {
                    continue;
                };
                Some(updated)
            } else {
                None
            };

            *inner.queue_halted.write() = Some(halt.clone());
            if let Some(updated) = updated {
                let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
            }

            let _ = inner.events.send(DownloadEvent::QueueHalted(halt));

            return Some(Duration::from_secs(5));
        }

        if let Ok(Some(running)) =
            schedule_transition(&inner.store, &job, DownloadState::Running, now)
        {
            let token = inner.worker_token.child_token();
            let worker = Arc::new(ActiveWorker {
                token: token.clone(),
                source_key: source_key.clone(),
                host: host.clone(),
            });

            inner
                .active
                .lock()
                .insert(job.global_key.clone(), Arc::clone(&worker));
            active_total += 1;
            *by_source.entry(source_key).or_insert(0) += 1;
            *by_host.entry(host).or_insert(0) += 1;

            let _ = inner
                .events
                .send(DownloadEvent::Updated(Box::new(running.clone())));

            let job_inner = Arc::clone(inner);
            let job_root = root.clone();
            let settings = meta.settings.clone();

            let handle = inner.runtime.spawn(async move {
                run_worker(
                    job_inner,
                    worker,
                    running,
                    job_root,
                    settings,
                    previous_attempts,
                )
                .await;
            });
            let mut workers = inner.workers.lock();

            workers.retain(|existing| !existing.is_finished());
            workers.push(handle);
        }
    }

    earliest_retry.map(|ms| Duration::from_millis(u64::try_from(ms.max(10)).unwrap_or(1000)))
}

async fn run_worker(
    inner: Arc<EngineInner>,
    worker: Arc<ActiveWorker>,
    mut job: DownloadJob,
    root: PathBuf,
    settings: EngineSettings,
    previous_attempts: u32,
) {
    let global_key = job.global_key.clone();
    let result = tokio::select! {
        biased;
        _ = worker.token.cancelled() => Err(WorkerStop::Cancelled),
        outcome = execute_payload(&inner, &mut job, &root, &settings) => outcome,
    };

    inner.active.lock().remove(&global_key);

    match result {
        Ok(()) => {
            if let Ok(updated) = update_job(&inner.store, &global_key, |entry| {
                entry.state = DownloadState::Completed;
                entry.progress = job.progress.clone();
                entry.progress.speed_bytes_per_sec = 0;
                entry.resolved_primary_path = job.resolved_primary_path.clone();
                entry.resolved_part_paths = job.resolved_part_paths.clone();
                entry.resolved_attachment_paths = job.resolved_attachment_paths.clone();
                entry.completed_at = Some(now_timestamp());
                entry.updated_at = now_timestamp();
            }) {
                let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
            }
        }
        // Pause, offline mode and removal already own their persisted state.
        // The cancelled worker must not overwrite a later resume.
        Err(WorkerStop::Cancelled) => {}
        Err(WorkerStop::Failed { error, required }) => {
            if error == DownloadErrorClass::DiskFull {
                let available = inner.disk_probe.available_bytes(&root).unwrap_or(0);

                let halt = QueueHaltReason::DiskFull {
                    available_bytes: available,
                    required_bytes: required,
                };

                *inner.queue_halted.write() = Some(halt.clone());

                if let Ok(updated) = update_job(&inner.store, &global_key, |entry| {
                    entry.state = DownloadState::Waiting {
                        reason: WaitReason::DiskFull {
                            available_bytes: available,
                            required_bytes: required,
                        },
                    };
                    entry.progress.speed_bytes_per_sec = 0;
                    entry.updated_at = now_timestamp();
                }) {
                    let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
                }

                let _ = inner.events.send(DownloadEvent::QueueHalted(halt));
            } else {
                let attempts = previous_attempts.saturating_add(1);
                let next_retry_at = if error.is_permanent() || attempts > settings.max_retries {
                    None
                } else {
                    let shift = attempts.saturating_sub(1).min(10);
                    let exp = settings
                        .base_retry_delay_ms
                        .saturating_mul(1_u64 << shift)
                        .min(settings.max_retry_delay_ms);
                    let delay_ms = match &error {
                        DownloadErrorClass::RateLimited {
                            retry_after_ms: Some(retry),
                        } => exp.max(*retry),
                        _ => exp,
                    };

                    Some(Timestamp::from_unix_millis(
                        now_timestamp()
                            .unix_millis()
                            .saturating_add(i64::try_from(delay_ms).unwrap_or(30_000)),
                    ))
                };

                if let Ok(updated) = update_job(&inner.store, &global_key, |entry| {
                    entry.state = DownloadState::Failed {
                        error,
                        attempts,
                        next_retry_at,
                    };
                    entry.progress.speed_bytes_per_sec = 0;
                    entry.updated_at = now_timestamp();
                }) {
                    let _ = inner.events.send(DownloadEvent::Updated(Box::new(updated)));
                }
            }
        }
    }

    inner.notify.notify_one();
}

enum WorkerStop {
    Cancelled,
    Failed {
        error: DownloadErrorClass,
        required: Option<u64>,
    },
}

impl From<DownloadErrorClass> for WorkerStop {
    fn from(error: DownloadErrorClass) -> Self {
        Self::Failed {
            error,
            required: None,
        }
    }
}

impl WorkerStop {
    fn disk_full(bytes: u64) -> Self {
        Self::Failed {
            error: DownloadErrorClass::DiskFull,
            required: Some(bytes),
        }
    }
}

async fn execute_payload(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    root: &Path,
    settings: &EngineSettings,
) -> Result<(), WorkerStop> {
    let mut speed_meter = SpeedMeter::new();
    let mut last_emit = Instant::now();

    match job.payload.clone() {
        Payload::HttpFile(http) => {
            execute_http_file(
                inner,
                job,
                &http,
                root,
                settings,
                &mut speed_meter,
                &mut last_emit,
            )
            .await?;
        }
        Payload::HlsVod(hls) => {
            execute_hls_vod(inner, job, &hls, root, &mut speed_meter, &mut last_emit).await?;
        }
        Payload::FileSet(set) => {
            execute_file_set(
                inner,
                job,
                &set,
                root,
                settings,
                &mut speed_meter,
                &mut last_emit,
            )
            .await?;
        }
        Payload::TorrentFile(torrent) => {
            execute_torrent(
                inner,
                job,
                &torrent,
                root,
                settings,
                &mut speed_meter,
                &mut last_emit,
            )
            .await?;
        }
        Payload::InlineFile {
            bytes,
            relative_path,
        } => {
            let target = resolve_relative(root, &relative_path)
                .map_err(|_| DownloadErrorClass::InvalidPath)?;
            let temp = part_temp_path(&target);

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|error| map_io_error(&error))?;
            }

            fs::write(&temp, &bytes)
                .await
                .map_err(|error| map_io_error(&error))?;

            if fs::metadata(&target).await.is_ok() {
                fs::remove_file(&target)
                    .await
                    .map_err(|error| map_io_error(&error))?;
            }

            fs::rename(&temp, &target)
                .await
                .map_err(|error| map_io_error(&error))?;

            job.progress.downloaded_bytes = bytes.len() as u64;
            job.resolved_primary_path = Some(relative_path);
        }
    }

    let attachment_paths = download_attachments(inner, &job.attachments, root).await;

    job.resolved_attachment_paths = attachment_paths;

    Ok(())
}

#[cfg(target_os = "ios")]
async fn execute_torrent(
    _inner: &EngineInner,
    _job: &mut DownloadJob,
    _torrent: &TorrentFilePayload,
    _root: &Path,
    _settings: &EngineSettings,
    _speed: &mut SpeedMeter,
    _last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    Err(DownloadErrorClass::PlatformUnsupported.into())
}

#[cfg(not(target_os = "ios"))]
async fn execute_torrent(
    inner: &EngineInner,
    job: &mut DownloadJob,
    torrent: &TorrentFilePayload,
    root: &Path,
    settings: &EngineSettings,
    speed: &mut SpeedMeter,
    last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    let target = resolve_relative(root, &torrent.relative_path)
        .map_err(|_| DownloadErrorClass::InvalidPath)?;
    let mut staging = target.as_os_str().to_owned();

    staging.push(".torrent");

    let staging = PathBuf::from(staging);
    let bytes = match fs::metadata(&target).await {
        Ok(metadata) if metadata.len() == torrent.bytes => metadata.len(),
        _ => {
            let magnet = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.torrent_magnet(&torrent.secret))
                .ok_or(DownloadErrorClass::MissingSource)?;

            if !staging.exists()
                && inner
                    .disk_probe
                    .available_bytes(root)
                    .is_ok_and(|available| {
                        available < torrent.bytes.saturating_add(settings.min_free_bytes)
                    })
            {
                return Err(WorkerStop::disk_full(torrent.bytes));
            }

            let mut last = 0;

            let bytes = akaru_torrent::download_file(
                &magnet,
                torrent.index,
                &staging,
                &target,
                |current| {
                    let current = current.min(torrent.bytes);
                    let rate = speed.record(current.saturating_sub(last));

                    last = current;
                    job.progress.downloaded_bytes = current;
                    job.progress.speed_bytes_per_sec = rate;

                    maybe_emit_progress(inner, job, last_emit);
                },
            )
            .await
            .map_err(|error| match error {
                akaru_torrent::TorrentError::StartupTimeout(_) => DownloadErrorClass::Timeout,
                akaru_torrent::TorrentError::FileMissing { .. } => {
                    DownloadErrorClass::MissingSource
                }
                akaru_torrent::TorrentError::Staging(error)
                | akaru_torrent::TorrentError::Move(error)
                | akaru_torrent::TorrentError::Unavailable(error) => map_io_error(&error),
                _ => DownloadErrorClass::Transport,
            })?;

            if bytes != torrent.bytes {
                return Err(DownloadErrorClass::ChecksumMismatch.into());
            }

            bytes
        }
    };

    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);
    job.resolved_primary_path = Some(torrent.relative_path.clone());
    job.resolved_part_paths.clear();

    Ok(())
}

async fn execute_http_file(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    http: &HttpFilePayload,
    root: &Path,
    settings: &EngineSettings,
    speed_meter: &mut SpeedMeter,
    last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    let parts: Vec<_> = http.parts().collect();
    let total_parts = u32::try_from(parts.len()).unwrap_or(u32::MAX);
    let mut completed_bytes_base = 0_u64;
    let mut resolved_parts = Vec::new();

    for (index, part) in parts.iter().enumerate() {
        let target = resolve_relative(root, &part.relative_path)
            .map_err(|_| DownloadErrorClass::InvalidPath)?;
        let part_bytes = download_http_with_resume(
            inner,
            &part.source,
            &target,
            root,
            settings.min_free_bytes,
            |current_bytes, total_part_bytes, delta| {
                let speed = speed_meter.record(delta);

                job.progress.downloaded_bytes = completed_bytes_base.saturating_add(current_bytes);

                if parts.len() == 1 && total_part_bytes.is_some() {
                    job.progress.total_bytes = total_part_bytes;
                }

                job.progress.speed_bytes_per_sec = speed;
                maybe_emit_progress(inner, job, last_emit);
            },
        )
        .await?;

        completed_bytes_base = completed_bytes_base.saturating_add(part_bytes);
        job.progress.downloaded_bytes = completed_bytes_base;
        job.progress.completed_units = u32::try_from(index + 1).unwrap_or(u32::MAX);
        job.progress.total_units = Some(total_parts);

        if index == 0 {
            job.resolved_primary_path = Some(part.relative_path.clone());
        } else {
            resolved_parts.push(part.relative_path.clone());
        }
    }

    job.resolved_part_paths = resolved_parts;

    if parts.len() > 1 || job.progress.total_bytes.is_none() {
        job.progress.total_bytes = Some(completed_bytes_base);
    }

    Ok(())
}

async fn execute_hls_vod(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    hls: &HlsVodPayload,
    root: &Path,
    speed_meter: &mut SpeedMeter,
    last_emit: &mut Instant,
) -> Result<(), DownloadErrorClass> {
    let initial_target =
        resolve_relative(root, &hls.relative_path).map_err(|_| DownloadErrorClass::InvalidPath)?;
    let (bytes, total_segments, is_fmp4) = download_hls_vod(
        &inner.client,
        &hls.playlist_url,
        &hls.headers,
        &initial_target,
        hls.variant_policy,
        |downloaded, completed_segs, total_segs, delta| {
            let speed = speed_meter.record(delta);

            job.progress.downloaded_bytes = downloaded;
            job.progress.completed_units = completed_segs;
            job.progress.total_units = Some(total_segs);
            job.progress.speed_bytes_per_sec = speed;
            maybe_emit_progress(inner, job, last_emit);
        },
    )
    .await?;

    let expected_ext = hls_output_extension(is_fmp4);
    let final_relative = adjust_hls_extension(&hls.relative_path, expected_ext);
    let final_target =
        resolve_relative(root, &final_relative).map_err(|_| DownloadErrorClass::InvalidPath)?;

    if final_target != initial_target {
        if let Some(parent) = final_target.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|err| map_io_error(&err))?;
        }

        fs::rename(&initial_target, &final_target)
            .await
            .map_err(|err| map_io_error(&err))?;
    }

    job.resolved_primary_path = Some(final_relative);
    job.progress.downloaded_bytes = bytes;
    job.progress.total_bytes = Some(bytes);
    job.progress.completed_units = total_segments;
    job.progress.total_units = Some(total_segments);

    Ok(())
}

async fn execute_file_set(
    inner: &Arc<EngineInner>,
    job: &mut DownloadJob,
    set: &FileSetPayload,
    root: &Path,
    settings: &EngineSettings,
    speed_meter: &mut SpeedMeter,
    last_emit: &mut Instant,
) -> Result<(), WorkerStop> {
    let dir_rel = set.directory.trim_end_matches('/');
    let _ = resolve_relative(root, dir_rel).map_err(|_| DownloadErrorClass::InvalidPath)?;
    let total_files = u32::try_from(set.files.len()).unwrap_or(u32::MAX);
    let mut accumulated_bytes = 0_u64;
    let mut resolved = Vec::with_capacity(set.files.len());

    for (index, entry) in set.files.iter().enumerate() {
        let rel = if dir_rel.is_empty() {
            entry.relative_path.clone()
        } else {
            format!("{dir_rel}/{}", entry.relative_path.trim_start_matches('/'))
        };
        let target = resolve_relative(root, &rel).map_err(|_| DownloadErrorClass::InvalidPath)?;
        let file_bytes = download_http_with_resume(
            inner,
            &entry.source,
            &target,
            root,
            settings.min_free_bytes,
            |current_bytes, _, delta| {
                let speed = speed_meter.record(delta);

                job.progress.downloaded_bytes = accumulated_bytes.saturating_add(current_bytes);
                job.progress.speed_bytes_per_sec = speed;
                maybe_emit_progress(inner, job, last_emit);
            },
        )
        .await?;

        accumulated_bytes = accumulated_bytes.saturating_add(file_bytes);
        job.progress.downloaded_bytes = accumulated_bytes;
        job.progress.completed_units = u32::try_from(index + 1).unwrap_or(u32::MAX);
        job.progress.total_units = Some(total_files);
        resolved.push(rel);
        maybe_emit_progress(inner, job, last_emit);
    }

    job.resolved_primary_path = Some(dir_rel.to_owned());
    job.resolved_part_paths = resolved;
    job.progress.total_bytes = Some(accumulated_bytes);

    Ok(())
}

async fn download_http_with_resume<F>(
    inner: &EngineInner,
    source: &HttpSource,
    target: &Path,
    root: &Path,
    min_free_bytes: u64,
    mut on_progress: F,
) -> Result<u64, WorkerStop>
where
    F: FnMut(u64, Option<u64>, u64),
{
    if target.exists()
        && !part_temp_path(target).exists()
        && let Ok(meta) = fs::metadata(target).await
    {
        let len = meta.len();
        let size_matches = source.expected_bytes.is_none_or(|expected| expected == len);

        if len > 0 && size_matches {
            if let Some(checksum) = &source.checksum {
                verify_checksum(target, checksum).await?;
            }

            on_progress(len, Some(len), 0);

            return Ok(len);
        }
    }

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|err| map_io_error(&err))?;
    }

    let (url, private_headers, client) = match &source.auth {
        SourceAuth::Debrid {
            profile,
            provider,
            torrent,
            file,
        } => {
            let credentials = inner
                .credentials
                .read()
                .clone()
                .ok_or(DownloadErrorClass::MissingSource)?;

            let url = credentials
                .debrid_link(profile, *provider, torrent, file)
                .await?;

            (url, Vec::new(), &inner.client)
        }
        SourceAuth::PrivateReading {
            secret,
            public_only,
        } => {
            let (url, headers) = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.reading_request(secret))
                .ok_or(DownloadErrorClass::MissingSource)?;
            let client = if *public_only {
                &inner.public_client
            } else {
                &inner.client
            };

            (url, headers, client)
        }
        _ => (
            Url::parse(&source.url).map_err(|_| DownloadErrorClass::InvalidUrl)?,
            Vec::new(),
            &inner.client,
        ),
    };
    let host = url.host_str().unwrap_or_default().to_owned();
    let part_path = part_temp_path(target);

    for attempt_reset in 0..2 {
        // A bad range response gets one plain GET. Preserve the existing
        // prefix until we have a valid response to replace it.
        let mut offset = if attempt_reset == 0 {
            fs::metadata(&part_path).await.map_or(0, |m| m.len())
        } else {
            0
        };
        let mut headers = request_headers(inner, source, &url)?;

        headers.extend(private_headers.iter().cloned());

        if offset > 0 {
            headers.push(("Range".to_owned(), format!("bytes={offset}-")));
        }

        let mut response = client
            .fetch_stream(FetchRequest {
                url: url.to_string(),
                method: "GET".to_owned(),
                headers,
                redirect: if matches!(
                    source.auth,
                    SourceAuth::Opds { .. } | SourceAuth::PrivateReading { .. }
                ) {
                    akaru_net::RedirectMode::Error
                } else {
                    akaru_net::RedirectMode::Follow
                },
                ..FetchRequest::default()
            })
            .await
            .map_err(|err| DownloadErrorClass::from_fetch_error(&err, &host))?;

        if response.status == 416 {
            if let Some(total) = parse_content_range_total(response.header("content-range"))
                && offset > 0
                && total == offset
                && source
                    .expected_bytes
                    .is_none_or(|expected| expected == total)
            {
                if let Some(checksum) = &source.checksum {
                    verify_checksum(&part_path, checksum).await?;
                }

                fs::rename(&part_path, target)
                    .await
                    .map_err(|err| map_io_error(&err))?;
                on_progress(total, Some(total), 0);

                return Ok(total);
            }

            if offset > 0 {
                continue;
            }
        }

        if !response.is_success() {
            let retry_after_ms = parse_retry_after_ms(response.header("retry-after"));

            return Err(DownloadErrorClass::from_status(response.status, retry_after_ms).into());
        }

        // Other 2xx responses can describe a pending job or carry no media.
        // They must never replace a partial file or count as a download.
        if !matches!(response.status, 200 | 206) {
            return Err(DownloadErrorClass::Transport.into());
        }

        let (total_bytes, range_end) = if response.status == 206 {
            // A partial body is never a full-file replacement. Validate the
            // range before truncating or appending to any on-disk prefix.
            let Some((end, total)) = validated_range(
                response.header("content-range"),
                offset,
                response.content_length,
                source.expected_bytes,
            ) else {
                if offset > 0 {
                    continue;
                }
                return Err(DownloadErrorClass::Transport.into());
            };
            (Some(total), Some(end))
        } else {
            offset = 0;
            if let (Some(expected), Some(actual)) = (source.expected_bytes, response.content_length)
                && expected != actual
            {
                return Err(DownloadErrorClass::Transport.into());
            }
            (source.expected_bytes.or(response.content_length), None)
        };

        if let Some(total) = total_bytes {
            let needed = total.saturating_sub(offset).saturating_add(min_free_bytes);

            if let Ok(available) = inner.disk_probe.available_bytes(root)
                && available < needed
            {
                return Err(WorkerStop::disk_full(total.saturating_sub(offset)));
            }
        }

        // Do not truncate a resumable prefix until a non-empty, in-budget
        // replacement chunk has actually arrived. Includes chunked bodies.
        let mut file = None;
        let mut written = offset;

        on_progress(written, total_bytes, 0);

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| DownloadErrorClass::from_fetch_error(&err, &host))?
        {
            if chunk.is_empty() {
                continue;
            }
            if range_end
                .or(total_bytes)
                .is_some_and(|end| chunk.len() as u64 > end.saturating_sub(written))
            {
                return Err(DownloadErrorClass::Transport.into());
            }
            if let Ok(available) = inner.disk_probe.available_bytes(root)
                && available < (chunk.len() as u64).saturating_add(min_free_bytes)
            {
                let remaining = total_bytes
                    .map(|total| total.saturating_sub(written))
                    .unwrap_or_default()
                    .max(chunk.len() as u64);

                return Err(WorkerStop::disk_full(remaining));
            }

            let output = match &mut file {
                Some(open) => open,
                None => file.insert(
                    OpenOptions::new()
                        .create(true)
                        .write(true)
                        .append(offset > 0)
                        .truncate(offset == 0)
                        .open(&part_path)
                        .await
                        .map_err(|err| map_io_error(&err))?,
                ),
            };

            output
                .write_all(&chunk)
                .await
                .map_err(|err| map_io_error(&err))?;

            let delta = chunk.len() as u64;

            written = written.saturating_add(delta);
            on_progress(written, total_bytes, delta);
        }

        let Some(mut file) = file else {
            return Err(DownloadErrorClass::Transport.into());
        };

        file.flush().await.map_err(|err| map_io_error(&err))?;
        drop(file);

        // A server may return a shorter range than requested. Keep the
        // partial file resumable, but never publish it as a complete copy.
        if total_bytes.is_some_and(|total| written != total) {
            return Err(DownloadErrorClass::Transport.into());
        }

        if let Some(checksum) = &source.checksum
            && let Err(error) = verify_checksum(&part_path, checksum).await
        {
            let _ = fs::remove_file(&part_path).await;

            return Err(error.into());
        }

        fs::rename(&part_path, target)
            .await
            .map_err(|err| map_io_error(&err))?;

        return Ok(written);
    }

    Err(DownloadErrorClass::Transport.into())
}

fn request_headers(
    inner: &EngineInner,
    source: &HttpSource,
    url: &Url,
) -> Result<Vec<(String, String)>, DownloadErrorClass> {
    let mut headers = source.headers.clone();

    match &source.auth {
        SourceAuth::Server(server) => {
            let credentials = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.headers(server, url))
                .ok_or_else(|| DownloadErrorClass::CredentialsUnavailable {
                    server: server.clone(),
                })?;

            headers.extend(credentials);
        }
        SourceAuth::Opds { secret, origin } => {
            if url.origin().ascii_serialization() != *origin {
                return Err(DownloadErrorClass::InvalidUrl);
            }

            let credentials = inner
                .credentials
                .read()
                .as_ref()
                .and_then(|provider| provider.opds_headers(secret))
                .ok_or(DownloadErrorClass::MissingSource)?;

            headers.extend(credentials);
        }
        SourceAuth::Anonymous | SourceAuth::Debrid { .. } | SourceAuth::PrivateReading { .. } => {}
    }

    Ok(headers)
}

async fn download_attachments(
    inner: &EngineInner,
    attachments: &[Attachment],
    root: &Path,
) -> Vec<String> {
    let mut written = Vec::new();

    for attachment in attachments {
        let Ok(target) = resolve_relative(root, &attachment.relative_path) else {
            continue;
        };

        if let Some(parent) = target.parent()
            && fs::create_dir_all(parent).await.is_err()
        {
            continue;
        }

        match &attachment.source {
            AttachmentSource::InlineBytes(bytes) => {
                if fs::write(&target, bytes).await.is_ok() {
                    written.push(attachment.relative_path.clone());
                }
            }
            AttachmentSource::Http(source) => {
                let Some(headers) = Url::parse(&source.url)
                    .ok()
                    .and_then(|url| request_headers(inner, source, &url).ok())
                else {
                    continue;
                };
                let request = FetchRequest {
                    url: source.url.clone(),
                    method: "GET".to_owned(),
                    headers,
                    ..FetchRequest::default()
                };

                if let Ok(response) = inner.client.fetch(request).await
                    && response.is_success()
                    && fs::write(&target, &response.body).await.is_ok()
                {
                    written.push(attachment.relative_path.clone());
                }
            }
        }
    }

    written
}

async fn verify_checksum(path: &Path, checksum: &Checksum) -> Result<(), DownloadErrorClass> {
    let path = path.to_path_buf();
    let checksum = checksum.clone();

    tokio::task::spawn_blocking(move || {
        use std::io::Read;

        let mut file = std::fs::File::open(&path).map_err(|err| map_io_error(&err))?;
        let mut buf = [0_u8; 64 * 1024];

        match checksum {
            Checksum::Sha256(expected) => {
                let mut hasher = Sha256::new();

                loop {
                    let count = file.read(&mut buf).map_err(|err| map_io_error(&err))?;

                    if count == 0 {
                        break;
                    }

                    hasher.update(&buf[..count]);
                }

                let actual = hex_encode(&hasher.finalize());

                if !actual.eq_ignore_ascii_case(&expected) {
                    return Err(DownloadErrorClass::ChecksumMismatch);
                }
            }
            Checksum::Md5(expected) => {
                let mut hasher = Md5::new();

                loop {
                    let count = file.read(&mut buf).map_err(|err| map_io_error(&err))?;

                    if count == 0 {
                        break;
                    }

                    hasher.update(&buf[..count]);
                }

                let actual = hex_encode(&hasher.finalize());

                if !actual.eq_ignore_ascii_case(&expected) {
                    return Err(DownloadErrorClass::ChecksumMismatch);
                }
            }
        }

        Ok(())
    })
    .await
    .map_err(|_| DownloadErrorClass::Transport)?
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);

    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }

    out
}

// Returns the exclusive range end and the full representation length.
fn validated_range(
    header: Option<&str>,
    offset: u64,
    content_length: Option<u64>,
    expected: Option<u64>,
) -> Option<(u64, u64)> {
    let value = header?.trim().strip_prefix("bytes ")?;
    let (range, total) = value.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?.checked_add(1)?;
    let total = if total.trim() == "*" {
        expected?
    } else {
        total.trim().parse::<u64>().ok()?
    };
    (start == offset
        && end > start
        && end <= total
        && expected.is_none_or(|size| size == total)
        && content_length.is_none_or(|size| size == end - start))
    .then_some((end, total))
}

fn parse_content_range_total(header: Option<&str>) -> Option<u64> {
    header?.trim().strip_prefix("bytes */")?.trim().parse().ok()
}

fn adjust_hls_extension(relative_path: &str, ext: &str) -> String {
    match relative_path.rsplit_once('.') {
        Some((stem, current)) if current.eq_ignore_ascii_case("m3u8") => {
            format!("{stem}.{ext}")
        }
        Some((stem, _)) => format!("{stem}.{ext}"),
        None => format!("{relative_path}.{ext}"),
    }
}

fn find_existing_job(
    table: &akaru_store::WriteTable<'_, &str, DownloadJob>,
    request: &EnqueueRequest,
) -> Result<Option<DownloadJob>, akaru_store::StoreError> {
    if let Some(exact) = table.get(request.global_key.as_str())? {
        return Ok(Some(exact));
    }

    let Some(title) = &request.canonical_title else {
        return Ok(None);
    };
    let reading = |metadata: &DownloadItemMetadata| {
        matches!(
            metadata.media_kind,
            DownloadMediaKind::MangaChapter | DownloadMediaKind::Book
        )
    };

    if reading(&request.metadata) {
        return Ok(None);
    }

    for row in table.range(..)? {
        let (_, job) = row?;

        if !reading(&job.metadata)
            && job.canonical_title.as_ref() == Some(title)
            && job.canonical_episode == request.canonical_episode
        {
            return Ok(Some(job));
        }
    }

    Ok(None)
}

fn load_all_jobs(store: &Store) -> Result<Vec<DownloadJob>, DownloadEngineError> {
    let read = store.read()?;
    let Some(table) = read.open_if_exists(&JOBS)? else {
        return Ok(Vec::new());
    };

    Ok(table
        .range(..)?
        .map(|row| row.map(|(_, job)| job))
        .collect::<Result<Vec<_>, _>>()?)
}

// Scheduling decisions use a snapshot. Do not overwrite a later pause,
// cancellation, or replacement while the scheduler was checking capacity.
fn schedule_transition(
    store: &Store,
    snapshot: &DownloadJob,
    state: DownloadState,
    now: Timestamp,
) -> Result<Option<DownloadJob>, DownloadEngineError> {
    let write = store.write()?;
    let mut table = write.open(&JOBS)?;
    let key = snapshot.global_key.as_str();

    let Some(mut job) = table.get(key)? else {
        return Ok(None);
    };

    if job.state != snapshot.state || job.created_at != snapshot.created_at {
        return Ok(None);
    }
    job.state = state;
    job.updated_at = now;
    table.insert(key, &job)?;
    drop(table);
    write.commit()?;

    Ok(Some(job))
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

fn transition_queued_to_offline(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Queued
                | DownloadState::Running
                | DownloadState::Waiting {
                    reason: WaitReason::ServerLimit { .. }
                        | WaitReason::HostLimit { .. }
                        | WaitReason::GlobalLimit
                }
        ) {
            job.state = DownloadState::Waiting {
                reason: WaitReason::Offline,
            };
            job.progress.speed_bytes_per_sec = 0;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

fn transition_offline_to_queued(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Waiting {
                reason: WaitReason::Offline
            }
        ) {
            job.state = DownloadState::Queued;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

fn transition_disk_full_to_queued(inner: &EngineInner) -> Result<(), DownloadEngineError> {
    let write = inner.store.write()?;
    let mut table = write.open(&JOBS)?;
    let mut changed = Vec::new();

    for row in table.range(..)? {
        let (_, mut job) = row?;

        if matches!(
            job.state,
            DownloadState::Waiting {
                reason: WaitReason::DiskFull { .. }
            }
        ) {
            job.state = DownloadState::Queued;
            job.updated_at = now_timestamp();
            changed.push(job);
        }
    }

    for job in &changed {
        table.insert(job.global_key.as_str(), job)?;
    }

    drop(table);
    write.commit()?;

    for job in changed {
        let _ = inner.events.send(DownloadEvent::Updated(Box::new(job)));
    }

    Ok(())
}

fn maybe_emit_progress(inner: &EngineInner, job: &DownloadJob, last_emit: &mut Instant) {
    if last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
        *last_emit = Instant::now();

        let _ = update_job(&inner.store, &job.global_key, |entry| {
            entry.progress = job.progress.clone();
            entry.updated_at = now_timestamp();
        });
        let _ = inner
            .events
            .send(DownloadEvent::Updated(Box::new(job.clone())));
    }
}

fn resolve_local_copy(root: &Path, job: &DownloadJob) -> Option<LocalCopy> {
    let primary_rel = job.resolved_primary_path.as_deref()?;
    let primary_path = resolve_relative(root, primary_rel).ok()?;

    if !primary_path.exists() {
        return None;
    }

    let mut part_paths = Vec::new();

    for rel in &job.resolved_part_paths {
        if let Ok(path) = resolve_relative(root, rel)
            && path.exists()
        {
            part_paths.push(path);
        }
    }

    let mut attachments = Vec::new();

    for (idx, rel) in job.resolved_attachment_paths.iter().enumerate() {
        if let Ok(path) = resolve_relative(root, rel)
            && path.exists()
        {
            let kind = job
                .attachments
                .get(idx)
                .map_or(AttachmentKind::Thumb, |att| att.kind.clone());

            attachments.push(LocalAttachment { kind, path });
        }
    }

    Some(LocalCopy {
        global_key: job.global_key.clone(),
        canonical_title: job.canonical_title.clone(),
        canonical_episode: job.canonical_episode.clone(),
        primary_path,
        part_paths,
        attachments,
        metadata: job.metadata.clone(),
        total_bytes: job
            .progress
            .total_bytes
            .unwrap_or(job.progress.downloaded_bytes),
        completed_at: job.completed_at,
    })
}

fn clean_reading_requests(inner: &EngineInner, job: &DownloadJob) {
    if let Payload::FileSet(set) = &job.payload
        && let Some(provider) = inner.credentials.read().as_ref()
    {
        for entry in &set.files {
            if let SourceAuth::PrivateReading { secret, .. } = &entry.source.auth {
                provider.remove_reading_request(secret);
            }
        }
    }
}

fn delete_job_files(root: &Path, job: &DownloadJob) {
    let mut paths_to_delete: HashSet<String> = HashSet::new();

    if let Some(primary) = &job.resolved_primary_path {
        paths_to_delete.insert(primary.clone());
    }

    for rel in &job.resolved_part_paths {
        paths_to_delete.insert(rel.clone());
    }

    for rel in &job.resolved_attachment_paths {
        paths_to_delete.insert(rel.clone());
    }

    match &job.payload {
        Payload::HttpFile(http) => {
            for part in http.parts() {
                paths_to_delete.insert(part.relative_path.clone());
            }
        }
        Payload::InlineFile { relative_path, .. } => {
            paths_to_delete.insert(relative_path.clone());
        }
        Payload::HlsVod(hls) => {
            paths_to_delete.insert(hls.relative_path.clone());
        }
        Payload::TorrentFile(torrent) => {
            paths_to_delete.insert(torrent.relative_path.clone());

            if let Ok(path) = resolve_relative(root, &format!("{}.torrent", torrent.relative_path))
            {
                let _ = std::fs::remove_dir_all(path);
            }
        }
        Payload::FileSet(set) => {
            let dir_rel = set.directory.trim_end_matches('/');

            for entry in &set.files {
                let rel = if dir_rel.is_empty() {
                    entry.relative_path.clone()
                } else {
                    format!("{dir_rel}/{}", entry.relative_path.trim_start_matches('/'))
                };

                paths_to_delete.insert(rel);
            }
        }
    }

    for attachment in &job.attachments {
        paths_to_delete.insert(attachment.relative_path.clone());
    }

    for rel in paths_to_delete {
        if let Ok(path) = resolve_relative(root, &rel) {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(part_temp_path(&path));
            let _ = std::fs::remove_file(hls_state_path(&path));

            prune_empty_parents(&path, root);
        }
    }

    if let Payload::FileSet(set) = &job.payload
        && let Ok(dir) = resolve_relative(root, set.directory.trim_end_matches('/'))
    {
        let _ = std::fs::remove_dir(&dir);

        prune_empty_parents(&dir, root);
    }
}

fn primary_host(payload: &Payload) -> String {
    let url = match payload {
        Payload::HttpFile(http) => Some(http.primary.source.url.as_str()),
        Payload::HlsVod(hls) => Some(hls.playlist_url.as_str()),
        Payload::FileSet(set) => set.files.first().map(|entry| entry.source.url.as_str()),
        Payload::TorrentFile(_) | Payload::InlineFile { .. } => None,
    };

    url.and_then(|value| Url::parse(value).ok())
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
        .unwrap_or_default()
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

fn map_io_error(error: &std::io::Error) -> DownloadErrorClass {
    let kind = IoErrorKind::from_io(error);

    if kind == IoErrorKind::StorageFull {
        DownloadErrorClass::DiskFull
    } else {
        DownloadErrorClass::Io { kind }
    }
}

fn now_timestamp() -> Timestamp {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    Timestamp::from_unix_millis(millis)
}

struct SpeedMeter {
    window_start: Instant,
    window_bytes: u64,
    last_rate: u64,
}

impl SpeedMeter {
    fn new() -> Self {
        Self {
            window_start: Instant::now(),
            window_bytes: 0,
            last_rate: 0,
        }
    }

    fn record(&mut self, delta: u64) -> u64 {
        self.window_bytes = self.window_bytes.saturating_add(delta);

        let elapsed = self.window_start.elapsed();

        if elapsed >= Duration::from_millis(500) {
            let secs = elapsed.as_secs_f64();

            if secs > 0.0 {
                self.last_rate = (self.window_bytes as f64 / secs) as u64;
            }

            self.window_start = Instant::now();
            self.window_bytes = 0;
        }

        self.last_rate
    }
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
