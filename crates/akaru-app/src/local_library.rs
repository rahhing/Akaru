use std::{
    collections::{BTreeMap, BTreeSet},
    iter,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_core::{ProfileSession, ScopeClosed, ViewScope, present_path, remembered_path};
use akaru_ids::Index;
use akaru_library::{
    Assignment, Candidate, CandidateIndex, EpisodeMetadata, EpisodeNumbering, FileState,
    FileStateKind, InboxItem, Library, LibraryError, LibraryEvent, LibraryRoot, LibraryRootId,
    LocalFile, ReviewAction, RootWatch, ScanMode, ScanReport, WatchSettings,
};
use akaru_metadata::{
    AnimeMetadata, AnimeQuery, LoadPolicy, MetadataError, MetadataPipeline, MetadataResult,
};
use akaru_store::{Record, Store, StoreError, TableSpec};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::{sync::mpsc::unbounded_channel, task::JoinError, time::sleep};
use uuid::Uuid;

use crate::{App, EpisodeRef, LocalFileId, Timestamp, TitleKey, View};

mod health;
pub use health::LibraryIssue;

#[cfg(test)]
mod tests;

const PROFILES: TableSpec<&str, LibraryProfileRecord> = TableSpec::new("app_local_library");
const HISTORY_LIMIT: usize = 100;
const EVENT_BATCH: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum LocalLibraryError {
    #[error("choose a profile first")]
    ProfileRequired,
    #[error(transparent)]
    Closed(#[from] ScopeClosed),
    #[error(transparent)]
    Worker(#[from] JoinError),
    #[error(transparent)]
    Storage(#[from] StoreError),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    #[error("couldn’t scan this folder. Check that its drive is connected")]
    Scan {
        root: LibraryRootId,
        #[source]
        error: Arc<LibraryError>,
    },
    #[error("this folder is no longer in your library")]
    UnknownRoot(LibraryRootId),
    #[error("this file is no longer in your library")]
    UnknownFile(LocalFileId),
    #[error("the file is no longer there. Check that its drive is connected")]
    UnavailableFile(LocalFileId),
}

#[derive(Clone, Debug)]
pub enum ScanProgress {
    Scanning {
        root: LibraryRootId,
        started: Timestamp,
    },
    Finished(ScanSummary),
    Failed {
        root: LibraryRootId,
        at: Timestamp,
        error: Arc<LibraryError>,
    },
}

impl ScanProgress {
    fn root(&self) -> &LibraryRootId {
        match self {
            Self::Scanning { root, .. } | Self::Failed { root, .. } => root,
            Self::Finished(summary) => &summary.root,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScanSummary {
    pub root: LibraryRootId,
    pub finished: Timestamp,
    pub elapsed_ms: u64,
    pub discovered: usize,
    pub evaluated: usize,
    pub unchanged: usize,
    pub updated: usize,
    pub newly_missing: usize,
    pub offline: bool,
}

impl ScanSummary {
    fn new(root: LibraryRootId, elapsed: Duration, report: ScanReport) -> Self {
        Self {
            root,
            finished: Timestamp::now(),
            elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
            discovered: report.discovered,
            evaluated: report.evaluated,
            unchanged: report.unchanged,
            updated: report.updated,
            newly_missing: report.newly_missing,
            offline: report.offline,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InboxGroup {
    pub folder: PathBuf,
    pub items: Vec<InboxItem>,
}

#[derive(Clone, Debug, Default)]
pub struct MatchInboxSnapshot {
    pub issues: Vec<LibraryIssue>,
    pub to_review: Vec<InboxGroup>,
    pub scans: Vec<ScanSummary>,
    pub ignored: Vec<InboxGroup>,
    pub hidden: Vec<InboxGroup>,
}

#[derive(Clone, Debug)]
pub enum MatchDecision {
    Accept(TitleKey),
    Fix {
        title: TitleKey,
        episodes: Option<akaru_library::EpisodeSpan>,
    },
    Ignore,
    Hide,
    Unhide,
    Reopen,
    Lock,
}

#[derive(Clone, Deserialize, Serialize)]
struct RootRecord {
    id: String,
    path: Vec<u8>,
    enabled: bool,
}

impl RootRecord {
    fn path(&self) -> PathBuf {
        present_path(&decode_path(&self.path))
    }

    fn root(&self) -> LibraryRoot {
        LibraryRoot::new(LibraryRootId::new(&self.id), self.path())
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct LibraryProfileRecord {
    roots: Vec<RootRecord>,
    hidden: BTreeSet<LocalFileId>,
    scans: Vec<ScanSummary>,
    pins: BTreeMap<TitleKey, crate::SourcePin>,
}

impl Record for LibraryProfileRecord {}

struct Numbering(Arc<MetadataPipeline>);

impl EpisodeMetadata for Numbering {
    fn numbering(&self, title: &TitleKey) -> Option<EpisodeNumbering> {
        let TitleKey::AniList(id) = title else {
            return None;
        };
        let snapshot = self.0.snapshot(*id).ok()??.metadata;
        let mut sequels = snapshot
            .relations
            .iter()
            .filter(|relation| relation.kind.eq_ignore_ascii_case("sequel"));

        let sequel = sequels.next().filter(|_| sequels.next().is_none());

        Some(EpisodeNumbering {
            episode_count: (snapshot.episode_count > 0).then_some(snapshot.episode_count),
            absolute_offset: Some(snapshot.offset),
            sequel: sequel.map(|relation| TitleKey::AniList(relation.id)),
        })
    }
}

pub(crate) struct LocalLibrary {
    store: Arc<Store>,
    library: Arc<Library>,
    pub(crate) metadata: Arc<MetadataPipeline>,
    pub(crate) mappings: Option<Arc<Index>>,
    pub(crate) candidates: RwLock<BTreeMap<TitleKey, Candidate>>,
    current: Mutex<Option<Arc<LocalProfile>>>,
}

pub(crate) struct LocalProfile {
    profile: Arc<ProfileSession>,
    scope: ViewScope,
    store: Arc<Store>,
    library: Arc<Library>,
    operations: Mutex<()>,
    watchers: Mutex<BTreeMap<LibraryRootId, RootWatch>>,
    events: View<LibraryEvent>,
    progress: View<ScanProgress>,
    pub(crate) server_titles: RwLock<BTreeMap<TitleKey, crate::ServerTitleView>>,
}

impl LocalLibrary {
    pub(crate) fn downloaded_file(
        &self,
        path: &std::path::Path,
        title: TitleKey,
        episode: akaru_types::EpisodeRef,
    ) -> Result<(), crate::autodl::AutoDownloadError> {
        let fingerprint = akaru_library::FileFingerprint::read(path)
            .map_err(crate::autodl::AutoDownloadError::Fingerprint)?;

        self.library.record_download_hint(
            fingerprint,
            title,
            akaru_library::EpisodeSpan::single(episode),
        )?;

        Ok(())
    }

    pub(crate) fn new(
        store: Arc<Store>,
        metadata: MetadataPipeline,
        mappings: Option<Arc<Index>>,
        candidates: Vec<Candidate>,
    ) -> Self {
        let metadata = Arc::new(metadata);
        let library = Library::new(
            store.clone(),
            CandidateIndex::from_source(&candidates),
            Numbering(metadata.clone()),
        );
        let library = match &mappings {
            Some(index) => library.with_id_mappings(index.clone()),
            None => library,
        };

        Self {
            store,
            library: Arc::new(library),
            metadata,
            mappings,
            candidates: RwLock::new(
                candidates
                    .into_iter()
                    .map(|candidate| (candidate.key.clone(), candidate))
                    .collect(),
            ),
            current: Mutex::new(None),
        }
    }

    pub(crate) fn activate(&self, profile: Arc<ProfileSession>) -> Arc<LocalProfile> {
        let mut current = self.current.lock();

        if let Some(active) = &*current
            && Arc::ptr_eq(&active.profile, &profile)
        {
            return active.clone();
        }

        let scope = profile.view_scope();
        let events = View::new(scope.child(), []);
        let progress = View::new(scope.child(), []);
        let (sender, mut receiver) = unbounded_channel();

        self.library.listen(move |event| sender.send(event).is_ok());

        let active = Arc::new(LocalProfile {
            profile,
            scope,
            store: self.store.clone(),
            library: self.library.clone(),
            operations: Mutex::new(()),
            watchers: Mutex::new(BTreeMap::new()),
            events,
            progress,
            server_titles: RwLock::new(BTreeMap::new()),
        });
        let previous = current.replace(active.clone());

        drop(current);
        if let Some(previous) = previous {
            previous.stop();
        }

        let relay = Arc::downgrade(&active);
        let _task = active.scope.spawn(async move {
            while let Some(first) = receiver.recv().await {
                sleep(EVENT_BATCH).await;

                let Some(active) = relay.upgrade() else { break };
                let rest = iter::from_fn(|| receiver.try_recv().ok());

                active.relay_events(iter::once(first).chain(rest));
            }
        });
        let restore = active.clone();
        let _restore = active.scope.spawn_blocking(move || {
            let _guard = restore.operations.lock();

            if let Ok(roots) = restore.roots() {
                for root in roots {
                    let _ = restore.scan_and_watch(&root);
                }
            }
        });

        active
    }

    pub(crate) fn stop(&self) {
        if let Some(active) = self.current.lock().take() {
            active.stop();
        }
    }
}

impl LocalProfile {
    fn stop(&self) {
        let _guard = self.operations.lock();

        self.watchers.lock().clear();
    }

    pub(crate) fn rest(&self) {
        for watch in self.watchers.lock().values() {
            watch.rest();
        }
    }

    pub(crate) fn look_again(&self) {
        for watch in self.watchers.lock().values() {
            watch.refresh();
        }
    }

    fn read(&self) -> Result<LibraryProfileRecord, StoreError> {
        Ok(self
            .store
            .load(&PROFILES, self.profile.profile().id.as_str())?
            .unwrap_or_default())
    }

    fn write(&self, record: &LibraryProfileRecord) -> Result<(), StoreError> {
        self.store
            .save(&PROFILES, self.profile.profile().id.as_str(), record)
    }

    fn roots(&self) -> Result<Vec<LibraryRoot>, LocalLibraryError> {
        Ok(self
            .read()?
            .roots
            .iter()
            .filter(|root| root.enabled)
            .map(RootRecord::root)
            .collect())
    }

    fn root(&self, id: &LibraryRootId) -> Result<LibraryRoot, LocalLibraryError> {
        self.roots()?
            .into_iter()
            .find(|root| &root.id == id)
            .ok_or_else(|| LocalLibraryError::UnknownRoot(id.clone()))
    }

    fn add(&self, directory: PathBuf) -> Result<(LibraryRoot, ScanSummary), LocalLibraryError> {
        if !directory.is_absolute() {
            return Err(LibraryError::RelativeRoot(directory).into());
        }

        let mut record = self.read()?;

        let root = match record.roots.iter_mut().find(|row| row.path() == directory) {
            Some(root) => {
                root.enabled = true;
                root.root()
            }
            None => {
                let id = Uuid::new_v4().to_string();

                record.roots.push(RootRecord {
                    id: id.clone(),
                    path: encode_path(remembered_path(&directory)),
                    enabled: true,
                });
                LibraryRoot::new(LibraryRootId::new(id), directory)
            }
        };

        self.write(&record)?;

        let summary = self.scan_and_watch(&root)?;

        Ok((root, summary))
    }

    fn remove(&self, id: LibraryRootId) -> Result<(), LocalLibraryError> {
        let mut record = self.read()?;

        let root = record
            .roots
            .iter_mut()
            .find(|root| root.enabled && root.id == id.as_str())
            .ok_or_else(|| LocalLibraryError::UnknownRoot(id.clone()))?;

        root.enabled = false;
        self.write(&record)?;
        self.watchers.lock().remove(&id);

        let mut values = self.progress.state().values.lock();

        if let Some(index) = values.iter().position(|status| status.root() == &id) {
            values.remove(index);
        }

        Ok(())
    }

    fn scan_and_watch(&self, root: &LibraryRoot) -> Result<ScanSummary, LocalLibraryError> {
        let scan = self.scan(root, ScanMode::Incremental);
        let mut watchers = self.watchers.lock();

        if !watchers.contains_key(&root.id) {
            let watch = self.library.watch(root.clone(), WatchSettings::default())?;

            watchers.insert(root.id.clone(), watch);
        }

        scan
    }

    fn scan(&self, root: &LibraryRoot, mode: ScanMode) -> Result<ScanSummary, LocalLibraryError> {
        let start = Instant::now();

        self.publish_progress(ScanProgress::Scanning {
            root: root.id.clone(),
            started: Timestamp::now(),
        });

        let report = self.library.scan(root, mode).map_err(|error| {
            let error = Arc::new(error);

            self.publish_progress(ScanProgress::Failed {
                root: root.id.clone(),
                at: Timestamp::now(),
                error: error.clone(),
            });

            LocalLibraryError::Scan {
                root: root.id.clone(),
                error,
            }
        })?;
        let summary = ScanSummary::new(root.id.clone(), start.elapsed(), report);
        let mut record = self.read()?;

        record.scans.insert(0, summary.clone());
        record.scans.truncate(HISTORY_LIMIT);
        self.write(&record)?;
        self.publish_progress(ScanProgress::Finished(summary.clone()));

        Ok(summary)
    }

    fn publish_progress(&self, progress: ScanProgress) {
        let mut values = self.progress.state().values.lock();

        let existing = values
            .iter()
            .position(|status| status.root() == progress.root());

        match existing {
            Some(index) => {
                values.set(index, progress);
            }
            None => values.push_back(progress),
        }
    }

    fn relay_events(&self, events: impl Iterator<Item = LibraryEvent>) {
        let Ok(roots) = self.roots() else { return };
        let mut values = self.events.state().values.lock();

        for event in events {
            let root = match &event {
                LibraryEvent::FilesChanged { root, .. }
                | LibraryEvent::WatchModeChanged { root, .. }
                | LibraryEvent::ScanFailed { root, .. } => root,
                LibraryEvent::RulesChanged => continue,
            };

            if roots.iter().any(|enabled| &enabled.id == root) {
                if values.len() == HISTORY_LIMIT {
                    values.pop_front();
                }

                values.push_back(event);
            }
        }
    }

    fn file(&self, id: &LocalFileId) -> Result<(LocalFile, LibraryRoot), LocalLibraryError> {
        let file = self
            .library
            .file(id)?
            .ok_or_else(|| LocalLibraryError::UnknownFile(id.clone()))?;
        let root = self.root(&file.root).map_err(|error| match error {
            LocalLibraryError::UnknownRoot(_) => LocalLibraryError::UnknownFile(id.clone()),
            other => other,
        })?;

        Ok((file, root))
    }

    pub(crate) fn file_path(
        &self,
        id: &LocalFileId,
    ) -> Result<(LocalFile, PathBuf), LocalLibraryError> {
        let (file, root) = self.file(id)?;

        if !matches!(file.state, FileState::Active | FileState::Locked)
            || self.read()?.hidden.contains(id)
        {
            return Err(LocalLibraryError::UnavailableFile(id.clone()));
        }

        let path = root.directory.join(file.path.as_path());

        Ok((file, path))
    }

    pub(crate) fn matched_title_at(
        &self,
        path: &Path,
    ) -> Result<Option<(TitleKey, bool)>, LocalLibraryError> {
        let record = self.read()?;

        for root in record
            .roots
            .iter()
            .filter(|root| root.enabled)
            .map(|row| row.root())
        {
            let directory = root.directory.canonicalize().unwrap_or(root.directory);
            let Ok(relative) = path.strip_prefix(directory) else {
                continue;
            };

            for file in self.library.files_for_root(&root.id)? {
                if file.path.as_path() == relative
                    && matches!(file.state, FileState::Active | FileState::Locked)
                    && !record.hidden.contains(&file.id)
                    && let Assignment::Matched {
                        title, episodes, ..
                    } = file.assignment
                {
                    return Ok(Some((title, episodes.as_slice() == [EpisodeRef::Movie])));
                }
            }
        }

        Ok(None)
    }

    pub(crate) fn visible_files(
        &self,
        title: Option<&TitleKey>,
    ) -> Result<Vec<LocalFile>, LocalLibraryError> {
        let record = self.read()?;
        let roots: BTreeSet<_> = record
            .roots
            .iter()
            .filter(|root| root.enabled)
            .map(|root| root.id.as_str())
            .collect();
        let files = match title {
            Some(title) => self.library.files_for_title(title)?,
            None => {
                let mut files = self.library.files_in_state(FileStateKind::Active)?;

                files.extend(self.library.files_in_state(FileStateKind::Locked)?);
                files
            }
        };

        Ok(files
            .into_iter()
            .filter(|file| {
                roots.contains(file.root.as_str())
                    && !record.hidden.contains(&file.id)
                    && matches!(file.state, FileState::Active | FileState::Locked)
                    && matches!(file.assignment, Assignment::Matched { .. })
            })
            .collect())
    }

    fn inbox(&self) -> Result<MatchInboxSnapshot, LocalLibraryError> {
        let record = self.read()?;
        let mut inventory = health::Inventory::default();
        let mut listed = BTreeSet::new();
        let mut review = BTreeMap::new();
        let mut hidden = BTreeMap::new();
        let mut ignored = BTreeMap::new();

        for row in record.roots.iter().filter(|row| row.enabled) {
            let root = row.root();
            let groups = self.library.inbox(&root.id)?;

            for (folder, items) in groups {
                let folder = root.directory.join(folder);

                for item in items {
                    if record.hidden.contains(&item.file.id) {
                        listed.insert(item.file.id.clone());
                        insert_item(&mut hidden, folder.clone(), item);
                    } else {
                        insert_item(&mut review, folder.clone(), item);
                    }
                }
            }

            for file in self.library.files_for_root(&root.id)? {
                if !record.hidden.contains(&file.id) {
                    inventory.observe(&file, &root.directory);
                }

                let target = if record.hidden.contains(&file.id) {
                    &mut hidden
                } else if file.state == FileState::Ignored {
                    &mut ignored
                } else {
                    continue;
                };

                if !listed.insert(file.id.clone()) {
                    continue;
                }

                let mut folder = root.directory.join(file.path.as_path());

                folder.pop();
                insert_item(
                    target,
                    folder,
                    InboxItem {
                        file,
                        candidates: Vec::new(),
                    },
                );
            }
        }

        Ok(MatchInboxSnapshot {
            issues: inventory.issues(),
            to_review: group_items(review),
            scans: record.scans,
            ignored: group_items(ignored),
            hidden: group_items(hidden),
        })
    }

    fn review(
        &self,
        id: LocalFileId,
        decision: MatchDecision,
    ) -> Result<LocalFile, LocalLibraryError> {
        let (file, root) = self.file(&id)?;

        let action = match decision {
            MatchDecision::Accept(title) => ReviewAction::Accept { title },
            MatchDecision::Fix { title, episodes } => ReviewAction::Choose { title, episodes },
            MatchDecision::Ignore => ReviewAction::Ignore,
            MatchDecision::Lock => ReviewAction::Lock,
            MatchDecision::Reopen => ReviewAction::Reopen,
            MatchDecision::Hide | MatchDecision::Unhide => {
                let mut record = self.read()?;

                if matches!(decision, MatchDecision::Hide) {
                    record.hidden.insert(id.clone());
                } else {
                    record.hidden.remove(&id);
                }

                self.write(&record)?;
                self.events
                    .state()
                    .values
                    .lock()
                    .push_back(LibraryEvent::FilesChanged {
                        root: root.id,
                        files: Arc::from([id]),
                    });

                return Ok(file);
            }
        };

        Ok(self.library.review(&id, action)?)
    }

    pub(crate) fn pin(
        &self,
        title: &TitleKey,
    ) -> Result<Option<crate::SourcePin>, LocalLibraryError> {
        Ok(self.read()?.pins.remove(title))
    }

    pub(crate) async fn run<T: Send + 'static>(
        self: &Arc<Self>,
        job: impl FnOnce(&Self) -> Result<T, LocalLibraryError> + Send + 'static,
    ) -> Result<T, LocalLibraryError> {
        let owner = self.clone();

        self.scope
            .spawn_blocking(move || {
                let _guard = owner.operations.lock();

                if owner.profile.cancellation().is_cancelled() {
                    return Err(ScopeClosed.into());
                }

                job(&owner)
            })?
            .await?
    }

    pub(crate) fn write_pin(
        &self,
        title: TitleKey,
        pin: Option<crate::SourcePin>,
    ) -> Result<(), LocalLibraryError> {
        let mut record = self.read()?;

        match pin {
            Some(pin) => {
                record.pins.insert(title, pin);
            }
            None => {
                record.pins.remove(&title);
            }
        }

        Ok(self.write(&record)?)
    }
}

#[cfg(unix)]
fn encode_path(path: PathBuf) -> Vec<u8> {
    use std::os::unix::ffi::OsStringExt;

    path.into_os_string().into_vec()
}

#[cfg(unix)]
fn decode_path(bytes: &[u8]) -> PathBuf {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    OsString::from_vec(bytes.to_vec()).into()
}

#[cfg(windows)]
fn encode_path(path: PathBuf) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;

    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(windows)]
fn decode_path(bytes: &[u8]) -> PathBuf {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};

    let (pairs, _) = bytes.as_chunks::<2>();
    let wide: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();

    OsString::from_wide(&wide).into()
}

fn insert_item(groups: &mut BTreeMap<PathBuf, Vec<InboxItem>>, folder: PathBuf, item: InboxItem) {
    groups.entry(folder).or_default().push(item);
}

fn group_items(groups: BTreeMap<PathBuf, Vec<InboxItem>>) -> Vec<InboxGroup> {
    groups
        .into_iter()
        .map(|(folder, items)| InboxGroup { folder, items })
        .collect()
}

impl App {
    pub(crate) fn local_profile(&self) -> Result<Arc<LocalProfile>, LocalLibraryError> {
        let profile = self
            .scope
            .current_profile()
            .ok_or(LocalLibraryError::ProfileRequired)?;

        Ok(self.local.activate(profile))
    }

    pub fn library_roots(&self) -> Result<Vec<LibraryRoot>, LocalLibraryError> {
        self.local_profile()?.roots()
    }

    pub async fn add_library_root(
        &self,
        directory: PathBuf,
    ) -> Result<(LibraryRoot, ScanSummary), LocalLibraryError> {
        let added = self
            .local_profile()?
            .run(move |profile| profile.add(directory))
            .await?;

        self.auto_download_inputs_changed();

        Ok(added)
    }

    pub async fn remove_library_root(&self, root: LibraryRootId) -> Result<(), LocalLibraryError> {
        self.local_profile()?
            .run(move |profile| profile.remove(root))
            .await?;
        self.auto_download_inputs_changed();

        Ok(())
    }

    pub async fn scan_library_root(
        &self,
        root: LibraryRootId,
        mode: ScanMode,
    ) -> Result<ScanSummary, LocalLibraryError> {
        self.local_profile()?
            .run(move |profile| profile.scan(&profile.root(&root)?, mode))
            .await
    }

    pub fn library_events(&self) -> Result<View<LibraryEvent>, LocalLibraryError> {
        Ok(self.local_profile()?.events.clone())
    }

    pub fn library_scan_progress(&self) -> Result<View<ScanProgress>, LocalLibraryError> {
        Ok(self.local_profile()?.progress.clone())
    }

    pub async fn match_inbox(&self) -> Result<MatchInboxSnapshot, LocalLibraryError> {
        self.local_profile()?.run(LocalProfile::inbox).await
    }

    pub async fn review_match(
        &self,
        id: LocalFileId,
        decision: MatchDecision,
    ) -> Result<LocalFile, LocalLibraryError> {
        self.local_profile()?
            .run(move |profile| profile.review(id, decision))
            .await
    }

    pub fn replace_library_candidates(&self, candidates: Vec<Candidate>) {
        self.local
            .library
            .replace_candidates(CandidateIndex::from_source(&candidates));

        *self.local.candidates.write() = candidates
            .into_iter()
            .map(|candidate| (candidate.key.clone(), candidate))
            .collect();
    }

    pub async fn hydrate_anime(
        &self,
        query: &AnimeQuery,
        policy: LoadPolicy,
    ) -> Result<MetadataResult, MetadataError> {
        self.local.metadata.load(query, policy).await
    }

    pub(crate) fn cached_anime(&self, key: &TitleKey) -> Option<AnimeMetadata> {
        let TitleKey::AniList(id) = key else {
            return None;
        };

        let cached = if self.is_offline_mode() {
            self.local.metadata.snapshot(*id)
        } else {
            self.local.metadata.latest(*id)
        };
        cached.ok()?.map(|record| record.metadata)
    }

    pub(crate) fn file_belongs_to_episode(
        file: &LocalFile,
        key: &TitleKey,
        episode: &EpisodeRef,
    ) -> bool {
        matches!(&file.assignment, Assignment::Matched { title, episodes, .. } if title == key && episodes.as_slice().contains(episode))
    }
}

impl LocalProfile {
    pub(crate) fn link_library(
        &self,
        root: &LibraryRootId,
        start: u32,
    ) -> Result<akaru_link::LibraryPage, LocalLibraryError> {
        if self.profile.cancellation().is_cancelled() {
            return Ok(akaru_link::LibraryPage::default());
        }

        let root = match self.root(root) {
            Ok(root) => root,
            Err(LocalLibraryError::UnknownRoot(_)) => return Ok(akaru_link::LibraryPage::default()),
            Err(error) => return Err(error),
        };
        let name = root
            .directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Local library".to_owned());
        let mut files = self.library.files_for_root(&root.id)?;

        files.sort_by(|first, second| first.path.as_path().cmp(second.path.as_path()));

        let mut files = files
            .into_iter()
            .filter(|file| matches!(file.state, FileState::Active | FileState::Locked))
            .skip(start as usize)
            .filter_map(|file| {
                Some(akaru_link::SharedFile {
                    id: file.id.as_str().to_owned(),
                    name: file
                        .path
                        .as_path()
                        .file_name()?
                        .to_string_lossy()
                        .into_owned(),
                    size: file.fingerprint.size,
                })
            });

        let page: Vec<_> = files.by_ref().take(akaru_link::LIBRARY_PAGE_SIZE).collect();
        let next = files
            .next()
            .and_then(|_| start.checked_add(page.len() as u32));

        Ok(akaru_link::LibraryPage {
            name: Some(name),
            files: page,
            next,
        })
    }

    pub(crate) fn link_path(
        &self,
        root: &LibraryRootId,
        id: &str,
    ) -> Result<Option<(LibraryRoot, LocalFile)>, LocalLibraryError> {
        if self.profile.cancellation().is_cancelled() {
            return Ok(None);
        }

        let root = match self.root(root) {
            Ok(root) => root,
            Err(LocalLibraryError::UnknownRoot(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let file = self.library.file(&LocalFileId::new(id))?;

        Ok(file
            .filter(|file| {
                file.root == root.id && matches!(file.state, FileState::Active | FileState::Locked)
            })
            .map(|file| (root, file)))
    }

    pub(crate) fn link_file(
        &self,
        root: &LibraryRootId,
        id: &str,
    ) -> Result<Option<std::fs::File>, akaru_link::LibraryError> {
        let Some((root, file)) = self.link_path(root, id)? else {
            return Ok(None);
        };

        Ok(akaru_link::open_shared_file(
            root.directory,
            file.path.as_path().to_owned(),
        )?)
    }
}
