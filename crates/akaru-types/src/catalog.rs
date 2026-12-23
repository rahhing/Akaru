use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    AniDbId, AniListId, DebridItemRef, ExtensionId, ImdbId, LanguageCode, LinkDeviceId,
    LocalFileId, MalId, MediaDuration, OnlineEpisodeRef, PeerFileRef, ServerId, ServerItemId,
    SpecialCode, TitleKey, TmdbKey, TorrentCandidateId, TvdbId, VersionId,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Title {
    pub key: TitleKey,
    pub links: IdLinks,
    pub kind: TitleKind,
    pub titles: TitleNames,
    pub artwork: ArtworkSet,
    pub episodes: EpisodeLayout,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct IdLinks {
    pub anilist: Option<AniListId>,
    pub mal: Option<MalId>,
    pub anidb: Option<AniDbId>,
    pub tvdb: Option<TvdbId>,
    pub tmdb: Option<TmdbKey>,
    pub imdb: Option<ImdbId>,
    #[serde(skip)]
    pub plex_show_key: Option<String>,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum TitleKind {
        Anime = "anime",
        Show = "show",
        Movie = "movie",
        Manga = "manga",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TitleNames {
    pub primary: String,
    pub original: Option<String>,
    pub localized: Vec<LocalizedTitle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocalizedTitle {
    pub language: LanguageCode,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ArtworkSet {
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct EpisodeLayout {
    pub seasons: Vec<Season>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Season {
    pub number: u32,
    pub name: Option<String>,
    pub episodes: Vec<Episode>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SeasonMetadata {
    pub title: Option<String>,
    pub overview: Option<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub year: Option<u16>,
    pub air_date: Option<String>,
    pub episode_count: Option<u32>,
}

impl SeasonMetadata {
    pub fn has_art(&self) -> bool {
        self.poster.as_deref().is_some_and(|s| !s.is_empty())
            || self.backdrop.as_deref().is_some_and(|s| !s.is_empty())
    }

    pub fn has_details(&self) -> bool {
        self.has_art()
            || self.overview.as_deref().is_some_and(|s| !s.is_empty())
            || self.title.as_deref().is_some_and(|s| !s.is_empty())
            || self.year.is_some()
            || self.air_date.as_deref().is_some_and(|s| !s.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Episode {
    pub reference: EpisodeRef,
    pub title: Option<String>,
    pub synopsis: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<MediaDuration>,
    pub availability: Vec<Availability>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum EpisodeRef {
    Main { number: u32 },
    Special { code: SpecialCode },
    Creditless { kind: CreditlessKind, index: u32 },
    Movie,
}

tagged_serde! {
    EpisodeRef,
    "main" => Main { number },
    "special" => Special { code },
    "creditless" => Creditless { kind, index },
    "movie" => Movie,
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum CreditlessKind {
        Opening = "opening",
        Ending = "ending",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum DebridProvider {
        TorBox = "torbox",
        RealDebrid = "real-debrid",
        AllDebrid = "all-debrid",
        Premiumize = "premiumize",
    }
}

impl DebridProvider {
    pub const fn name(self) -> &'static str {
        match self {
            Self::TorBox => "TorBox",
            Self::RealDebrid => "Real-Debrid",
            Self::AllDebrid => "AllDebrid",
            Self::Premiumize => "Premiumize",
        }
    }
}

impl fmt::Display for DebridProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Availability {
    LocalFile(LocalFileId),
    ServerItem {
        server: ServerId,
        item: ServerItemId,
        version: Option<VersionId>,
    },
    DebridCached {
        provider: DebridProvider,
        item: DebridItemRef,
    },
    TorrentCandidate(TorrentCandidateId),
    Online {
        provider: ExtensionId,
        episode: OnlineEpisodeRef,
    },
    Peer {
        device: LinkDeviceId,
        file: PeerFileRef,
    },
}

tagged_serde! {
    Availability,
    "local-file" => LocalFile(id),
    "server-item" => ServerItem { server, item, version },
    "debrid-cached" => DebridCached { provider, item },
    "torrent-candidate" => TorrentCandidate(id),
    "online" => Online { provider, episode },
    "peer" => Peer { device, file },
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEBRID_TAGS: [(DebridProvider, &str); 4] = [
        (DebridProvider::TorBox, "torbox"),
        (DebridProvider::RealDebrid, "real-debrid"),
        (DebridProvider::AllDebrid, "all-debrid"),
        (DebridProvider::Premiumize, "premiumize"),
    ];

    #[test]
    fn every_debrid_provider_is_stored_by_its_tag() {
        assert_eq!(
            DEBRID_TAGS.map(|(provider, _)| provider),
            DebridProvider::ALL
        );

        for (provider, tag) in DEBRID_TAGS {
            let stored = postcard::to_allocvec(&provider).unwrap();

            assert_eq!(postcard::from_bytes::<&str>(&stored), Ok(tag));
            assert_eq!(
                postcard::from_bytes::<DebridProvider>(&stored),
                Ok(provider)
            );
        }
    }

    #[test]
    fn catalog_variants_round_trip_with_string_tags() {
        let episode = EpisodeRef::Creditless {
            kind: CreditlessKind::Opening,
            index: 2,
        };
        let encoded = postcard::to_allocvec(&episode).unwrap();
        let decoded = postcard::from_bytes::<EpisodeRef>(&encoded).unwrap();
        let movie = postcard::to_allocvec(&EpisodeRef::Movie).unwrap();

        assert_eq!(decoded, episode);
        assert!(encoded.starts_with(b"\x0acreditless\x07opening"));
        assert_eq!(
            postcard::from_bytes::<EpisodeRef>(&movie),
            Ok(EpisodeRef::Movie)
        );
        assert!(postcard::from_bytes::<EpisodeRef>(b"\x07unknown").is_err());
    }
}
