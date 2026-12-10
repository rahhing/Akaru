use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use satra_ids::CatalogId;
use satra_parse::scanner_utils::normalize_title;
use satra_types::TitleKey;

use crate::model::{
    EpisodeMarker, MatchScore, ParsedRelease, ScoreBreakdown, ScoredCandidate, TitleMatch,
};

pub(crate) const RULES_VERSION: u32 = 1;
pub(crate) const REVIEW_THRESHOLD: MatchScore = 6;
const AUTOMATIC_THRESHOLD: MatchScore = 14;
const AUTOMATIC_MARGIN: MatchScore = 3;
const REVIEW_CANDIDATES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CandidateFormat {
    #[default]
    Unknown,
    Tv,
    Ona,
    Ova,
    Special,
    Movie,
    Music,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationKind {
    Prequel,
    Sequel,
    SideStory,
    Alternative,
    Parent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateRelation {
    pub kind: RelationKind,
    pub title: TitleKey,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub key: TitleKey,
    pub name: String,
    pub aliases: Vec<String>,
    pub ids: Vec<CatalogId>,
    pub format: CandidateFormat,
    pub season: Option<u32>,
    pub part: Option<u32>,
    pub year: Option<u32>,
    pub episode_count: Option<u32>,
    pub relations: Vec<CandidateRelation>,
}

impl Candidate {
    pub fn new(key: TitleKey, name: impl Into<String>) -> Self {
        Self {
            key,
            name: name.into(),
            aliases: Vec::new(),
            ids: Vec::new(),
            format: CandidateFormat::Unknown,
            season: None,
            part: None,
            year: None,
            episode_count: None,
            relations: Vec::new(),
        }
    }
}

pub trait CandidateSource {
    fn candidates(&self) -> impl IntoIterator<Item = Candidate>;
}

impl CandidateSource for Vec<Candidate> {
    fn candidates(&self) -> impl IntoIterator<Item = Candidate> {
        self.iter().cloned()
    }
}

#[derive(Default)]
pub struct CandidateIndex {
    titles: BTreeMap<TitleKey, IndexedCandidate>,
    tokens: HashMap<String, Vec<TitleKey>>,
    trigrams: HashMap<[char; 3], Vec<TitleKey>>,
    ids: BTreeMap<CatalogId, BTreeSet<TitleKey>>,
}

impl CandidateIndex {
    pub fn from_source(source: &impl CandidateSource) -> Self {
        source.candidates().into_iter().collect()
    }

    pub fn get(&self, title: &TitleKey) -> Option<&Candidate> {
        self.titles.get(title).map(|indexed| &indexed.candidate)
    }

    pub(crate) fn by_id(&self, id: &CatalogId) -> impl Iterator<Item = &TitleKey> {
        self.ids.get(id).into_iter().flatten()
    }

    pub(crate) fn rank(&self, release: &ParsedRelease) -> Vec<ScoredCandidate> {
        let query = Name::new(&release.title);

        if query.terms.is_empty() {
            return Vec::new();
        }

        let mut keys: BTreeSet<&TitleKey> = query
            .terms
            .iter()
            .filter_map(|token| self.tokens.get(token))
            .flatten()
            .collect();

        if query.terms.len() == 1 || keys.is_empty() {
            for gram in trigrams(&query.normalized) {
                if let Some(matches) = self.trigrams.get(&gram) {
                    keys.extend(matches);
                }
            }
        }

        let mut ranked: Vec<_> = keys
            .into_iter()
            .filter_map(|key| self.titles[key].score(release, &query))
            .collect();

        ranked.sort_unstable_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then(left.title.cmp(&right.title))
        });
        ranked.truncate(REVIEW_CANDIDATES);

        ranked
    }

    pub(crate) fn sequel(&self, title: &TitleKey) -> Result<Option<TitleKey>, ()> {
        let mut sequels = self
            .get(title)
            .into_iter()
            .flat_map(|candidate| candidate.relations.iter())
            .filter(|relation| relation.kind == RelationKind::Sequel)
            .map(|relation| &relation.title);

        let first = sequels.next();

        if sequels.any(|title| Some(title) != first) {
            return Err(());
        }

        Ok(first.cloned())
    }
}

