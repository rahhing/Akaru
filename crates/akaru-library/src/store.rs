use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

use akaru_store::{
    ReadTransaction, Record, StoreError, TableSpec, WriteTransaction, present_path, remembered_path,
};
use akaru_types::{LocalFileId, TitleKey};
use serde::{Deserialize, Serialize};

use crate::{
    engine::LibraryError,
    model::{
        Assignment, EpisodeSpan, FileFingerprint, FileState, FileStateKind, LibraryRootId,
        LocalFile, NativePath, RelativePath, ScoredCandidate,
    },
    rules::MatchRule,
};

const FILES: TableSpec<&str, StoredFile> = TableSpec::new("library.files");
const PATHS: TableSpec<(&str, &[u8]), FingerprintEntry> = TableSpec::new("library.fingerprints");
const ROOTS: TableSpec<&str, NativePath> = TableSpec::new("library.roots");
const TITLES: TableSpec<(&[u8], &str), Pointer> = TableSpec::new("library.by_title");
const STATES: TableSpec<(u8, &str), Pointer> = TableSpec::new("library.by_state");
const INBOX: TableSpec<(&str, &[u8]), Pointer> = TableSpec::new("library.inbox");
const HINTS: TableSpec<&[u8], DownloadHint> = TableSpec::new("library.download_hints");
const RULES: TableSpec<u64, MatchRule> = TableSpec::new("library.ordered_rules");
const COUNTERS: TableSpec<&str, Counter> = TableSpec::new("library.counters");

pub(crate) const FILE_SEQUENCE: &str = "file";
pub(crate) const HINT_SEQUENCE: &str = "download_hint";
pub(crate) const RULE_REVISION: &str = "rule_revision";
pub(crate) const MOVE_SEQUENCE: &str = "move";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct StoredFile {
    pub file: LocalFile,
    pub protection: Protection,
    pub proposal: Proposal,
    pub stamp: ScanStamp,
}

