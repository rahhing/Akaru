#[macro_use]
mod wire;

mod catalog;
mod ids;
mod language;
mod time;
mod title;

pub use catalog::{
    ArtworkSet, Availability, CreditlessKind, DebridProvider, Episode, EpisodeLayout, EpisodeRef,
    IdLinks, LocalizedTitle, Season, SeasonMetadata, Title, TitleKind, TitleNames,
};
pub use ids::{
    AniDbId, AniListId, CustomItemId, DebridItemRef, ExtensionId, HubId, ImdbId, LibraryId,
    LinkDeviceId, LocalFileId, MalId, OnlineEpisodeRef, PeerFileRef, PersonKey, PluginId,
    PluginPageId, ProfileId, ServerId, ServerItemId, SpecialCode, TmdbKey, TmdbKind,
    TorrentCandidateId, TvdbId, VersionId,
};
pub use language::{InvalidLanguageCode, LanguageCode};
pub use time::{MediaDuration, Timestamp};
pub use title::{ServerBackend, TitleKey, UnknownDiscriminant};
