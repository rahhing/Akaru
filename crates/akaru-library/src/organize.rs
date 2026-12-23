use std::{
    fs::{self, File, FileTimes},
    io,
    path::{Path, PathBuf},
};

use akaru_store::{ReadTransaction, Record, StoreError, TableSpec};
use akaru_types::{EpisodeRef, LocalFileId, TitleKey};
use serde::{Deserialize, Serialize};
use tempfile::{Builder, TempPath};

use crate::{
    discovery::video,
    engine::{Library, LibraryError, check_root, next_counter},
    model::{
        Assignment, FileFingerprint, FileState, InvalidRelativePath, LibraryRoot, LibraryRootId,
        LocalFile, NativePath, RelativePath,
    },
    release::{FolderContext, group_key},
    store::{self, MOVE_SEQUENCE},
};

const JOURNAL: TableSpec<u64, JournalRecord> = TableSpec::new("library.organize_journal");
const PENDING: TableSpec<(&str, u64), PendingMove> = TableSpec::new("library.organize_pending");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct JournalId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum JournalState {
    Pending,
    Applied,
    UndoPending,
    Undone,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OrganizeJournal {
    pub id: JournalId,
    pub file: LocalFileId,
    pub from_root: LibraryRootId,
    pub from: RelativePath,
    pub to_root: LibraryRootId,
    pub to: RelativePath,
    pub state: JournalState,
    pub blake3: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct OrganizePreview {
    file: LocalFileId,
    from_root: LibraryRoot,
    from: RelativePath,
    to_root: LibraryRoot,
    to: RelativePath,
    expected: FileFingerprint,
    title: TitleKey,
}

impl OrganizePreview {
    pub fn file(&self) -> &LocalFileId {
        &self.file
    }

    pub fn source(&self) -> PathBuf {
        self.from_root.directory.join(self.from.as_path())
    }

    pub fn destination(&self) -> PathBuf {
        self.to_root.directory.join(self.to.as_path())
    }
}

#[derive(Clone, Debug)]
pub struct OrganizeTemplate(Vec<TemplatePart>);

#[derive(Clone, Debug)]
enum TemplatePart {
    Literal(String),
    Title,
    Season(usize),
    Episode(usize),
    Group,
    Extension,
}

#[derive(Debug, thiserror::Error)]
pub enum OrganizeError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    RelativePath(#[from] InvalidRelativePath),
    #[error("invalid template placeholder {0:?}")]
    TemplateField(String),
    #[error("unbalanced braces in organize template")]
    TemplateBraces,
    #[error("the template needs an episode number for {0}")]
    TemplateEpisode(LocalFileId),
    #[error("the organized path needs a video extension: {0:?}")]
    TemplateExtension(PathBuf),
    #[error("local file {0} has no usable assignment")]
    Unassigned(LocalFileId),
    #[error("unknown library root {0}")]
    UnknownRoot(LibraryRootId),
    #[error("the source and destination point to the same file path")]
    SameDestination,
    #[error("destination already exists at {0:?}")]
    DestinationExists(PathBuf),
    #[error("destination has a tracked record {0}")]
    DestinationTracked(LocalFileId),
    #[error("local file {0} changed since the preview or journal was prepared")]
    StaleFile(LocalFileId),
    #[error("path traverses a symbolic link at {0:?}")]
    SymbolicLink(PathBuf),
    #[error("path is not a regular file: {0:?}")]
    NotRegularFile(PathBuf),
    #[error("path is not a directory: {0:?}")]
    NotDirectory(PathBuf),
    #[error("couldn’t read a file in this folder")]
    Inspect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not create directory {path:?}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not open {path:?}")]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not hash {path:?}")]
    Hash {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not link {from:?} to {to:?}")]
    Link {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not create a staging file in {directory:?}")]
    Stage {
        directory: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not copy {from:?} to {to:?}")]
    Copy {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not preserve file metadata on {path:?}")]
    PreserveMetadata {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not sync {path:?}")]
    Sync {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not publish staged file to {path:?}")]
    Publish {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("BLAKE3 verification failed for {path:?}")]
    Verification {
        path: PathBuf,
        expected: [u8; 32],
        actual: [u8; 32],
    },
    #[error("could not remove {path:?}")]
    Remove {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("unknown organize journal {0:?}")]
    UnknownJournal(JournalId),
    #[error("journal {id:?} cannot perform this action in state {state:?}")]
    JournalState { id: JournalId, state: JournalState },
    #[error("file is missing from both journal paths {from:?} and {to:?}")]
    MoveMissing { from: PathBuf, to: PathBuf },
}

impl OrganizeTemplate {
    pub fn new(template: &str) -> Result<Self, OrganizeError> {
        let mut parts = Vec::new();
        let mut rest = template;

        while let Some((literal, next)) = rest.split_once('{') {
            if literal.contains('}') {
                return Err(OrganizeError::TemplateBraces);
            }

            parts.push(TemplatePart::Literal(literal.to_owned()));

            let (field, tail) = next.split_once('}').ok_or(OrganizeError::TemplateBraces)?;

            parts.push(parse_field(field)?);
            rest = tail;
        }

        if rest.contains('}') {
            return Err(OrganizeError::TemplateBraces);
        }

        parts.push(TemplatePart::Literal(rest.to_owned()));

        Ok(Self(parts))
    }

    fn render(&self, file: &LocalFile, title: &str) -> Result<RelativePath, OrganizeError> {
        let Assignment::Matched { episodes, .. } = &file.assignment else {
            return Err(OrganizeError::Unassigned(file.id.clone()));
        };
        let title = filename_text(title);
        let group = filename_text(&file.parsed.file.release_group);
        let extension = file
            .path
            .as_path()
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        let season = file.parsed.season.unwrap_or(1);
        let mut result = String::new();

        for part in &self.0 {
            match part {
                TemplatePart::Literal(literal) => result.push_str(literal),
                TemplatePart::Title => result.push_str(&title),
                TemplatePart::Group => result.push_str(&group),
                TemplatePart::Extension => result.push_str(extension),
                TemplatePart::Season(width) => result.push_str(&format!("{season:0width$}")),
                TemplatePart::Episode(width) => {
                    let number = episode_number(&episodes.as_slice()[0])
                        .ok_or_else(|| OrganizeError::TemplateEpisode(file.id.clone()))?;

                    result.push_str(&format!("{number:0width$}"));
                }
            }
        }

        let relative = RelativePath::new(result)?;

        if !video(relative.as_path()) {
            return Err(OrganizeError::TemplateExtension(
                relative.as_path().to_owned(),
            ));
        }

        Ok(relative)
    }
}

fn parse_field(field: &str) -> Result<TemplatePart, OrganizeError> {
    match field {
        "title" => return Ok(TemplatePart::Title),
        "group" => return Ok(TemplatePart::Group),
        "ext" => return Ok(TemplatePart::Extension),
        _ => {}
    }

    let (name, width) = match field.split_once(':') {
        Some((name, width)) if width.starts_with('0') => (
            name,
            width.parse::<usize>().ok().filter(|width| *width <= 10),
        ),
        None => (field, Some(0)),
        _ => return Err(OrganizeError::TemplateField(field.to_owned())),
    };

    match (name, width) {
        ("season", Some(width)) => Ok(TemplatePart::Season(width)),
        ("episode", Some(width)) => Ok(TemplatePart::Episode(width)),
        _ => Err(OrganizeError::TemplateField(field.to_owned())),
    }
}

fn episode_number(episode: &EpisodeRef) -> Option<u32> {
    match episode {
        EpisodeRef::Main { number } => Some(*number),
        EpisodeRef::Creditless { index, .. } => Some(*index),
        EpisodeRef::Special { code } => {
            let code = code.as_str();
            let start = code
                .trim_end_matches(|character: char| character.is_ascii_digit())
                .len();

            code[start..].parse().ok()
        }
        EpisodeRef::Movie => None,
    }
}

fn filename_text(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_owned()
}

#[derive(Deserialize, Serialize)]
struct PendingMove;

impl Record for PendingMove {}

#[derive(Deserialize, Serialize)]
struct PreparedCopy {
    staging: NativePath,
    fingerprint: FileFingerprint,
}

#[derive(Deserialize, Serialize)]
struct JournalRecord {
    journal: OrganizeJournal,
    from_directory: NativePath,
    to_directory: NativePath,
    source_fingerprint: FileFingerprint,
    applied_fingerprint: Option<FileFingerprint>,
    copied: Option<PreparedCopy>,
}

impl Record for JournalRecord {}

pub(crate) fn check_pending_root(
    read: &ReadTransaction,
    root: &LibraryRootId,
) -> Result<(), LibraryError> {
    let Some(table) = read.open_if_exists(&PENDING)? else {
        return Ok(());
    };

    if let Some(first) = table
        .range((root.as_str(), u64::MIN)..=(root.as_str(), u64::MAX))?
        .next()
    {
        let (key, _) = first?;

        return Err(LibraryError::MovePending(JournalId(key.value().1)));
    }

    Ok(())
}

impl Library {
    pub fn preview_organize(
        &self,
        id: &LocalFileId,
        destination: &LibraryRoot,
        title_name: &str,
        template: &OrganizeTemplate,
    ) -> Result<OrganizePreview, OrganizeError> {
        let _guard = self.mutation.lock();
        let read = self.store.read()?;
        let file = store::required(&read, id)?.file;
        let title = usable_title(&file)?.clone();

        let from_directory = store::roots_path(&read, &file.root)?
            .ok_or_else(|| OrganizeError::UnknownRoot(file.root.clone()))?
            .into_path();
        let from_root = LibraryRoot::new(file.root.clone(), from_directory);
        let to = template.render(&file, title_name)?;

        check_root(&read, destination)?;

        let preview = OrganizePreview {
            file: file.id,
            from_root,
            from: file.path,
            to_root: destination.clone(),
            to,
            expected: file.fingerprint,
            title,
        };

        self.check_preview(&read, &preview)?;

        Ok(preview)
    }

    pub fn organize(&self, preview: &OrganizePreview) -> Result<OrganizeJournal, OrganizeError> {
        let _guard = self.mutation.lock();
        let read = self.store.read()?;

        self.check_preview(&read, preview)?;
        check_pending_root(&read, &preview.from_root.id)?;
        check_pending_root(&read, &preview.to_root.id)?;

        let source = preview.source();
        let blake3 = hash(&source)?;
        let id = JournalId(next_counter(&read, MOVE_SEQUENCE)?);

        let mut record = JournalRecord {
            journal: OrganizeJournal {
                id,
                file: preview.file.clone(),
                from_root: preview.from_root.id.clone(),
                from: preview.from.clone(),
                to_root: preview.to_root.id.clone(),
                to: preview.to.clone(),
                state: JournalState::Pending,
                blake3,
            },
            from_directory: NativePath::new(&preview.from_root.directory),
            to_directory: NativePath::new(&preview.to_root.directory),
            source_fingerprint: preview.expected,
            applied_fingerprint: None,
            copied: None,
        };

        if inspect_file(&source)? != Some(preview.expected) {
            return Err(OrganizeError::StaleFile(preview.file.clone()));
        }

        let write = self.store.write()?;

        store::write_counter(&write, MOVE_SEQUENCE, id.0)?;
        store::bind(&write, &preview.to_root.id, &record.to_directory)?;
        write.open(&JOURNAL)?.insert(id.0, &record)?;
        {
            let mut pending = write.open(&PENDING)?;

            pending.insert((record.journal.from_root.as_str(), id.0), &PendingMove)?;
            pending.insert((record.journal.to_root.as_str(), id.0), &PendingMove)?;
        }

        write.commit()?;

        self.finish_move(&mut record)
    }

    pub fn organize_journal(&self) -> Result<Vec<OrganizeJournal>, OrganizeError> {
        let read = self.store.read()?;
        let Some(table) = read.open_if_exists(&JOURNAL)? else {
            return Ok(Vec::new());
        };

        Ok(table
            .range(..)?
            .map(|row| row.map(|(_, record)| record.journal))
            .collect::<Result<_, _>>()?)
    }

    pub fn resume_organize(&self, id: JournalId) -> Result<OrganizeJournal, OrganizeError> {
        let _guard = self.mutation.lock();
        let mut record = self.journal_record(id)?;

        match record.journal.state {
            JournalState::Pending | JournalState::UndoPending => self.finish_move(&mut record),
            _ => Ok(record.journal),
        }
    }

    pub fn undo_organize(&self, id: JournalId) -> Result<OrganizeJournal, OrganizeError> {
        let _guard = self.mutation.lock();
        let mut record = self.journal_record(id)?;

        match record.journal.state {
            JournalState::UndoPending => return self.finish_move(&mut record),
            JournalState::Undone => return Ok(record.journal),
            JournalState::Applied => {}
            _ => return Err(journal_state(&record)),
        }

        let read = self.store.read()?;

        check_pending_root(&read, &record.journal.from_root)?;
        check_pending_root(&read, &record.journal.to_root)?;

        let previous = store::required(&read, &record.journal.file)?;

        if previous.file.root != record.journal.to_root || previous.file.path != record.journal.to {
            return Err(OrganizeError::StaleFile(record.journal.file));
        }

        let from = checked_path(
            &record.from_directory.clone().into_path(),
            &record.journal.from,
            false,
        )?;
        let to = checked_path(
            &record.to_directory.clone().into_path(),
            &record.journal.to,
            false,
        )?;

        if inspect_file(&from)?.is_some() {
            return Err(OrganizeError::DestinationExists(from));
        }

        ensure_untracked(
            &read,
            &record.journal.from_root,
            &record.journal.from,
            &record.journal.file,
        )?;

        if inspect_file(&to)? != record.applied_fingerprint {
            return Err(OrganizeError::StaleFile(record.journal.file));
        }

        verify(&to, record.journal.blake3)?;

        record.journal.state = JournalState::UndoPending;

        let write = self.store.write()?;

        write.open(&JOURNAL)?.insert(id.0, &record)?;
        {
            let mut pending = write.open(&PENDING)?;

            pending.insert((record.journal.from_root.as_str(), id.0), &PendingMove)?;
            pending.insert((record.journal.to_root.as_str(), id.0), &PendingMove)?;
        }
        write.commit()?;

        self.finish_move(&mut record)
    }

    pub fn cancel_organize(&self, id: JournalId) -> Result<OrganizeJournal, OrganizeError> {
        let _guard = self.mutation.lock();
        let mut record = self.journal_record(id)?;

        if !matches!(
            record.journal.state,
            JournalState::Pending | JournalState::UndoPending
        ) {
            return Err(journal_state(&record));
        }

        let direction = record.direction()?;
        let source = direction.source(false)?;
        let target = direction.target(false)?;

        if inspect_file(&source)? != Some(direction.expected_source) {
            return Err(OrganizeError::StaleFile(record.journal.file));
        }

        let expected_target = record
            .copied
            .as_ref()
            .map_or(direction.expected_source, |copy| copy.fingerprint);

        if inspect_file(&target)? == Some(expected_target) {
            return Err(journal_state(&record));
        }

        if let Some(copy) = record.copied.take() {
            let staging = copy.staging.into_path();

            if inspect_file(&staging)? == Some(copy.fingerprint) {
                remove(&staging)?;
            }
        }

        record.journal.state = if direction.undo {
            JournalState::Applied
        } else {
            JournalState::Cancelled
        };

        let write = self.store.write()?;

        write.open(&JOURNAL)?.insert(id.0, &record)?;
        remove_pending(&write, &record)?;
        write.commit()?;

        Ok(record.journal)
    }

    fn check_preview(
        &self,
        read: &ReadTransaction,
        preview: &OrganizePreview,
    ) -> Result<(), OrganizeError> {
        check_root(read, &preview.from_root)?;
        check_root(read, &preview.to_root)?;

        if preview.from_root.id == preview.to_root.id
            && preview.from_root.directory != preview.to_root.directory
        {
            return Err(LibraryError::RootBinding {
                root: preview.from_root.id.clone(),
                directory: preview.from_root.directory.clone(),
            }
            .into());
        }

        let file = store::required(read, &preview.file)?.file;

        if file.fingerprint != preview.expected
            || file.root != preview.from_root.id
            || file.path != preview.from
            || usable_title(&file)? != &preview.title
        {
            return Err(OrganizeError::StaleFile(preview.file.clone()));
        }

        let source = checked_path(&preview.from_root.directory, &preview.from, false)?;
        let target = checked_path(&preview.to_root.directory, &preview.to, false)?;

        if source == target {
            return Err(OrganizeError::SameDestination);
        }

        if inspect_file(&source)? != Some(preview.expected) {
            return Err(OrganizeError::StaleFile(preview.file.clone()));
        }

        if inspect_file(&target)?.is_some() {
            return Err(OrganizeError::DestinationExists(target));
        }

        ensure_untracked(read, &preview.to_root.id, &preview.to, &preview.file)
    }

    fn journal_record(&self, id: JournalId) -> Result<JournalRecord, OrganizeError> {
        let read = self.store.read()?;
        let Some(table) = read.open_if_exists(&JOURNAL)? else {
            return Err(OrganizeError::UnknownJournal(id));
        };

        table.get(id.0)?.ok_or(OrganizeError::UnknownJournal(id))
    }

    fn finish_move(&self, record: &mut JournalRecord) -> Result<OrganizeJournal, OrganizeError> {
        let direction = record.direction()?;
        let source = direction.source(false)?;
        let target = direction.target(true)?;
        let read = self.store.read()?;
        let previous = store::required(&read, &record.journal.file)?;

        if previous.file.root != direction.from_root || previous.file.path != direction.from {
            return Err(OrganizeError::StaleFile(record.journal.file.clone()));
        }

        ensure_untracked(
            &read,
            &direction.to_root,
            &direction.to,
            &record.journal.file,
        )?;

        let fingerprint = self.transfer(record, &direction, &source, &target)?;

        let mut next = previous.clone();
        let folder = direction
            .to
            .as_path()
            .parent()
            .unwrap_or_else(|| Path::new(""));

        next.file.parsed = FolderContext::parse(folder).release(
            &direction
                .to
                .as_path()
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
        next.stamp.group = group_key(&next.file.parsed);
        next.file.root = direction.to_root;
        next.file.path = direction.to;
        next.file.fingerprint = fingerprint;
        record.journal.state = if direction.undo {
            JournalState::Undone
        } else {
            JournalState::Applied
        };
        record.applied_fingerprint = Some(fingerprint);
        record.copied = None;

        let write = self.store.write()?;

        store::save(&write, Some(&previous), &next)?;
        write.open(&JOURNAL)?.insert(record.journal.id.0, record)?;
        remove_pending(&write, record)?;
        write.commit()?;

        let id = record.journal.file.clone();

        self.files_changed(&record.journal.from_root, vec![id.clone()]);

        if record.journal.from_root != record.journal.to_root {
            self.files_changed(&record.journal.to_root, vec![id]);
        }

        Ok(record.journal.clone())
    }

    fn transfer(
        &self,
        record: &mut JournalRecord,
        direction: &Direction,
        source: &Path,
        target: &Path,
    ) -> Result<FileFingerprint, OrganizeError> {
        let source_present = inspect_file(source)?;
        let target_present = inspect_file(target)?;

        if source_present.is_some_and(|fingerprint| fingerprint != direction.expected_source) {
            return Err(OrganizeError::StaleFile(record.journal.file.clone()));
        }

        if target_present.is_none() {
            if source_present.is_none() {
                return Err(OrganizeError::MoveMissing {
                    from: source.to_owned(),
                    to: target.to_owned(),
                });
            }

            self.publish(record, source, target)?;
        }

        let expected = record
            .copied
            .as_ref()
            .map_or(direction.expected_source, |copy| copy.fingerprint);

        if inspect_file(target)? != Some(expected) {
            return Err(OrganizeError::DestinationExists(target.to_owned()));
        }

        verify(target, record.journal.blake3)?;

        if source_present.is_some() {
            verify(source, record.journal.blake3)?;

            if inspect_file(source)? != Some(direction.expected_source) {
                return Err(OrganizeError::StaleFile(record.journal.file.clone()));
            }

            flush_directory(target.parent().unwrap_or(target))?;
            remove(source)?;
        }

        flush_directory(source.parent().unwrap_or(source))?;

        Ok(expected)
    }

    fn publish(
        &self,
        record: &mut JournalRecord,
        source: &Path,
        target: &Path,
    ) -> Result<(), OrganizeError> {
        if record.copied.is_none() {
            match fs::hard_link(source, target) {
                Ok(()) => return Ok(()),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported
                    ) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(OrganizeError::DestinationExists(target.to_owned()));
                }
                Err(source_error) => {
                    return Err(OrganizeError::Link {
                        from: source.to_owned(),
                        to: target.to_owned(),
                        source: source_error,
                    });
                }
            }

            let directory = target.parent().unwrap_or(target);

            self.stage_copy(record, source, directory)?;
        }

        let Some(copy) = &record.copied else {
            return Err(journal_state(record));
        };
        let staging = copy.staging.clone().into_path();

        if inspect_file(&staging)? != Some(copy.fingerprint) {
            return Err(OrganizeError::MoveMissing {
                from: staging,
                to: target.to_owned(),
            });
        }

        let staging =
            TempPath::try_from_path(staging).map_err(|source| OrganizeError::Publish {
                path: target.to_owned(),
                source,
            })?;

        match staging.persist_noclobber(target) {
            Ok(()) => Ok(()),
            Err(error) => {
                let is_collision = error.error.kind() == io::ErrorKind::AlreadyExists;
                let _ = error.path.keep();

                if is_collision {
                    Err(OrganizeError::DestinationExists(target.to_owned()))
                } else {
                    Err(OrganizeError::Publish {
                        path: target.to_owned(),
                        source: error.error,
                    })
                }
            }
        }
    }

    fn stage_copy(
        &self,
        record: &mut JournalRecord,
        source: &Path,
        directory: &Path,
    ) -> Result<(), OrganizeError> {
        let mut original = File::open(source).map_err(|error| OrganizeError::Open {
            path: source.to_owned(),
            source: error,
        })?;
        let mut staging = Builder::new()
            .prefix(".akaru-move-")
            .tempfile_in(directory)
            .map_err(|source| OrganizeError::Stage {
                directory: directory.to_owned(),
                source,
            })?;

        let stage_path = staging.path().to_owned();

        io::copy(&mut original, &mut staging).map_err(|error| OrganizeError::Copy {
            from: source.to_owned(),
            to: stage_path.clone(),
            source: error,
        })?;
        preserve_metadata(&original, staging.as_file(), &stage_path)?;
        staging
            .as_file()
            .sync_all()
            .map_err(|source| OrganizeError::Sync {
                path: stage_path.clone(),
                source,
            })?;
        verify(&stage_path, record.journal.blake3)?;

        let fingerprint =
            FileFingerprint::read(&stage_path).map_err(|source| OrganizeError::Inspect {
                path: stage_path.clone(),
                source,
            })?;
        let write = self.store.write()?;

        record.copied = Some(PreparedCopy {
            staging: NativePath::new(&stage_path),
            fingerprint,
        });

        write.open(&JOURNAL)?.insert(record.journal.id.0, record)?;

        let (_, path) = staging.keep().map_err(|error| OrganizeError::Publish {
            path: stage_path,
            source: error.error,
        })?;

        flush_directory(directory)?;
        if let Err(error) = write.commit() {
            remove(&path)?;

            return Err(error.into());
        }

        Ok(())
    }
}

fn remove_pending(
    write: &akaru_store::WriteTransaction,
    record: &JournalRecord,
) -> Result<(), StoreError> {
    let mut pending = write.open(&PENDING)?;
    let id = record.journal.id.0;

    pending.remove((record.journal.from_root.as_str(), id))?;
    pending.remove((record.journal.to_root.as_str(), id))?;

    Ok(())
}

fn ensure_untracked(
    read: &ReadTransaction,
    root: &LibraryRootId,
    path: &RelativePath,
    id: &LocalFileId,
) -> Result<(), OrganizeError> {
    if let Some(existing) = store::at_path(read, root, path)?.filter(|existing| existing != id) {
        return Err(OrganizeError::DestinationTracked(existing));
    }

    Ok(())
}

fn usable_title(file: &LocalFile) -> Result<&TitleKey, OrganizeError> {
    file.assignment
        .title()
        .filter(|_| matches!(file.state, FileState::Active | FileState::Locked))
        .ok_or_else(|| OrganizeError::Unassigned(file.id.clone()))
}

struct Direction {
    undo: bool,
    from_root: LibraryRootId,
    from_directory: PathBuf,
    from: RelativePath,
    to_root: LibraryRootId,
    to_directory: PathBuf,
    to: RelativePath,
    expected_source: FileFingerprint,
}

impl Direction {
    fn source(&self, create: bool) -> Result<PathBuf, OrganizeError> {
        checked_path(&self.from_directory, &self.from, create)
    }

    fn target(&self, create: bool) -> Result<PathBuf, OrganizeError> {
        checked_path(&self.to_directory, &self.to, create)
    }
}

impl JournalRecord {
    fn direction(&self) -> Result<Direction, OrganizeError> {
        let undo = self.journal.state == JournalState::UndoPending;
        let mut direction = Direction {
            undo,
            from_root: self.journal.from_root.clone(),
            from_directory: self.from_directory.clone().into_path(),
            from: self.journal.from.clone(),
            to_root: self.journal.to_root.clone(),
            to_directory: self.to_directory.clone().into_path(),
            to: self.journal.to.clone(),
            expected_source: self.source_fingerprint,
        };

        if undo {
            std::mem::swap(&mut direction.from_root, &mut direction.to_root);
            std::mem::swap(&mut direction.from_directory, &mut direction.to_directory);
            std::mem::swap(&mut direction.from, &mut direction.to);
            direction.expected_source = self
                .applied_fingerprint
                .ok_or_else(|| journal_state(self))?;
        }

        Ok(direction)
    }
}

fn journal_state(record: &JournalRecord) -> OrganizeError {
    OrganizeError::JournalState {
        id: record.journal.id,
        state: record.journal.state,
    }
}

fn checked_path(
    root: &Path,
    relative: &RelativePath,
    create: bool,
) -> Result<PathBuf, OrganizeError> {
    let mut path = root
        .canonicalize()
        .map_err(|source| OrganizeError::Inspect {
            path: root.to_owned(),
            source,
        })?;

    if !path.is_dir() {
        return Err(OrganizeError::NotDirectory(path));
    }

    let mut components = relative.as_path().components().peekable();

    while let Some(part) = components.next() {
        path.push(part);

        if components.peek().is_none() {
            break;
        }

        match metadata(&path)? {
            Some(data) if !data.is_dir() => return Err(OrganizeError::NotDirectory(path)),
            Some(_) => {}
            None if create => {
                fs::create_dir(&path).map_err(|source| OrganizeError::CreateDirectory {
                    path: path.clone(),
                    source,
                })?;

                let parent = path.parent().unwrap_or(root);

                flush_directory(parent)?;
            }
            None => {}
        }
    }

    Ok(path)
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, OrganizeError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => Err(OrganizeError::SymbolicLink(path.to_owned())),
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(OrganizeError::Inspect {
            path: path.to_owned(),
            source,
        }),
    }
}

fn inspect_file(path: &Path) -> Result<Option<FileFingerprint>, OrganizeError> {
    let Some(data) = metadata(path)? else {
        return Ok(None);
    };

    if !data.is_file() {
        return Err(OrganizeError::NotRegularFile(path.to_owned()));
    }

    Ok(Some(FileFingerprint::from_metadata(&data).map_err(
        |source| OrganizeError::Inspect {
            path: path.to_owned(),
            source,
        },
    )?))
}

fn hash(path: &Path) -> Result<[u8; 32], OrganizeError> {
    let file = File::open(path).map_err(|source| OrganizeError::Open {
        path: path.to_owned(),
        source,
    })?;
    let mut hasher = blake3::Hasher::new();

    hasher
        .update_reader(file)
        .map_err(|source| OrganizeError::Hash {
            path: path.to_owned(),
            source,
        })?;

    Ok(*hasher.finalize().as_bytes())
}

fn verify(path: &Path, expected: [u8; 32]) -> Result<(), OrganizeError> {
    let actual = hash(path)?;

    if actual != expected {
        return Err(OrganizeError::Verification {
            path: path.to_owned(),
            expected,
            actual,
        });
    }

    Ok(())
}

fn preserve_metadata(source: &File, staging: &File, path: &Path) -> Result<(), OrganizeError> {
    let preserve = || {
        let metadata = source.metadata()?;

        staging.set_times(FileTimes::new().set_modified(metadata.modified()?))?;
        staging.set_permissions(metadata.permissions())
    };

    preserve().map_err(|source| OrganizeError::PreserveMetadata {
        path: path.to_owned(),
        source,
    })
}

fn flush_directory(path: &Path) -> Result<(), OrganizeError> {
    #[cfg(unix)]
    {
        File::open(path)
            .and_then(|directory| directory.sync_all())
            .map_err(|source| OrganizeError::Sync {
                path: path.to_owned(),
                source,
            })?;
    }

    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

fn remove(path: &Path) -> Result<(), OrganizeError> {
    fs::remove_file(path).map_err(|source| OrganizeError::Remove {
        path: path.to_owned(),
        source,
    })
}
