use std::collections::{BTreeMap, BTreeSet};

use akaru_types::{
    AniListId, CreditlessKind, EpisodeRef, IdLinks, MediaDuration, SpecialCode, TvdbId,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnimeQuery {
    pub id: AniListId,
    pub links: IdLinks,
    pub titles: BTreeMap<String, String>,
    pub movie: bool,
    pub episode_count: Option<u32>,
    pub aired_episode_count: Option<u32>,
    pub banner: Option<String>,
    pub relations: Vec<AnimeRelation>,
    pub parent: Option<ParentMetadata>,
    pub filler_slug: Option<String>,
    pub filler_offset: u32,
}

impl AnimeQuery {
    pub fn new(id: AniListId) -> Self {
        Self {
            id,
            links: IdLinks::default(),
            titles: BTreeMap::new(),
            movie: false,
            episode_count: None,
            aired_episode_count: None,
            banner: None,
            relations: Vec::new(),
            parent: None,
            filler_slug: None,
            filler_offset: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnimeRelation {
    pub id: AniListId,
    pub kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ParentMetadata {
    pub id: AniListId,
    pub special_offset: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnimeMetadata {
    pub id: AniListId,
    pub titles: BTreeMap<String, String>,
    pub links: IdLinks,
    pub catalog_ids: BTreeMap<String, String>,
    pub episodes: BTreeMap<String, EpisodeMetadata>,
    pub movie: bool,
    pub episode_count: u32,
    pub special_count: u32,
    pub aired_episode_count: Option<u32>,
    pub offset: u32,
    pub discrepancy: CountDiscrepancy,
    pub banner: Option<String>,
    pub relations: Vec<AnimeRelation>,
    pub people: Vec<MetadataPerson>,
    special_slots: u32,
}

akaru_types::stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum CountDiscrepancy {
        #[default]
        None = "none",
        AniListCountsEpisodeZero = "anilist_counts_episode_zero",
        AniListCountsSpecials = "anilist_counts_specials",
        AniDbHasMore = "anidb_has_more",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct EpisodeMetadata {
    pub title: Option<String>,
    pub air_date: Option<String>,
    pub duration: Option<MediaDuration>,
    pub image: Option<String>,
    pub image_origin: Option<ArtworkOrigin>,
    pub summary: Option<String>,
    pub overview: Option<String>,
    pub anidb_episode_id: Option<u32>,
    pub tvdb_episode_id: Option<u32>,
    pub absolute_number: Option<u32>,
    pub series: BTreeSet<SeriesCoordinate>,
    pub progress: Option<u32>,
    pub filler: Option<FillerKind>,
    pub markers: Vec<Marker>,
    pub borrowed_from: Option<(AniListId, String)>,
}

akaru_types::stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ArtworkOrigin {
        AniZip = "anizip",
        Tmdb = "tmdb",
        Banner = "banner",
        Provider = "provider",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SeriesCoordinate {
    Tvdb {
        id: TvdbId,
        season: u16,
        number: u16,
    },
    Tmdb {
        id: u32,
        season: u16,
        number: u16,
    },
}

akaru_types::tagged_serde! {
    SeriesCoordinate,
    "tvdb" => Tvdb { id, season, number },
    "tmdb" => Tmdb { id, season, number },
}

akaru_types::stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FillerKind {
        MangaCanon = "manga_canon",
        AnimeCanon = "anime_canon",
        Mixed = "mixed",
        Filler = "filler",
    }
}

akaru_types::stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MarkerKind {
        Opening = "opening",
        Ending = "ending",
        MixedOpening = "mixed_opening",
        MixedEnding = "mixed_ending",
        Recap = "recap",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Marker {
    pub kind: MarkerKind,
    pub start: MediaDuration,
    pub end: MediaDuration,
    pub episode_length: Option<MediaDuration>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MetadataPerson {
    pub tmdb_id: u32,
    pub name: String,
    pub role: String,
    pub image: Option<String>,
}

impl AnimeMetadata {
    pub fn from_query(query: &AnimeQuery) -> Self {
        let mut links = query.links.clone();

        links.anilist = Some(query.id);

        Self {
            id: query.id,
            titles: query.titles.clone(),
            links,
            catalog_ids: BTreeMap::new(),
            episodes: BTreeMap::new(),
            movie: query.movie,
            episode_count: 0,
            special_count: 0,
            aired_episode_count: query.aired_episode_count,
            offset: 0,
            discrepancy: CountDiscrepancy::None,
            banner: query.banner.clone(),
            relations: query.relations.clone(),
            people: Vec::new(),
            special_slots: 0,
        }
    }

    pub fn episode_ref(&self, code: &str) -> Option<EpisodeRef> {
        self.episodes.get(code)?;
        Some(episode_ref(self.movie, code))
    }

    pub fn anilist_slot(&self, code: &str) -> Option<u32> {
        let reference = self.episode_ref(code)?;

        match reference {
            EpisodeRef::Main { .. } | EpisodeRef::Movie => self.episodes[code].progress,
            EpisodeRef::Special { .. }
                if self.discrepancy == CountDiscrepancy::AniListCountsEpisodeZero
                    && code == "S1" =>
            {
                Some(1)
            }
            EpisodeRef::Special { .. }
                if self.discrepancy == CountDiscrepancy::AniListCountsSpecials =>
            {
                let index = code.strip_prefix('S')?.parse::<u32>().ok()?;
                let list_count = self.episode_count.saturating_add(self.special_slots);

                (index > 0 && index <= self.special_slots).then(|| list_count - (index - 1))
            }
            _ => None,
        }
    }

    pub fn normalize(&mut self, query: &AnimeQuery) {
        let numbered = self
            .episodes
            .keys()
            .filter(|code| code.parse::<u32>().is_ok_and(|number| number > 0))
            .count() as u32;

        self.episode_count = self.episode_count.max(numbered);
        if self.episode_count == 0 {
            self.episode_count = query
                .episode_count
                .or(query.aired_episode_count)
                .unwrap_or(u32::from(query.movie));
        }

        self.special_count = self.special_count.max(
            self.episodes
                .keys()
                .filter(|code| {
                    code.strip_prefix('S')
                        .is_some_and(|number| number.parse::<u32>().is_ok())
                })
                .count() as u32,
        );
        self.offset = self
            .episodes
            .get("1")
            .and_then(|episode| episode.absolute_number)
            .unwrap_or_default()
            .saturating_sub(1);

        let list_count = query.episode_count.or(query.aired_episode_count);

        self.discrepancy = match list_count {
            Some(count) if !self.movie && count < self.episode_count => {
                CountDiscrepancy::AniDbHasMore
            }
            Some(count)
                if !self.movie
                    && count.saturating_sub(self.episode_count) == 1
                    && (self.episodes.contains_key("S1") || self.episodes.contains_key("0")) =>
            {
                CountDiscrepancy::AniListCountsEpisodeZero
            }
            Some(count)
                if !self.movie
                    && count.saturating_sub(self.episode_count) > 1
                    && self.episodes.contains_key("S1")
                    && self.episodes.contains_key("S2") =>
            {
                CountDiscrepancy::AniListCountsSpecials
            }
            _ => CountDiscrepancy::None,
        };
        self.special_slots = list_count
            .unwrap_or(self.episode_count)
            .saturating_sub(self.episode_count);

        for number in 1..=self.episode_count.min(100_000) {
            self.episodes.entry(number.to_string()).or_default();
        }

        if self.discrepancy == CountDiscrepancy::AniListCountsEpisodeZero
            && !self.episodes.contains_key("0")
            && let Some(episode) = self.episodes.get("S1").cloned()
        {
            self.episodes.insert("0".to_owned(), episode);
        }

        for (code, episode) in &mut self.episodes {
            episode.progress = match episode_ref(self.movie, code) {
                EpisodeRef::Main { number: 0 }
                    if self.discrepancy != CountDiscrepancy::AniListCountsEpisodeZero =>
                {
                    None
                }
                EpisodeRef::Main { number } => Some(number.saturating_add(u32::from(
                    self.discrepancy == CountDiscrepancy::AniListCountsEpisodeZero,
                ))),
                EpisodeRef::Movie => Some(1),
                _ => None,
            };

            if let EpisodeRef::Main { number } = episode_ref(self.movie, code) {
                episode.absolute_number = episode
                    .absolute_number
                    .or_else(|| number.checked_add(self.offset));
            }
        }
    }

    pub(crate) fn apply_banner(&mut self) {
        for episode in self.episodes.values_mut() {
            if episode.image.is_none() {
                episode.image.clone_from(&self.banner);
                episode.image_origin = self.banner.as_ref().map(|_| ArtworkOrigin::Banner);
            } else if episode.image_origin.is_none() {
                episode.image_origin = Some(ArtworkOrigin::Provider);
            }
        }
    }
}

fn episode_ref(movie: bool, code: &str) -> EpisodeRef {
    if movie && code == "1" {
        return EpisodeRef::Movie;
    }
    if let Ok(number) = code.parse() {
        return EpisodeRef::Main { number };
    }
    if let Some(index) = code.strip_prefix("OP").and_then(|index| index.parse().ok()) {
        return EpisodeRef::Creditless {
            kind: CreditlessKind::Opening,
            index,
        };
    }
    if let Some(index) = code.strip_prefix("ED").and_then(|index| index.parse().ok()) {
        return EpisodeRef::Creditless {
            kind: CreditlessKind::Ending,
            index,
        };
    }

    EpisodeRef::Special {
        code: SpecialCode::new(code),
    }
}