impl Record for StoredFile {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Protection {
    #[default]
    Automatic,
    Locked,
    Ignored,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Proposal {
    pub assignment: Assignment,
    pub ranked: Vec<ScoredCandidate>,
}

impl Proposal {
    pub(crate) fn new(assignment: Assignment) -> Self {
        Self {
            assignment,
            ranked: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct ScanStamp {
    pub sidecars: [u8; 32],
    pub download_hint: Option<u64>,
    pub rules: u64,
    pub group: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct FingerprintEntry {
    pub fingerprint: FileFingerprint,
    pub id: LocalFileId,
    pub missing: bool,
    pub stamp: ScanStamp,
}

impl Record for FingerprintEntry {}

#[derive(Deserialize, Serialize)]
struct Pointer(LocalFileId);

impl Record for Pointer {}

impl Record for NativePath {}
impl Record for MatchRule {}

#[derive(Deserialize, Serialize)]
struct Counter(u64);

impl Record for Counter {}

#[derive(Deserialize, Serialize)]
pub(crate) struct DownloadHint {
    pub fingerprint: FileFingerprint,
    pub title: TitleKey,
    pub episodes: EpisodeSpan,
    pub generation: u64,
}

impl Record for DownloadHint {}

impl From<&StoredFile> for FingerprintEntry {
    fn from(row: &StoredFile) -> Self {
        Self {
            fingerprint: row.file.fingerprint,
            id: row.file.id.clone(),
            missing: matches!(row.file.state, FileState::Missing { .. }),
            stamp: row.stamp.clone(),
        }
    }
}

struct IndexKeys {
    title: Option<Vec<u8>>,
    state: u8,
    inbox: bool,
    path: Vec<u8>,
}

impl IndexKeys {
    fn new(file: &LocalFile) -> Result<Self, LibraryError> {
        let title = file
            .assignment
            .title()
            .map(postcard::to_allocvec)
            .transpose()?;

        Ok(Self {
            title,
            state: file.state.kind() as u8,
            inbox: file.state == FileState::Active && file.assignment.title().is_none(),
            path: NativePath::new(file.path.as_path()).0,
        })
    }
}

pub(crate) fn load(
    read: &ReadTransaction,
    id: &LocalFileId,
) -> Result<Option<StoredFile>, StoreError> {
    let Some(table) = read.open_if_exists(&FILES)? else {
        return Ok(None);
    };

    table.get(id.as_str())
}

pub(crate) fn required(
    read: &ReadTransaction,
    id: &LocalFileId,
) -> Result<StoredFile, LibraryError> {
    load(read, id)?.ok_or_else(|| LibraryError::UnknownFile(id.clone()))
}

pub(crate) fn root_directory(
    read: &ReadTransaction,
    root: &LibraryRootId,
) -> Result<Option<PathBuf>, StoreError> {
    let Some(table) = read.open_if_exists(&ROOTS)? else {
        return Ok(None);
    };
    let bound = table.get(root.as_str())?;

    Ok(bound.map(|bound| present_path(&bound.into_path())))
}

pub(crate) fn bind(
    write: &WriteTransaction,
    root: &LibraryRootId,
    directory: &Path,
) -> Result<(), StoreError> {
    let bound = NativePath::new(&remembered_path(directory));

    write.open(&ROOTS)?.insert(root.as_str(), &bound)
}

pub(crate) fn fingerprints(
    read: &ReadTransaction,
    root: &LibraryRootId,
) -> Result<BTreeMap<RelativePath, FingerprintEntry>, LibraryError> {
    let Some(table) = read.open_if_exists(&PATHS)? else {
        return Ok(BTreeMap::new());
    };
    let end = format!("{}\0", root.as_str());

    table
        .range((root.as_str(), &[][..])..(end.as_str(), &[][..]))?
        .map(|row| {
            let (key, entry) = row?;
            let path = RelativePath::try_from(NativePath(key.value().1.to_vec()))?;

            Ok((path, entry))
        })
        .collect()
}

pub(crate) fn at_path(
    read: &ReadTransaction,
    root: &LibraryRootId,
    relative: &RelativePath,
) -> Result<Option<LocalFileId>, StoreError> {
    let Some(table) = read.open_if_exists(&PATHS)? else {
        return Ok(None);
    };
    let path = NativePath::new(relative.as_path());

    Ok(table
        .get((root.as_str(), path.0.as_slice()))?
        .map(|entry| entry.id))
}

pub(crate) fn pins(
    read: &ReadTransaction,
) -> Result<HashMap<FileFingerprint, DownloadHint>, StoreError> {
    let Some(table) = read.open_if_exists(&HINTS)? else {
        return Ok(HashMap::new());
    };

    table
        .range(..)?
        .map(|row| row.map(|(_, hint)| (hint.fingerprint, hint)))
        .collect()
}

pub(crate) fn set_hint(write: &WriteTransaction, hint: &DownloadHint) -> Result<(), LibraryError> {
    let key = postcard::to_allocvec(&hint.fingerprint)?;

    write.open(&HINTS)?.insert(key.as_slice(), hint)?;

    Ok(())
}

pub(crate) fn clear_hint(
    write: &WriteTransaction,
    fingerprint: FileFingerprint,
) -> Result<bool, LibraryError> {
    let key = postcard::to_allocvec(&fingerprint)?;

    Ok(write.open(&HINTS)?.remove(key.as_slice())?)
}

pub(crate) fn ordered_rules(read: &ReadTransaction) -> Result<Vec<MatchRule>, StoreError> {
    let Some(table) = read.open_if_exists(&RULES)? else {
        return Ok(Vec::new());
    };

    table
        .range(..)?
        .map(|row| row.map(|(_, value)| value))
        .collect()
}

pub(crate) fn replace_rules(
    write: &WriteTransaction,
    rules: &[MatchRule],
) -> Result<(), StoreError> {
    let mut table = write.open(&RULES)?;

    let positions = table
        .range(..)?
        .map(|row| row.map(|(key, _)| key.value()))
        .collect::<Result<Vec<_>, _>>()?;

    for position in positions.into_iter().skip(rules.len()) {
        table.remove(position)?;
    }

    for (position, rule) in rules.iter().enumerate() {
        table.insert(position as u64, rule)?;
    }

    Ok(())
}

pub(crate) fn counter(read: &ReadTransaction, name: &str) -> Result<u64, StoreError> {
    let Some(table) = read.open_if_exists(&COUNTERS)? else {
        return Ok(0);
    };

    Ok(table.get(name)?.map_or(0, |counter| counter.0))
}

pub(crate) fn write_counter(
    write: &WriteTransaction,
    name: &str,
    value: u64,
) -> Result<(), StoreError> {
    write.open(&COUNTERS)?.insert(name, &Counter(value))
}

pub(crate) fn save(
    write: &WriteTransaction,
    previous: Option<&StoredFile>,
    next: &StoredFile,
) -> Result<(), LibraryError> {
    let id = next.file.id.as_str();
    let next_root = next.file.root.as_str();
    let keys = IndexKeys::new(&next.file)?;
    let pointer = Pointer(next.file.id.clone());

    if let Some(previous) = previous {
        let old_keys = IndexKeys::new(&previous.file)?;
        let old_root = previous.file.root.as_str();

        let moved = old_root != next_root || old_keys.path != keys.path;

        if moved {
            write
                .open(&PATHS)?
                .remove((old_root, old_keys.path.as_slice()))?;
        }

        if old_keys.state != keys.state {
            write.open(&STATES)?.remove((old_keys.state, id))?;
        }

        if old_keys.inbox && (moved || !keys.inbox) {
            write
                .open(&INBOX)?
                .remove((old_root, old_keys.path.as_slice()))?;
        }

        if let Some(old_title) = old_keys.title
            && keys.title.as_ref() != Some(&old_title)
        {
            write.open(&TITLES)?.remove((old_title.as_slice(), id))?;
        }
    }

    write.open(&FILES)?.insert(id, next)?;
    write.open(&PATHS)?.insert(
        (next_root, keys.path.as_slice()),
        &FingerprintEntry::from(next),
    )?;
    write.open(&STATES)?.insert((keys.state, id), &pointer)?;

    if let Some(title) = keys.title {
        write
            .open(&TITLES)?
            .insert((title.as_slice(), id), &pointer)?;
    }

    if keys.inbox {
        write
            .open(&INBOX)?
            .insert((next_root, keys.path.as_slice()), &pointer)?;
    }

    Ok(())
}

pub(crate) fn by_root(
    read: &ReadTransaction,
    root: &LibraryRootId,
) -> Result<Vec<LocalFile>, LibraryError> {
    let paths = fingerprints(read, root)?;

    paths
        .into_values()
        .map(|entry| required(read, &entry.id).map(|stored| stored.file))
        .collect()
}

pub(crate) fn by_title(
    read: &ReadTransaction,
    title: &TitleKey,
) -> Result<Vec<LocalFile>, LibraryError> {
    let Some(table) = read.open_if_exists(&TITLES)? else {
        return Ok(Vec::new());
    };
    let title = postcard::to_allocvec(title)?;
    let mut end = title.clone();

    end.push(0);

    let range = table.range((title.as_slice(), "")..(end.as_slice(), ""))?;

    read_pointers(read, range.map(|row| row.map(|(_, pointer)| pointer)))
        .map(|rows| rows.into_iter().map(|row| row.file).collect())
}

pub(crate) fn by_state(
    read: &ReadTransaction,
    kind: FileStateKind,
) -> Result<Vec<LocalFile>, LibraryError> {
    let Some(table) = read.open_if_exists(&STATES)? else {
        return Ok(Vec::new());
    };
    let state = kind as u8;

    let range = table.range((state, "")..(state + 1, ""))?;

    read_pointers(read, range.map(|row| row.map(|(_, pointer)| pointer)))
        .map(|rows| rows.into_iter().map(|row| row.file).collect())
}

pub(crate) fn inbox(
    read: &ReadTransaction,
    root: &LibraryRootId,
) -> Result<Vec<StoredFile>, LibraryError> {
    let Some(table) = read.open_if_exists(&INBOX)? else {
        return Ok(Vec::new());
    };
    let end = format!("{}\0", root.as_str());

    let range = table.range((root.as_str(), &[][..])..(end.as_str(), &[][..]))?;

    read_pointers(read, range.map(|row| row.map(|(_, pointer)| pointer)))
}

fn read_pointers(
    read: &ReadTransaction,
    pointers: impl Iterator<Item = Result<Pointer, StoreError>>,
) -> Result<Vec<StoredFile>, LibraryError> {
    let table = read.open(&FILES)?;

    pointers
        .map(|pointer| {
            let id = pointer?.0;

            table.get(id.as_str())?.ok_or(LibraryError::UnknownFile(id))
        })
        .collect()
}