impl FromIterator<Candidate> for CandidateIndex {
    fn from_iter<T: IntoIterator<Item = Candidate>>(titles: T) -> Self {
        let mut unique = BTreeMap::<TitleKey, Candidate>::new();

        for candidate in titles {
            let key = candidate.key.clone();

            if let Some(existing) = unique.get_mut(&key) {
                merge(existing, candidate);
            } else {
                unique.insert(key, candidate);
            }
        }

        let mut index = Self::default();

        for (_, candidate) in unique {
            index.insert(candidate);
        }

        index
    }
}

fn merge(existing: &mut Candidate, candidate: Candidate) {
    existing.aliases.push(candidate.name);
    existing.aliases.extend(candidate.aliases);
    existing.ids.extend(candidate.ids);
    existing.relations.extend(candidate.relations);
    existing.season = existing.season.or(candidate.season);
    existing.part = existing.part.or(candidate.part);
    existing.year = existing.year.or(candidate.year);
    existing.episode_count = existing.episode_count.or(candidate.episode_count);

    if existing.format == CandidateFormat::Unknown {
        existing.format = candidate.format;
    }
}

impl CandidateIndex {
    fn insert(&mut self, candidate: Candidate) {
        let key = &candidate.key;
        let mut names = vec![Name::new(&candidate.name)];

        names.extend(candidate.aliases.iter().map(|name| Name::new(name)));

        let terms: HashSet<_> = names.iter().flat_map(|name| name.terms.iter()).collect();

        for token in terms {
            self.tokens
                .entry(token.clone())
                .or_default()
                .push(key.clone());
        }

        let grams: HashSet<_> = names
            .iter()
            .flat_map(|name| trigrams(&name.normalized))
            .collect();

        for gram in grams {
            self.trigrams.entry(gram).or_default().push(key.clone());
        }

        for id in &candidate.ids {
            self.ids.entry(id.clone()).or_default().insert(key.clone());
        }

        self.titles
            .insert(key.clone(), IndexedCandidate::new(candidate, names));
    }
}

struct IndexedCandidate {
    candidate: Candidate,
    names: Vec<Name>,
    season: Option<u32>,
    part: Option<u32>,
    year: Option<u32>,
}

impl IndexedCandidate {
    fn new(candidate: Candidate, names: Vec<Name>) -> Self {
        let main = normalize_title(&candidate.name);
        let season = candidate.season.or_else(|| u32::try_from(main.season).ok());
        let part = candidate.part.or_else(|| u32::try_from(main.part).ok());
        let year = candidate.year.or_else(|| u32::try_from(main.year).ok());

        Self {
            candidate,
            names,
            season,
            part,
            year,
        }
    }

    fn score(&self, release: &ParsedRelease, query: &Name) -> Option<ScoredCandidate> {
        let (alias, title_match, title) = self
            .names
            .iter()
            .filter_map(|name| similarity(query, name).map(|(kind, score)| (name, kind, score)))
            .max_by(|left, right| left.2.cmp(&right.2).then(left.1.cmp(&right.1)))?;

        let breakdown = ScoreBreakdown {
            matched_alias: alias.original.clone(),
            title_match,
            title,
            season: season_score(
                release.season,
                self.season
                    .filter(|_| release.season.is_some() || self.names[0].exact != query.exact),
            ),
            part: match (release.part, self.part) {
                (Some(left), Some(right)) if left == right => 3,
                (Some(_), _) | (None, Some(2..)) => -5,
                _ => 0,
            },
            year: match (release.year, self.year) {
                (Some(left), Some(right)) if left == right => 4,
                (Some(left), Some(right)) if left.abs_diff(right) == 1 => 2,
                (Some(_), Some(_)) => -10,
                _ => 0,
            },
            format: format_score(release, self.candidate.format),
            folder_consensus: 0,
        };

        Some(ScoredCandidate {
            title: self.candidate.key.clone(),
            score: breakdown.total(),
            breakdown,
        })
    }
}

fn season_score(file: Option<u32>, candidate: Option<u32>) -> MatchScore {
    match (file, candidate) {
        (Some(0), Some(2..)) => -8,
        (Some(0), _) => 0,
        (Some(left), Some(right)) if left == right => 5,
        (Some(_), Some(_)) | (None, Some(2..)) => -8,
        (Some(2..), None) => -3,
        _ => 0,
    }
}

