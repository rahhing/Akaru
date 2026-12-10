use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum CatalogId {
    AniDb(u32),
    AniList(u32),
    MyAnimeList(u32),
    TvdbSeries(u32),
    TvdbMovie(u32),
    TmdbSeries(u32),
    TmdbMovie(u32),
    Imdb(String),
    Kitsu(u32),
    AnimePlanet(String),
    AnimeNewsNetwork(u32),
    AniSearch(u32),
    LiveChart(u32),
    Simkl(u32),
    AnimeCountdown(u32),
    Notify(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum EntryKind {
    #[default]
    Unknown,
    Tv,
    Ona,
    Ova,
    Movie,
    Special,
    Music,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Entry {
    pub ids: Vec<CatalogId>,
    pub kind: EntryKind,
    pub tvdb_season: Option<u16>,
    pub tmdb_season: Option<u16>,
}

impl Entry {
    pub fn anidb(&self) -> Option<u32> {
        self.ids.iter().find_map(|id| match id {
            CatalogId::AniDb(id) => Some(*id),
            _ => None,
        })
    }

    fn has_season(&self) -> bool {
        self.tvdb_season.is_some() || self.tmdb_season.is_some()
    }

    fn regular(&self) -> bool {
        matches!(
            self.kind,
            EntryKind::Tv | EntryKind::Ona | EntryKind::Unknown
        ) && self.tvdb_season != Some(0)
            && self.tmdb_season != Some(0)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum SeriesId {
    Tvdb(u32),
    Tmdb(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnimeEpisode {
    pub anidb: u32,
    pub season: u16,
    pub number: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SeriesEpisode {
    pub series: SeriesId,
    pub season: u16,
    pub number: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum EpisodeRuleKind {
    Explicit {
        from: u16,
        to: u16,
    },
    Range {
        start: u16,
        end: Option<u16>,
        offset: i32,
    },
    SeasonDefault {
        offset: i32,
    },
    CrossIdOffset {
        offset: i32,
    },
}

impl EpisodeRuleKind {
    fn priority(self) -> u8 {
        match self {
            Self::Explicit { .. } => 0,
            Self::Range { .. } => 1,
            Self::SeasonDefault { .. } => 2,
            Self::CrossIdOffset { .. } => 3,
        }
    }

    fn to_anidb(self, number: u16) -> Option<u16> {
        match self {
            Self::Explicit { from, to } => (number == to && to > 0).then_some(from),
            Self::Range { start, end, offset } => {
                let from = u16::try_from(i32::from(number).checked_sub(offset)?).ok()?;

                (from > 0 && from >= start && end.is_none_or(|end| from <= end)).then_some(from)
            }
            Self::SeasonDefault { offset } | Self::CrossIdOffset { offset } => {
                let from = u16::try_from(i32::from(number).checked_sub(offset)?).ok()?;

                (from > 0).then_some(from)
            }
        }
    }

    fn to_series(self, number: u16) -> Option<u16> {
        let candidate = match self {
            Self::Explicit { to, .. } => to,
            Self::Range { offset, .. }
            | Self::SeasonDefault { offset }
            | Self::CrossIdOffset { offset } => {
                u16::try_from(i32::from(number).checked_add(offset)?).ok()?
            }
        };

        (candidate > 0 && self.to_anidb(candidate) == Some(number)).then_some(candidate)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct EpisodeRule {
    pub series: SeriesId,
    pub series_season: u16,
    pub anidb: u32,
    pub anidb_season: u16,
    pub kind: EpisodeRuleKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpisodeMatch {
    pub anime: AnimeEpisode,
    pub series: SeriesEpisode,
    pub rule: EpisodeRuleKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Dataset {
    entries: Vec<Entry>,
    rules: Vec<EpisodeRule>,
}

impl Dataset {
    pub fn new(mut entries: Vec<Entry>, mut rules: Vec<EpisodeRule>) -> Self {
        for entry in &mut entries {
            entry.ids.sort_unstable();
            entry.ids.dedup();
        }

        entries.retain(|entry| !entry.ids.is_empty());
        entries.sort_unstable();
        entries.dedup();
        rules.sort_unstable();
        rules.dedup();

        Self { entries, rules }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn rules(&self) -> &[EpisodeRule] {
        &self.rules
    }

    pub fn index(self) -> Index {
        Index::new(self)
    }
}

pub struct Index {
    dataset: Dataset,
    aliases: BTreeMap<CatalogId, Vec<usize>>,
    by_series: BTreeMap<(SeriesId, u16), Vec<usize>>,
    by_anidb: BTreeMap<u32, Vec<usize>>,
}

#[derive(Clone, Debug, Default)]
pub struct CatalogQuery {
    pub movie: bool,
    pub hama_anidb: Option<u32>,
    pub tvdb: Option<u32>,
    pub tmdb: Option<u32>,
    pub imdb: Option<String>,
    pub season: Option<u16>,
    pub episode: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressScope {
    Mapped,
    Season,
    Show,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution<'a> {
    pub entry: Option<&'a Entry>,
    pub episode: Option<EpisodeMatch>,
    pub progress_scope: Option<ProgressScope>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BestMatch {
    Absent,
    Unique(EpisodeMatch),
    Ambiguous,
}

impl Index {
    fn new(dataset: Dataset) -> Self {
        let mut aliases = BTreeMap::<_, Vec<_>>::new();
        let mut by_series = BTreeMap::<_, Vec<_>>::new();
        let mut by_anidb = BTreeMap::<_, Vec<_>>::new();

        for (index, entry) in dataset.entries.iter().enumerate() {
            for id in &entry.ids {
                aliases.entry(id.clone()).or_default().push(index);
            }
        }
        for (index, rule) in dataset.rules.iter().enumerate() {
            by_series
                .entry((rule.series, rule.series_season))
                .or_default()
                .push(index);
            by_anidb.entry(rule.anidb).or_default().push(index);
        }

        Self {
            dataset,
            aliases,
            by_series,
            by_anidb,
        }
    }

    pub fn lookup(&self, id: &CatalogId) -> impl Iterator<Item = &Entry> + '_ {
        self.aliases
            .get(id)
            .into_iter()
            .flatten()
            .map(|&index| &self.dataset.entries[index])
    }

    fn series_rules(&self, series: SeriesId, season: u16) -> impl Iterator<Item = &EpisodeRule> {
        self.by_series
            .get(&(series, season))
            .into_iter()
            .flatten()
            .map(|&index| &self.dataset.rules[index])
    }

    fn episode_match(&self, episode: SeriesEpisode) -> BestMatch {
        if episode.number == 0 {
            return BestMatch::Absent;
        }

        let mut best = None::<EpisodeMatch>;
        let mut ambiguous = false;

        for rule in self.series_rules(episode.series, episode.season) {
            let Some(number) = rule.kind.to_anidb(episode.number) else {
                continue;
            };
            let candidate = EpisodeMatch {
                anime: AnimeEpisode {
                    anidb: rule.anidb,
                    season: rule.anidb_season,
                    number,
                },
                series: episode,
                rule: rule.kind,
            };

            match best {
                Some(best) if candidate.rule.priority() > best.rule.priority() => {}
                Some(best) if candidate.rule.priority() == best.rule.priority() => {
                    ambiguous |= candidate.anime != best.anime;
                }
                _ => {
                    best = Some(candidate);
                    ambiguous = false;
                }
            }
        }

        match (best, ambiguous) {
            (Some(_), true) => BestMatch::Ambiguous,
            (Some(best), false) => BestMatch::Unique(best),
            _ => BestMatch::Absent,
        }
    }

    pub fn to_anime_episode(&self, episode: SeriesEpisode) -> Option<EpisodeMatch> {
        match self.episode_match(episode) {
            BestMatch::Unique(result) => Some(result),
            _ => None,
        }
    }

    pub fn to_series_episodes(&self, anime: AnimeEpisode) -> BTreeSet<SeriesEpisode> {
        let rules = self.by_anidb.get(&anime.anidb).into_iter().flatten();
        let mut matches = BTreeMap::<(SeriesId, u16), (u8, BTreeSet<SeriesEpisode>)>::new();

        for rule in rules.map(|&index| self.dataset.rules[index]) {
            if rule.anidb_season != anime.season {
                continue;
            }

            let Some(number) = rule.kind.to_series(anime.number) else {
                continue;
            };
            let episode = SeriesEpisode {
                series: rule.series,
                season: rule.series_season,
                number,
            };

            if self
                .to_anime_episode(episode)
                .is_none_or(|found| found.anime != anime)
            {
                continue;
            }

            let priority = rule.kind.priority();
            let entry = matches
                .entry((episode.series, episode.season))
                .or_insert_with(|| (priority, BTreeSet::new()));

            if priority < entry.0 {
                *entry = (priority, BTreeSet::new());
            }
            if priority == entry.0 {
                entry.1.insert(episode);
            }
        }

        matches
            .into_values()
            .flat_map(|(_, episodes)| episodes)
            .collect()
    }

    fn series(query: &CatalogQuery) -> impl Iterator<Item = SeriesId> {
        [
            query.tvdb.map(SeriesId::Tvdb),
            query.tmdb.map(SeriesId::Tmdb),
        ]
        .into_iter()
        .flatten()
    }

    fn candidates(&self, query: &CatalogQuery) -> Vec<&Entry> {
        let hama = query
            .hama_anidb
            .filter(|_| query.movie || matches!(query.season, None | Some(1)))
            .map(CatalogId::AniDb);
        let tvdb = query
            .tvdb
            .filter(|_| !query.movie)
            .map(CatalogId::TvdbSeries);
        let tmdb = query.tmdb.map(if query.movie {
            CatalogId::TmdbMovie
        } else {
            CatalogId::TmdbSeries
        });
        let imdb = query.imdb.clone().map(CatalogId::Imdb);

        [hama, tvdb, tmdb, imdb]
            .iter()
            .flatten()
            .find_map(|id| {
                let entries: Vec<_> = self.lookup(id).collect();

                (!entries.is_empty()).then_some(entries)
            })
            .unwrap_or_default()
    }

    pub fn resolve(&self, query: &CatalogQuery) -> Resolution<'_> {
        let candidates = self.candidates(query);

        if query.movie {
            let entry = candidates
                .iter()
                .copied()
                .find(|entry| entry.kind == EntryKind::Movie)
                .or_else(|| candidates.first().copied());

            return Resolution {
                entry,
                ..Resolution::default()
            };
        }

        if let (Some(season), Some(number)) = (query.season, query.episode) {
            let mut ambiguous = false;

            for series in Self::series(query) {
                match self.episode_match(SeriesEpisode {
                    series,
                    season,
                    number,
                }) {
                    BestMatch::Absent => {}
                    BestMatch::Ambiguous => ambiguous = true,
                    BestMatch::Unique(episode) => {
                        let entry = (episode.anime.season != 0)
                            .then(|| self.lookup(&CatalogId::AniDb(episode.anime.anidb)).next())
                            .flatten();

                        return Resolution {
                            entry,
                            episode: Some(episode),
                            progress_scope: (entry.is_some() && season > 0)
                                .then_some(ProgressScope::Mapped),
                        };
                    }
                }
            }

            if ambiguous {
                return Resolution::default();
            }
        }

        if query.episode.is_none() {
            for series in Self::series(query) {
                let mapped = self.anime_for_series(series, query.season);

                if !mapped.is_empty() {
                    let entry = if mapped.len() == 1 {
                        self.lookup(&CatalogId::AniDb(*mapped.first().expect("single ID")))
                            .next()
                    } else {
                        None
                    };

                    return Resolution {
                        entry,
                        ..Resolution::default()
                    };
                }
            }
        }

        self.resolve_fallback(query, &candidates)
    }

    pub fn anime_for_series(&self, series: SeriesId, season: Option<u16>) -> BTreeSet<u32> {
        match season {
            Some(season) => self
                .series_rules(series, season)
                .map(|rule| rule.anidb)
                .collect(),
            None => self
                .by_series
                .range((series, 0)..=(series, u16::MAX))
                .flat_map(|(_, indices)| indices)
                .map(|&index| self.dataset.rules[index].anidb)
                .collect(),
        }
    }

    fn resolve_fallback<'a>(
        &self,
        query: &CatalogQuery,
        candidates: &[&'a Entry],
    ) -> Resolution<'a> {
        let hama = query
            .hama_anidb
            .filter(|_| matches!(query.season, None | Some(1)));
        let direct = candidates
            .iter()
            .copied()
            .find(|entry| hama.is_some() && entry.anidb() == hama);
        let season = query.season;
        let season_match = |entry: &Entry| {
            season.is_some() && (entry.tvdb_season == season || entry.tmdb_season == season)
        };
        let exact = candidates.iter().copied().find(|entry| season_match(entry));
        let eligible = || {
            candidates
                .iter()
                .copied()
                .filter(|entry| season.is_none() || (season != Some(0) && !entry.has_season()))
        };

        let entry = direct
            .or(exact)
            .or_else(|| eligible().find(|entry| entry.regular()))
            .or_else(|| eligible().find(|entry| entry.kind != EntryKind::Movie))
            .or_else(|| eligible().next());
        let progress_scope = entry
            .filter(|_| season.is_some_and(|season| season > 0))
            .and_then(|entry| {
                if entry.has_season() {
                    (season_match(entry) && entry.regular()).then_some(ProgressScope::Season)
                } else {
                    let mut regular = candidates.iter().copied().filter(|entry| entry.regular());

                    (regular.next() == Some(entry) && regular.next().is_none())
                        .then_some(ProgressScope::Show)
                }
            });

        Resolution {
            entry,
            progress_scope,
            ..Resolution::default()
        }
    }
}
