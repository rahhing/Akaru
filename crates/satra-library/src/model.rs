use std::{
    ffi::OsString,
    fs::Metadata,
    io,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

use satra_parse::habari;
use satra_types::{EpisodeRef, LocalFileId, Timestamp, TitleKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(transparent)]
pub struct LibraryRootId(String);

impl LibraryRootId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for LibraryRootId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryRoot {
    pub id: LibraryRootId,
    pub directory: PathBuf,
}

impl LibraryRoot {
    pub fn new(id: LibraryRootId, directory: impl Into<PathBuf>) -> Self {
        Self {
            id,
            directory: directory.into(),
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "NativePath", into = "NativePath")]
pub struct RelativePath(PathBuf);

impl RelativePath {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, InvalidRelativePath> {
        let path = path.into();

        if path.as_os_str().is_empty()
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(InvalidRelativePath(path));
        }

        Ok(Self(path.components().collect()))
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
#[error("invalid relative file path {0:?}")]
pub struct InvalidRelativePath(pub PathBuf);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct NativePath(pub Vec<u8>);

impl NativePath {
    #[cfg(unix)]
    pub(crate) fn new(path: &Path) -> Self {
        use std::os::unix::ffi::OsStrExt;

        Self(path.as_os_str().as_bytes().to_vec())
    }

    #[cfg(windows)]
    pub(crate) fn new(path: &Path) -> Self {
        use std::os::windows::ffi::OsStrExt;

        Self(
            path.as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect(),
        )
    }

    #[cfg(not(any(unix, windows)))]
    pub(crate) fn new(path: &Path) -> Self {
        Self(path.to_string_lossy().as_bytes().to_vec())
    }

    #[cfg(unix)]
    pub(crate) fn into_path(self) -> PathBuf {
        use std::os::unix::ffi::OsStringExt;

        OsString::from_vec(self.0).into()
    }

    #[cfg(windows)]
    pub(crate) fn into_path(self) -> PathBuf {
        use std::os::windows::ffi::OsStringExt;

        let characters: Vec<_> = self
            .0
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();

        OsString::from_wide(&characters).into()
    }

    #[cfg(not(any(unix, windows)))]
    pub(crate) fn into_path(self) -> PathBuf {
        OsString::from(String::from_utf8_lossy(&self.0).into_owned()).into()
    }
}

impl From<RelativePath> for NativePath {
    fn from(path: RelativePath) -> Self {
        Self::new(path.as_path())
    }
}

impl TryFrom<NativePath> for RelativePath {
    type Error = InvalidRelativePath;

    fn try_from(path: NativePath) -> Result<Self, Self::Error> {
        Self::new(path.into_path())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileIdentity {
    pub device: u64,
    pub file: u64,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileFingerprint {
    pub size: u64,
    pub modified_unix_nanos: i128,
    pub identity: Option<FileIdentity>,
}

impl FileFingerprint {
    pub fn read(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_metadata(&std::fs::metadata(path)?)
    }

    pub(crate) fn from_metadata(metadata: &Metadata) -> io::Result<Self> {
        let modified_unix_nanos = match metadata.modified()?.duration_since(UNIX_EPOCH) {
            Ok(duration) => duration.as_nanos() as i128,
            Err(error) => -(error.duration().as_nanos() as i128),
        };

        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;

            Some(FileIdentity {
                device: metadata.dev(),
                file: metadata.ino(),
            })
        };
        #[cfg(not(unix))]
        let identity = None;

        Ok(Self {
            size: metadata.len(),
            modified_unix_nanos,
            identity,
        })
    }

    pub(crate) fn update_hash(self, hash: &mut blake3::Hasher) {
        hash.update(&self.size.to_le_bytes());
        hash.update(&self.modified_unix_nanos.to_le_bytes());

        if let Some(identity) = self.identity {
            hash.update(&[1]);
            hash.update(&identity.device.to_le_bytes());
            hash.update(&identity.file.to_le_bytes());
        } else {
            hash.update(&[0]);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ParsedRelease {
    pub file: habari::Metadata,
    pub folders: Vec<habari::Metadata>,
    pub title: String,
    pub season: Option<u32>,
    pub part: Option<u32>,
    pub year: Option<u32>,
    pub episode_tokens: Vec<String>,
    pub episode_marker: EpisodeMarker,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum EpisodeMarker {
    #[default]
    Regular,
    Special,
    Ova,
    Oad,
    Opening,
    Ending,
    Movie,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "Vec<EpisodeRef>", into = "Vec<EpisodeRef>")]
pub struct EpisodeSpan(Vec<EpisodeRef>);

impl EpisodeSpan {
    pub fn single(episode: EpisodeRef) -> Self {
        Self(vec![episode])
    }

    pub fn as_slice(&self) -> &[EpisodeRef] {
        &self.0
    }
}

impl TryFrom<Vec<EpisodeRef>> for EpisodeSpan {
    type Error = InvalidEpisodeSpan;

    fn try_from(episodes: Vec<EpisodeRef>) -> Result<Self, Self::Error> {
        if episodes.is_empty() {
            return Err(InvalidEpisodeSpan);
        }

        Ok(Self(episodes))
    }
}

impl From<EpisodeSpan> for Vec<EpisodeRef> {
    fn from(span: EpisodeSpan) -> Self {
        span.0
    }
}

#[derive(Debug, thiserror::Error)]
#[error("an episode span needs at least one episode")]
pub struct InvalidEpisodeSpan;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocalFile {
    pub id: LocalFileId,
    pub root: LibraryRootId,
    pub path: RelativePath,
    pub fingerprint: FileFingerprint,
    pub parsed: ParsedRelease,
    pub assignment: Assignment,
    pub state: FileState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxItem {
    pub file: LocalFile,
    pub candidates: Vec<ScoredCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FileState {
    Active,
    Locked,
    Ignored,
    Missing { since: Timestamp },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FileStateKind {
    Active,
    Locked,
    Ignored,
    Missing,
}

impl FileState {
    pub fn kind(self) -> FileStateKind {
        match self {
            Self::Active => FileStateKind::Active,
            Self::Locked => FileStateKind::Locked,
            Self::Ignored => FileStateKind::Ignored,
            Self::Missing { .. } => FileStateKind::Missing,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchTier {
    Automatic,
    Review,
    Unmatched,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Assignment {
    Unmatched {
        reason: UnmatchedReason,
    },
    NeedsReview {
        candidates: Vec<ScoredCandidate>,
        reason: ReviewReason,
    },
    Matched {
        title: TitleKey,
        episodes: EpisodeSpan,
        provenance: MatchProvenance,
    },
}

impl Assignment {
    pub fn tier(&self) -> MatchTier {
        match self {
            Self::Matched { .. } => MatchTier::Automatic,
            Self::NeedsReview { .. } => MatchTier::Review,
            Self::Unmatched { .. } => MatchTier::Unmatched,
        }
    }

    pub fn title(&self) -> Option<&TitleKey> {
        match self {
            Self::Matched { title, .. } => Some(title),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum UnmatchedReason {
    NoTitle,
    NoCandidates,
    BelowThreshold,
    Ignored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ReviewReason {
    LowConfidence,
    ConflictingEvidence,
    FolderConflict,
    MissingEpisode,
    InvalidEpisodeNumber,
    EpisodeOutsideLayout,
    CrossTitleSpan,
    AmbiguousNumbering,
    InvalidHint(HintSource),
    AmbiguousHint(HintSource),
    UnresolvedHint(HintSource),
    RuleEpisode(MatchRuleId),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MatchProvenance {
    Automatic {
        score: MatchScore,
        breakdown: ScoreBreakdown,
        rules_version: u32,
    },
    Hint {
        source: HintSource,
    },
    Rule {
        rule: MatchRuleId,
    },
    Manual {
        decided_at: Timestamp,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum HintSource {
    Download,
    FolderPin,
    Nfo,
    PlexMatch,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct MatchRuleId(pub u64);

pub type MatchScore = i16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum TitleMatch {
    DiceMedium,
    DiceHigh,
    TokenMedium,
    TokenHigh,
    TokenSubset,
    TokenPerfect,
    Normalized,
    Exact,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScoreBreakdown {
    pub matched_alias: String,
    pub title_match: TitleMatch,
    pub title: MatchScore,
    pub season: MatchScore,
    pub part: MatchScore,
    pub year: MatchScore,
    pub format: MatchScore,
    pub folder_consensus: MatchScore,
}

impl ScoreBreakdown {
    pub fn total(&self) -> MatchScore {
        self.title + self.season + self.part + self.year + self.format + self.folder_consensus
    }

    pub(crate) fn contradictory(&self) -> bool {
        self.season < 0 || self.part < 0 || self.year < 0 || self.format < 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScoredCandidate {
    pub title: TitleKey,
    pub score: MatchScore,
    pub breakdown: ScoreBreakdown,
}
