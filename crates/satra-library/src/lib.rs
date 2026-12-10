mod discovery;
mod engine;
mod episode;
mod hints;
mod matching;
mod model;
mod organize;
mod release;
mod rules;
mod store;
mod watch;

pub use crate::{
    engine::{Library, LibraryError, LibraryEvent, ReviewAction, ScanMode, ScanReport},
    episode::{EpisodeMetadata, EpisodeNumbering, NoEpisodeMetadata},
    matching::{
        Candidate, CandidateFormat, CandidateIndex, CandidateRelation, CandidateSource,
        RelationKind,
    },
    model::{
        Assignment, EpisodeMarker, EpisodeSpan, FileFingerprint, FileIdentity, FileState,
        FileStateKind, HintSource, InboxItem, InvalidEpisodeSpan, InvalidRelativePath, LibraryRoot,
        LibraryRootId, LocalFile, MatchProvenance, MatchRuleId, MatchScore, MatchTier,
        ParsedRelease, RelativePath, ReviewReason, ScoreBreakdown, ScoredCandidate, TitleMatch,
        UnmatchedReason,
    },
    organize::{
        JournalId, JournalState, OrganizeError, OrganizeJournal, OrganizePreview, OrganizeTemplate,
    },
    rules::{EpisodeFormula, MatchRule, RuleAction, RuleTarget},
    watch::{PollingReason, RootWatch, WatchMode, WatchSettings},
};
