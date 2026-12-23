use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use akaru_ids::Index;
use akaru_store::{ReadTransaction, Store, StoreError};
use akaru_types::{LocalFileId, Timestamp, TitleKey};
use parking_lot::{Mutex, RwLock};

use crate::{
    discovery::{Discovered, Discovery},
    episode::{EpisodeMetadata, hydrate},
    hints::HintCache,
    matching::{CandidateIndex, REVIEW_THRESHOLD, RULES_VERSION, confident},
    model::{
        Assignment, EpisodeSpan, FileFingerprint, FileState, FileStateKind, HintSource, InboxItem,
        InvalidRelativePath, LibraryRoot, LibraryRootId, LocalFile, MatchProvenance, MatchRuleId,
        NativePath, ParsedRelease, RelativePath, ReviewReason, ScoredCandidate, UnmatchedReason,
    },
    organize::{JournalId, check_pending_root},
    release::{FolderContext, group_key},
    rules::{EpisodeFormula, MatchRule, RuleAction, Rules},
    store::{self, DownloadHint, Proposal, Protection, ScanStamp, StoredFile},
    watch::WatchMode,
};

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    RelativePath(#[from] InvalidRelativePath),
    #[error("could not encode an index key")]
    IndexKey(#[from] postcard::Error),
    #[error("enter the full path of the folder, such as /home/you/Anime")]
    RelativeRoot(PathBuf),
    #[error("library root ID {root} already refers to {directory:?}")]
    RootBinding {
        root: LibraryRootId,
        directory: PathBuf,
    },
    #[error("this isn’t a folder. Check that it exists and its drive is connected")]
    NotDirectory(PathBuf),
    #[error("couldn’t read this folder. Check that its drive is connected")]
    Walk(#[source] Box<ignore::Error>),
    #[error("walk returned a path outside the library root: {0:?}")]
    OutsideRoot(PathBuf),
    #[error("couldn’t read a file in this folder")]
    Inspect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not read hint at {path:?}")]
    ReadHint {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("couldn’t watch this folder for new files")]
    WatchWorker(#[source] io::Error),
    #[error("watch intervals must be greater than zero")]
    WatchInterval,
    #[error("library sequence {0} exhausted")]
    Sequence(&'static str),
    #[error("this file is no longer in your library")]
    UnknownFile(LocalFileId),
    #[error("files in this folder are still being moved. Try again later")]
    MovePending(JournalId),
    #[error("the file is no longer there. Check that its drive is connected")]
    MissingFile(LocalFileId),
    #[error("this suggestion is no longer available. Choose another")]
    UnknownReviewCandidate {
        title: Box<TitleKey>,
        file: LocalFileId,
    },
    #[error("couldn’t find the episode for this file. Choose another match")]
    ReviewEpisode {
        file: LocalFileId,
        reason: ReviewReason,
    },
    #[error("this file has no match to lock")]
    LockUnmatched(LocalFileId),
    #[error("duplicate rule ID {0:?}")]
    DuplicateRule(MatchRuleId),
    #[error("could not compile glob for rule {rule:?}")]
    Glob {
        rule: MatchRuleId,
        #[source]
        source: Box<globset::Error>,
    },
    #[error("rule position {position} exceeds the current rule count {len}")]
    RulePosition { position: usize, len: usize },
}

#[derive(Clone, Debug)]
pub enum LibraryEvent {
    FilesChanged {
        root: LibraryRootId,
        files: Arc<[LocalFileId]>,
    },
    RulesChanged,
    WatchModeChanged {
        root: LibraryRootId,
        mode: WatchMode,
    },
    ScanFailed {
        root: LibraryRootId,
        error: Arc<LibraryError>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScanMode {
    #[default]
    Incremental,
    Reevaluate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub discovered: usize,
    pub evaluated: usize,
    pub unchanged: usize,
    pub updated: usize,
    pub newly_missing: usize,
    pub offline: bool,
}

#[derive(Clone, Debug)]
pub enum ReviewAction {
    Accept {
        title: TitleKey,
    },
    Choose {
        title: TitleKey,
        episodes: Option<EpisodeSpan>,
    },
    Lock,
    Ignore,
    Reopen,
}

type Listener = Box<dyn Fn(LibraryEvent) -> bool + Send>;

pub struct Library {
    pub(crate) store: Arc<Store>,
    pub(crate) mutation: Mutex<()>,
    catalog: RwLock<Arc<CandidateIndex>>,
    metadata: Arc<dyn EpisodeMetadata>,
    mappings: Option<Arc<Index>>,
    listeners: Mutex<Vec<Listener>>,
}

impl Library {
    pub fn new(
        store: impl Into<Arc<Store>>,
        catalog: CandidateIndex,
        metadata: impl EpisodeMetadata + 'static,
    ) -> Self {
        Self {
            store: store.into(),
            mutation: Mutex::new(()),
            catalog: RwLock::new(Arc::new(catalog)),
            metadata: Arc::new(metadata),
            mappings: None,
            listeners: Mutex::new(Vec::new()),
        }
    }

    pub fn with_id_mappings(mut self, mappings: Arc<Index>) -> Self {
        self.mappings = Some(mappings);

        self
    }

    pub fn replace_candidates(&self, candidates: CandidateIndex) {
        let _guard = self.mutation.lock();

        *self.catalog.write() = Arc::new(candidates);
    }

    pub fn subscribe(&self) -> mpsc::Receiver<LibraryEvent> {
        let (sender, receiver) = mpsc::channel();

        self.listen(move |event| sender.send(event).is_ok());

        receiver
    }

    pub fn listen(&self, listener: impl Fn(LibraryEvent) -> bool + Send + 'static) {
        self.listeners.lock().push(Box::new(listener));
    }

    pub(crate) fn emit(&self, event: LibraryEvent) {
        self.listeners
            .lock()
            .retain(|listener| listener(event.clone()));
    }

    pub(crate) fn files_changed(&self, root: &LibraryRootId, files: Vec<LocalFileId>) {
        if !files.is_empty() {
            self.emit(LibraryEvent::FilesChanged {
                root: root.clone(),
                files: files.into(),
            });
        }
    }

    pub fn file(&self, id: &LocalFileId) -> Result<Option<LocalFile>, LibraryError> {
        Ok(store::load(&self.store.read()?, id)?.map(|stored| stored.file))
    }

    pub fn files_for_root(&self, root: &LibraryRootId) -> Result<Vec<LocalFile>, LibraryError> {
        store::by_root(&self.store.read()?, root)
    }

    pub fn files_for_title(&self, title: &TitleKey) -> Result<Vec<LocalFile>, LibraryError> {
        store::by_title(&self.store.read()?, title)
    }

    pub fn files_in_state(&self, state: FileStateKind) -> Result<Vec<LocalFile>, LibraryError> {
        store::by_state(&self.store.read()?, state)
    }

    pub fn inbox(
        &self,
        root: &LibraryRootId,
    ) -> Result<BTreeMap<PathBuf, Vec<InboxItem>>, LibraryError> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();

        for row in store::inbox(&self.store.read()?, root)? {
            let candidates = inbox_candidates(&row).to_vec();
            let folder = parent(&row.file.path).to_owned();

            groups.entry(folder).or_default().push(InboxItem {
                file: row.file,
                candidates,
            });
        }

        Ok(groups)
    }

    pub fn rules(&self) -> Result<Vec<MatchRule>, LibraryError> {
        Ok(store::ordered_rules(&self.store.read()?)?)
    }

    pub fn replace_rules(&self, rules: Vec<MatchRule>) -> Result<(), LibraryError> {
        let _guard = self.mutation.lock();

        self.save_rules(rules)
    }

    pub fn insert_rule(&self, position: usize, rule: MatchRule) -> Result<(), LibraryError> {
        let _guard = self.mutation.lock();
        let mut rules = self.rules()?;

        if position > rules.len() {
            return Err(LibraryError::RulePosition {
                position,
                len: rules.len(),
            });
        }

        rules.insert(position, rule);
        self.save_rules(rules)
    }

    fn save_rules(&self, rules: Vec<MatchRule>) -> Result<(), LibraryError> {
        Rules::compile(rules.clone())?;

        let revision = next_counter(&self.store.read()?, store::RULE_REVISION)?;
        let write = self.store.write()?;

        store::replace_rules(&write, &rules)?;
        store::write_counter(&write, store::RULE_REVISION, revision)?;
        write.commit()?;

        self.emit(LibraryEvent::RulesChanged);

        Ok(())
    }

    pub fn record_download_hint(
        &self,
        fingerprint: FileFingerprint,
        title: TitleKey,
        episodes: EpisodeSpan,
    ) -> Result<(), LibraryError> {
        let _guard = self.mutation.lock();
        let generation = next_counter(&self.store.read()?, store::HINT_SEQUENCE)?;
        let write = self.store.write()?;

        store::set_hint(
            &write,
            &DownloadHint {
                fingerprint,
                title,
                episodes,
                generation,
            },
        )?;
        store::write_counter(&write, store::HINT_SEQUENCE, generation)?;
        write.commit()?;

        Ok(())
    }

    pub fn clear_download_hint(&self, fingerprint: FileFingerprint) -> Result<bool, LibraryError> {
        let _guard = self.mutation.lock();
        let write = self.store.write()?;
        let removed = store::clear_hint(&write, fingerprint)?;

        write.commit()?;

        Ok(removed)
    }

    pub fn review(
        &self,
        id: &LocalFileId,
        action: ReviewAction,
    ) -> Result<LocalFile, LibraryError> {
        let _guard = self.mutation.lock();
        let previous = store::required(&self.store.read()?, id)?;

        if matches!(previous.file.state, FileState::Missing { .. }) {
            return Err(LibraryError::MissingFile(id.clone()));
        }

        let mut next = previous.clone();

        match action {
            ReviewAction::Accept { title } => {
                if !inbox_candidates(&previous)
                    .iter()
                    .any(|candidate| candidate.title == title)
                {
                    return Err(LibraryError::UnknownReviewCandidate {
                        file: id.clone(),
                        title: Box::new(title),
                    });
                }

                self.choose(&mut next, title, None)?;
            }
            ReviewAction::Choose { title, episodes } => self.choose(&mut next, title, episodes)?,
            ReviewAction::Lock => {
                if next.file.assignment.title().is_none() {
                    return Err(LibraryError::LockUnmatched(id.clone()));
                }

                next.protection = Protection::Locked;
                next.file.state = FileState::Locked;
            }
            ReviewAction::Ignore => {
                next.protection = Protection::Ignored;
                next.file.state = FileState::Ignored;
            }
            ReviewAction::Reopen => {
                next.protection = Protection::Automatic;
                next.file.assignment = next.proposal.assignment.clone();
                next.file.state = active_state(&next);
            }
        }

        if next != previous {
            let write = self.store.write()?;

            store::save(&write, Some(&previous), &next)?;
            write.commit()?;

            self.files_changed(&next.file.root, vec![id.clone()]);
        }

        Ok(next.file)
    }

    fn choose(
        &self,
        row: &mut StoredFile,
        title: TitleKey,
        episodes: Option<EpisodeSpan>,
    ) -> Result<(), LibraryError> {
        let catalog = self.catalog.read().clone();
        let (title, episodes) = match episodes {
            Some(episodes) => (title, episodes),
            None => hydrate(
                &catalog,
                self.metadata.as_ref(),
                &title,
                &row.file.parsed,
                0,
            )
            .map_err(|reason| LibraryError::ReviewEpisode {
                file: row.file.id.clone(),
                reason,
            })?,
        };

        row.file.assignment = Assignment::Matched {
            title,
            episodes,
            provenance: MatchProvenance::Manual {
                decided_at: Timestamp::now(),
            },
        };
        row.protection = Protection::Automatic;
        row.file.state = FileState::Active;

        Ok(())
    }

    pub fn scan(&self, root: &LibraryRoot, mode: ScanMode) -> Result<ScanReport, LibraryError> {
        let _guard = self.mutation.lock();
        let read = self.store.read()?;
        let bind = check_root(&read, root)?;

        check_pending_root(&read, &root.id)?;

        let discovery = match fs::metadata(&root.directory) {
            Ok(metadata) if metadata.is_dir() => Some(Discovery::walk(&root.directory)?),
            Ok(_) => return Err(LibraryError::NotDirectory(root.directory.clone())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(LibraryError::Inspect {
                    path: root.directory.clone(),
                    source,
                });
            }
        };
        let mut scan = Scan::new(self, root, &read)?;

        let initial_sequence = scan.sequence;

        if let Some(discovery) = discovery {
            scan.discover(discovery, mode)?;
            scan.consensus()?;
        } else {
            scan.report.offline = true;
            scan.mark_missing()?;
        }

        let writes: Vec<_> = scan
            .pending
            .into_values()
            .filter(|change| change.previous.as_ref() != Some(&change.next))
            .collect();

        if !writes.is_empty() || bind {
            let write = self.store.write()?;

            if bind {
                store::bind(&write, &root.id, &NativePath::new(&root.directory))?;
            }

            if scan.sequence != initial_sequence {
                store::write_counter(&write, store::FILE_SEQUENCE, scan.sequence)?;
            }

            for change in &writes {
                store::save(&write, change.previous.as_ref(), &change.next)?;
            }

            write.commit()?;
        }

        scan.report.updated = writes.len();
        self.files_changed(
            &root.id,
            writes
                .into_iter()
                .map(|change| change.next.file.id)
                .collect(),
        );

        Ok(scan.report)
    }
}

pub(crate) fn check_root(read: &ReadTransaction, root: &LibraryRoot) -> Result<bool, LibraryError> {
    if !root.directory.is_absolute() {
        return Err(LibraryError::RelativeRoot(root.directory.clone()));
    }

    match store::roots_path(read, &root.id)? {
        Some(bound) if bound != NativePath::new(&root.directory) => {
            Err(LibraryError::RootBinding {
                root: root.id.clone(),
                directory: bound.into_path(),
            })
        }
        None => Ok(true),
        Some(_) => Ok(false),
    }
}

pub(crate) fn next_counter(
    read: &ReadTransaction,
    name: &'static str,
) -> Result<u64, LibraryError> {
    store::counter(read, name)?
        .checked_add(1)
        .ok_or(LibraryError::Sequence(name))
}

struct Change {
    previous: Option<StoredFile>,
    next: StoredFile,
}

type Group = (PathBuf, String);

struct Scan<'a> {
    library: &'a Library,
    read: &'a ReadTransaction,
    root: &'a LibraryRoot,
    catalog: Arc<CandidateIndex>,
    rules: Rules,
    rules_revision: u64,
    download_hints: HashMap<FileFingerprint, DownloadHint>,
    old: BTreeMap<RelativePath, store::FingerprintEntry>,
    pending: BTreeMap<RelativePath, Change>,
    groups: HashMap<Group, GroupMembers>,
    affected: HashSet<Group>,
    sequence: u64,
    report: ScanReport,
}

impl<'a> Scan<'a> {
    fn new(
        library: &'a Library,
        root: &'a LibraryRoot,
        read: &'a ReadTransaction,
    ) -> Result<Self, LibraryError> {
        Ok(Self {
            library,
            read,
            root,
            catalog: library.catalog.read().clone(),
            rules: Rules::compile(store::ordered_rules(read)?)?,
            rules_revision: store::counter(read, store::RULE_REVISION)?,
            download_hints: store::pins(read)?,
            old: store::fingerprints(read, &root.id)?,
            pending: BTreeMap::new(),
            groups: HashMap::new(),
            affected: HashSet::new(),
            sequence: store::counter(read, store::FILE_SEQUENCE)?,
            report: ScanReport::default(),
        })
    }

    fn discover(&mut self, discovery: Discovery, mode: ScanMode) -> Result<(), LibraryError> {
        let mut folders = HashMap::<PathBuf, FolderContext>::new();
        let mut hints = HintCache::default();

        self.report.discovered = discovery.files.len();

        let mut unchanged = Vec::new();

        for found in &discovery.files {
            let old = self.old.remove(&found.relative);
            let sidecars = discovery.hints(found.relative.as_path());
            let download_hint = self.download_hints.get(&found.fingerprint);

            let mut stamp = ScanStamp {
                sidecars: sidecars.stamp,
                download_hint: download_hint.map(|hint| hint.generation),
                rules: self.rules_revision,
                group: old.as_ref().and_then(|row| row.stamp.group.clone()),
            };

            if mode == ScanMode::Incremental
                && old.as_ref().is_some_and(|row| {
                    !row.missing && row.fingerprint == found.fingerprint && row.stamp == stamp
                })
            {
                self.report.unchanged += 1;
                unchanged.push((found, old));

                continue;
            }

            let folder = parent(&found.relative);
            let parsed = folders
                .entry(folder.to_owned())
                .or_insert_with(|| FolderContext::parse(folder))
                .release(
                    &found
                        .relative
                        .as_path()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                );
            let previous = old
                .map(|row| store::required(self.read, &row.id))
                .transpose()?;
            let protection = previous
                .as_ref()
                .map_or(Protection::Automatic, |row| row.protection);
            let proposal = self.evaluate(found, &parsed, download_hint, &sidecars, &mut hints)?;
            let id = self.file_id(previous.as_ref())?;

            self.report.evaluated += 1;
            if let Some(previous) = &previous {
                self.affect_group(&found.relative, previous.stamp.group.as_deref());
            }

            stamp.group = group_key(&parsed);
            self.affect_group(&found.relative, stamp.group.as_deref());

            let assignment = select_assignment(previous.as_ref(), found.fingerprint, &proposal);
            let file = LocalFile {
                id,
                root: self.root.id.clone(),
                path: found.relative.clone(),
                fingerprint: found.fingerprint,
                parsed,
                assignment,
                state: FileState::Active,
            };
            let mut next = StoredFile {
                file,
                protection,
                proposal,
                stamp,
            };

            next.file.state = active_state(&next);
            self.pending
                .insert(found.relative.clone(), Change { previous, next });
        }

        self.mark_missing()?;

        if !self.affected.is_empty() {
            for (relative, change) in &self.pending {
                if !matches!(change.next.file.state, FileState::Missing { .. }) {
                    add_group(
                        &mut self.groups,
                        &self.affected,
                        relative,
                        change.next.stamp.group.as_deref(),
                        None,
                    );
                }
            }

            for (found, previous) in unchanged {
                if let Some(previous) = previous {
                    add_group(
                        &mut self.groups,
                        &self.affected,
                        &found.relative,
                        previous.stamp.group.as_deref(),
                        Some(previous.id),
                    );
                }
            }
        }

        Ok(())
    }

    fn file_id(&mut self, previous: Option<&StoredFile>) -> Result<LocalFileId, LibraryError> {
        if let Some(row) = previous {
            return Ok(row.file.id.clone());
        }

        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(LibraryError::Sequence(store::FILE_SEQUENCE))?;

        Ok(LocalFileId::new(format!("{:016x}", self.sequence)))
    }

    fn mark_missing(&mut self) -> Result<(), LibraryError> {
        let since = Timestamp::now();

        for (path, entry) in std::mem::take(&mut self.old) {
            if entry.missing {
                continue;
            }

            let previous = store::required(self.read, &entry.id)?;
            let mut next = previous.clone();

            next.file.state = FileState::Missing { since };
            self.affect_group(&path, entry.stamp.group.as_deref());
            self.pending.insert(
                path,
                Change {
                    previous: Some(previous),
                    next,
                },
            );
            self.report.newly_missing += 1;
        }

        Ok(())
    }

    fn affect_group(&mut self, path: &RelativePath, title: Option<&str>) {
        if let Some(title) = title {
            self.affected
                .insert((parent(path).to_owned(), title.to_owned()));
        }
    }

    fn evaluate(
        &self,
        found: &Discovered,
        release: &ParsedRelease,
        download: Option<&DownloadHint>,
        sidecars: &crate::discovery::Sidecars,
        hints: &mut HintCache,
    ) -> Result<Proposal, LibraryError> {
        if let Some(rule) = self.rules.first(&found.relative) {
            let assignment = match &rule.action {
                RuleAction::Ignore => Assignment::Unmatched {
                    reason: UnmatchedReason::Ignored,
                },
                RuleAction::Match { title, episodes } => {
                    let provenance = MatchProvenance::Rule { rule: rule.id };
                    let result = match episodes {
                        EpisodeFormula::Fixed(episodes) => Ok((title.clone(), episodes.clone())),
                        EpisodeFormula::Parsed => self.hydrate(title, release, 0),
                        EpisodeFormula::Offset(offset) => self.hydrate(title, release, *offset),
                    };

                    attach(
                        result.map_err(|_| ReviewReason::RuleEpisode(rule.id)),
                        provenance,
                        &[],
                    )
                }
            };

            return Ok(Proposal::new(assignment));
        }

        if let Some(hint) = download {
            return Ok(Proposal::new(Assignment::Matched {
                title: hint.title.clone(),
                episodes: hint.episodes.clone(),
                provenance: MatchProvenance::Hint {
                    source: HintSource::Download,
                },
            }));
        }

        let ranked = self.catalog.rank(release);

        let assignment = match hints.resolve(
            &self.root.directory,
            sidecars,
            &self.catalog,
            self.library.mappings.as_deref(),
            release,
        )? {
            Ok(Some(hint)) => attach(
                self.hydrate(&hint.title, &hint.release, 0),
                MatchProvenance::Hint {
                    source: hint.source,
                },
                &ranked,
            ),
            Err(reason) => review(reason, &ranked),
            Ok(None) => self.guess(release, &ranked),
        };

        Ok(Proposal { assignment, ranked })
    }

    fn hydrate(
        &self,
        title: &TitleKey,
        release: &ParsedRelease,
        offset: i32,
    ) -> Result<(TitleKey, EpisodeSpan), ReviewReason> {
        hydrate(
            &self.catalog,
            self.library.metadata.as_ref(),
            title,
            release,
            offset,
        )
    }

    fn guess(&self, release: &ParsedRelease, ranked: &[ScoredCandidate]) -> Assignment {
        if let Some(best) = confident(ranked) {
            return attach(
                self.hydrate(&best.title, release, 0),
                automatic(best),
                ranked,
            );
        }

        if let Some(best) = ranked.first().filter(|best| best.score >= REVIEW_THRESHOLD) {
            let reason = if best.breakdown.contradictory() {
                ReviewReason::ConflictingEvidence
            } else {
                ReviewReason::LowConfidence
            };

            return review(reason, ranked);
        }

        let reason = if release.title.is_empty() {
            UnmatchedReason::NoTitle
        } else if ranked.is_empty() {
            UnmatchedReason::NoCandidates
        } else {
            UnmatchedReason::BelowThreshold
        };

        Assignment::Unmatched { reason }
    }

    fn consensus(&mut self) -> Result<(), LibraryError> {
        if self.affected.is_empty() {
            return Ok(());
        }

        for group in std::mem::take(&mut self.affected) {
            let paths = self.groups.remove(&group).unwrap_or_default();

            if paths.is_empty() {
                continue;
            }

            let mut changes = Vec::with_capacity(paths.len());

            for (path, id) in paths {
                if let Some(change) = self.pending.remove(&path) {
                    changes.push((path, change));
                } else if let Some(id) = id {
                    let previous = store::required(self.read, &id)?;

                    changes.push((
                        path,
                        Change {
                            next: previous.clone(),
                            previous: Some(previous),
                        },
                    ));
                }
            }

            let votes = votes(&changes);

            for (path, mut change) in changes {
                self.apply_consensus(&mut change.next, &votes);
                self.pending.insert(path, change);
            }
        }

        Ok(())
    }

    fn apply_consensus(&self, row: &mut StoredFile, votes: &Votes) {
        if row.protection != Protection::Automatic
            || matches!(
                row.file.assignment,
                Assignment::Matched {
                    provenance: MatchProvenance::Manual { .. },
                    ..
                }
            )
        {
            return;
        }

        row.file.assignment = row.proposal.assignment.clone();

        if !eligible(row) {
            return;
        }

        if votes.counts.len() > 1 {
            row.file.assignment = review(ReviewReason::FolderConflict, &row.proposal.ranked);

            return;
        }

        if row.file.assignment.title().is_some() {
            return;
        }

        if let Some((title, count)) = votes.counts.iter().next()
            && *count >= 2
            && *count > votes.total / 2
            && let Some(candidate) = row
                .proposal
                .ranked
                .iter()
                .find(|candidate| &candidate.title == title)
            && !candidate.breakdown.contradictory()
            && candidate.score >= REVIEW_THRESHOLD
        {
            let mut candidate = candidate.clone();

            candidate.breakdown.folder_consensus = 4;
            candidate.score = candidate.breakdown.total();
            row.file.assignment = attach(
                self.hydrate(title, &row.file.parsed, 0),
                automatic(&candidate),
                &row.proposal.ranked,
            );
        }
    }
}

type GroupMembers = Vec<(RelativePath, Option<LocalFileId>)>;

fn add_group(
    groups: &mut HashMap<Group, GroupMembers>,
    affected: &HashSet<Group>,
    path: &RelativePath,
    title: Option<&str>,
    id: Option<LocalFileId>,
) {
    if let Some(title) = title {
        let group = (parent(path).to_owned(), title.to_owned());

        if affected.contains(&group) {
            groups.entry(group).or_default().push((path.clone(), id));
        }
    }
}

struct Votes {
    counts: BTreeMap<TitleKey, usize>,
    total: usize,
}

fn votes(changes: &[(RelativePath, Change)]) -> Votes {
    let mut votes = Votes {
        counts: BTreeMap::new(),
        total: changes.len(),
    };

    for (_, change) in changes {
        let row = &change.next;

        if row.protection == Protection::Automatic
            && !matches!(
                row.file.assignment,
                Assignment::Matched {
                    provenance: MatchProvenance::Manual { .. },
                    ..
                }
            )
            && matches!(
                row.proposal.assignment,
                Assignment::Matched {
                    provenance: MatchProvenance::Automatic { .. },
                    ..
                }
            )
            && let Some(candidate) = confident(&row.proposal.ranked)
        {
            *votes.counts.entry(candidate.title.clone()).or_default() += 1;
        }
    }

    votes
}

fn eligible(row: &StoredFile) -> bool {
    match &row.proposal.assignment {
        Assignment::Matched { provenance, .. } => {
            matches!(provenance, MatchProvenance::Automatic { .. })
        }
        Assignment::NeedsReview { reason, .. } => matches!(
            reason,
            ReviewReason::LowConfidence | ReviewReason::ConflictingEvidence
        ),
        Assignment::Unmatched { reason } => *reason != UnmatchedReason::Ignored,
    }
}

fn inbox_candidates(row: &StoredFile) -> &[ScoredCandidate] {
    if row.file.state != FileState::Active {
        return &[];
    }

    match &row.file.assignment {
        Assignment::NeedsReview { candidates, .. } => candidates,
        Assignment::Unmatched { .. } => &row.proposal.ranked,
        Assignment::Matched { .. } => &[],
    }
}

fn select_assignment(
    previous: Option<&StoredFile>,
    fingerprint: FileFingerprint,
    proposal: &Proposal,
) -> Assignment {
    if let Some(row) = previous
        && (row.protection != Protection::Automatic
            || (row.file.fingerprint == fingerprint
                && matches!(
                    row.file.assignment,
                    Assignment::Matched {
                        provenance: MatchProvenance::Manual { .. },
                        ..
                    }
                )))
    {
        return row.file.assignment.clone();
    }

    proposal.assignment.clone()
}

fn active_state(row: &StoredFile) -> FileState {
    match row.protection {
        Protection::Locked => FileState::Locked,
        Protection::Ignored => FileState::Ignored,
        Protection::Automatic
            if matches!(
                row.file.assignment,
                Assignment::Unmatched {
                    reason: UnmatchedReason::Ignored
                }
            ) =>
        {
            FileState::Ignored
        }
        Protection::Automatic => FileState::Active,
    }
}

fn review(reason: ReviewReason, ranked: &[ScoredCandidate]) -> Assignment {
    Assignment::NeedsReview {
        candidates: ranked.to_vec(),
        reason,
    }
}

fn attach(
    result: Result<(TitleKey, EpisodeSpan), ReviewReason>,
    provenance: MatchProvenance,
    ranked: &[ScoredCandidate],
) -> Assignment {
    match result {
        Ok((title, episodes)) => Assignment::Matched {
            title,
            episodes,
            provenance,
        },
        Err(reason) => review(reason, ranked),
    }
}

fn automatic(candidate: &ScoredCandidate) -> MatchProvenance {
    MatchProvenance::Automatic {
        score: candidate.score,
        breakdown: candidate.breakdown.clone(),
        rules_version: RULES_VERSION,
    }
}

fn parent(relative: &RelativePath) -> &Path {
    relative.as_path().parent().unwrap_or_else(|| Path::new(""))
}