fn format_score(release: &ParsedRelease, candidate: CandidateFormat) -> MatchScore {
    let expected = match release.episode_marker {
        EpisodeMarker::Regular if !release.episode_tokens.is_empty() => {
            return if candidate == CandidateFormat::Movie {
                -5
            } else {
                0
            };
        }
        EpisodeMarker::Special if release.season != Some(0) => Some(CandidateFormat::Special),
        EpisodeMarker::Ova | EpisodeMarker::Oad => Some(CandidateFormat::Ova),
        EpisodeMarker::Movie => Some(CandidateFormat::Movie),
        _ => None,
    };

    match expected {
        Some(expected) if candidate == expected => 5,
        Some(_) if candidate != CandidateFormat::Unknown => -5,
        _ => 0,
    }
}

pub(crate) fn confident(ranked: &[ScoredCandidate]) -> Option<&ScoredCandidate> {
    let best = ranked.first()?;

    (best.score >= AUTOMATIC_THRESHOLD
        && best.breakdown.title_match >= TitleMatch::Normalized
        && !best.breakdown.contradictory()
        && ranked
            .get(1)
            .is_none_or(|next| best.score - next.score >= AUTOMATIC_MARGIN))
    .then_some(best)
}

struct Name {
    original: String,
    exact: String,
    normalized: String,
    terms: BTreeSet<String>,
    bigrams: BTreeMap<[char; 2], usize>,
}

impl Name {
    fn new(original: &str) -> Self {
        let exact = original.trim().to_lowercase();
        let features = normalize_title(original);

        let normalized = if original.chars().any(|char| {
            char.is_alphabetic() && !char.is_ascii() && !matches!(char, 'ō' | 'ū' | 'Ō' | 'Ū')
        }) {
            exact
                .split(|char: char| !char.is_alphanumeric())
                .filter(|term| !term.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            features.normalized
        };
        let terms = normalized.split_whitespace().map(str::to_owned).collect();
        let mut bigrams = BTreeMap::new();

        for gram in grams::<2>(&normalized) {
            *bigrams.entry(gram).or_default() += 1;
        }

        Self {
            original: original.to_owned(),
            exact,
            normalized,
            terms,
            bigrams,
        }
    }
}

fn trigrams(text: &str) -> impl Iterator<Item = [char; 3]> {
    grams::<3>(text)
}

fn grams<const N: usize>(text: &str) -> impl Iterator<Item = [char; N]> {
    let characters: Vec<_> = text.chars().collect();
    let size = characters.len().saturating_sub(N - 1);

    (0..size).map(move |start| std::array::from_fn(|offset| characters[start + offset]))
}

fn similarity(query: &Name, candidate: &Name) -> Option<(TitleMatch, MatchScore)> {
    if query.exact == candidate.exact {
        let score = if query.exact.chars().count() < 4 {
            10
        } else {
            15
        };

        return Some((TitleMatch::Exact, score));
    }

    if query.normalized == candidate.normalized {
        let score = if query.normalized.chars().count() < 4 {
            9
        } else {
            14
        };

        return Some((TitleMatch::Normalized, score));
    }

    let common = query.terms.intersection(&candidate.terms).count();
    let largest = query.terms.len().max(candidate.terms.len());

    if common == largest {
        return Some((TitleMatch::TokenPerfect, 12));
    }

    if common > 0 && common == query.terms.len().min(candidate.terms.len()) {
        return Some((TitleMatch::TokenSubset, 10));
    }

    if common * 10 >= largest * 9 {
        return Some((TitleMatch::TokenHigh, 8));
    }

    if common * 10 >= largest * 7 {
        return Some((TitleMatch::TokenMedium, 5));
    }

    let total = query
        .bigrams
        .values()
        .chain(candidate.bigrams.values())
        .sum::<usize>();
    let common: usize = query
        .bigrams
        .iter()
        .filter_map(|(gram, count)| candidate.bigrams.get(gram).map(|other| other.min(count)))
        .sum();

    if total > 0 && common * 20 >= total * 9 {
        return Some((TitleMatch::DiceHigh, 6));
    }

    (total > 0 && common * 20 >= total * 8).then_some((TitleMatch::DiceMedium, 3))
}
