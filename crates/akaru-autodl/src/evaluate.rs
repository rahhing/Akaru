use std::{cmp::Reverse, collections::BTreeSet};

use akaru_types::{EpisodeRef, Timestamp};

use crate::{
    Condition, ConditionMode, Decision, EpisodeSelection, EvaluationContext, Filters, MatchHint,
    MatchedEpisodes, Release, Rule, ScoringProfile, TitleComparison,
};

pub fn evaluate(
    rule: &Rule,
    profile: Option<&ScoringProfile>,
    releases: &[Release],
    context: EvaluationContext,
) -> Vec<Decision> {
    let mut decisions: Vec<_> = releases
        .iter()
        .filter_map(|release| {
            if !rule
                .aliases
                .iter()
                .chain(std::iter::once(&rule.name))
                .any(|title| title_matches(title, &release.title, rule.comparison))
                || (!rule.providers.is_empty() && !rule.providers.contains(&release.provider))
                || !passes(&rule.filters, release)
            {
                return None;
            }

            let episodes = selected(rule, release, context)?;
            let score = profile.map_or(Some(0), |profile| score(profile, release))?;
            let airing = match (&episodes, context.next_episode) {
                (
                    MatchedEpisodes::Single {
                        episode: EpisodeRef::Main { number },
                        ..
                    },
                    Some(next),
                ) if *number == next => context.aired_at,
                _ => None,
            };
            let delay = profile.map_or(0, |profile| i64::from(profile.delay_minutes) * 60_000);
            let start = airing.unwrap_or(context.now).unix_millis();

            Some(Decision {
                release: release.clone(),
                hint: MatchHint {
                    title: rule.title.clone(),
                    episodes,
                },
                score,
                ready_at: Timestamp::from_unix_millis(start.saturating_add(delay)),
            })
        })
        .collect();

    decisions.sort_by_key(|decision| {
        (
            Reverse(decision.score),
            Reverse(decision.release.seeders),
            decision.release.provider.clone(),
            decision.release.name.clone(),
        )
    });

    decisions
}

pub fn title_matches(title: &str, release: &str, comparison: TitleComparison) -> bool {
    let title = normalize(title);
    let release = normalize(release);

    if title.is_empty() || release.is_empty() {
        return false;
    }

    match comparison {
        TitleComparison::Contains => format!(" {release} ").contains(&format!(" {title} ")),
        TitleComparison::Likely if title == release => true,
        TitleComparison::Likely => {
            let expected: BTreeSet<_> = title.split_whitespace().collect();
            let found: BTreeSet<_> = release.split_whitespace().collect();

            let shared = expected.intersection(&found).count();

            shared >= 2
                && shared * 20 >= (expected.len() + found.len()) * 8
                && expected
                    .iter()
                    .filter(|word| word.chars().all(char::is_numeric))
                    .eq(found
                        .iter()
                        .filter(|word| word.chars().all(char::is_numeric)))
        }
    }
}

fn normalize(value: &str) -> String {
    value
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn passes(filters: &Filters, release: &Release) -> bool {
    let name = release.name.to_lowercase();

    (filters.groups.is_empty()
        || filters
            .groups
            .iter()
            .any(|group| same_group(group, release)))
        && (filters.resolutions.is_empty()
            || release
                .resolution
                .is_some_and(|resolution| filters.resolutions.contains(&resolution)))
        && filters
            .terms
            .iter()
            .all(|term| name.contains(&term.to_lowercase()))
        && filters
            .excluded_terms
            .iter()
            .all(|term| !name.contains(&term.to_lowercase()))
        && filters
            .min_seeders
            .is_none_or(|minimum| release.seeders.is_some_and(|n| n >= minimum))
        && filters
            .min_bytes
            .is_none_or(|minimum| release.bytes.is_some_and(|n| n >= minimum))
        && filters
            .max_bytes
            .is_none_or(|maximum| release.bytes.is_some_and(|n| n <= maximum))
}

fn same_group(group: &str, release: &Release) -> bool {
    group.to_lowercase() == release.group.to_lowercase()
}

fn score(profile: &ScoringProfile, release: &Release) -> Option<i32> {
    let mut score = 0i32;

    for condition in &profile.conditions {
        let matched = match &condition.condition {
            Condition::Group(group) => same_group(group, release),
            Condition::Resolution(resolution) => release.resolution == Some(*resolution),
            Condition::Term(term) => release.name.to_lowercase().contains(&term.to_lowercase()),
            Condition::Seeders(minimum) => release.seeders.is_some_and(|n| n >= *minimum),
            Condition::MinBytes(minimum) => release.bytes.is_some_and(|n| n >= *minimum),
            Condition::MaxBytes(maximum) => release.bytes.is_some_and(|n| n <= *maximum),
            Condition::Provider(id) => release.provider == *id,
            Condition::Batch => release.batch,
        };

        match (condition.mode, matched) {
            (ConditionMode::Required, false) | (ConditionMode::Blocking, true) => return None,
            (ConditionMode::Score | ConditionMode::Required, true) => {
                score = score.saturating_add(condition.points);
            }
            _ => {}
        }
    }

    (score >= profile.minimum_score).then_some(score)
}

fn selected(rule: &Rule, release: &Release, context: EvaluationContext) -> Option<MatchedEpisodes> {
    if rule.episodes == EpisodeSelection::Movie {
        return (!release.batch).then_some(MatchedEpisodes::Single {
            episode: EpisodeRef::Movie,
            release_number: None,
        });
    }

    if release.batch {
        if !matches!(
            rule.episodes,
            EpisodeSelection::Any | EpisodeSelection::Batches | EpisodeSelection::Range { .. }
        ) {
            return None;
        }

        let (first, last) = match rule.episodes {
            EpisodeSelection::Range { first, last } => (
                Some(first),
                Some(context.episode_count.map_or(last, |total| total.min(last))),
            ),
            _ => (None, context.episode_count),
        };

        if matches!((first, last), (Some(first), Some(last)) if first > last) {
            return None;
        }
        if let [start, end] = release.episodes.as_slice() {
            let (start, end) = (
                i64::from(*start) + i64::from(rule.offset),
                i64::from(*end) + i64::from(rule.offset),
            );

            if last.is_some_and(|last| start > i64::from(last))
                || end < i64::from(first.unwrap_or_default())
            {
                return None;
            }
        }

        return Some(MatchedEpisodes::Batch {
            offset: rule.offset,
            first,
            last,
        });
    }

    let [raw] = release.episodes.as_slice() else {
        return None;
    };
    let number = raw.checked_add_signed(rule.offset)?;
    let matches = match rule.episodes {
        EpisodeSelection::Any => true,
        EpisodeSelection::Next => {
            context.next_episode == Some(number)
                && context
                    .aired_at
                    .is_none_or(|aired_at| aired_at <= context.now)
        }
        EpisodeSelection::Exact(wanted) => number == wanted,
        EpisodeSelection::Range { first, last } => (first..=last).contains(&number),
        EpisodeSelection::Batches | EpisodeSelection::Movie => false,
    };

    (matches && context.episode_count.is_none_or(|last| number <= last)).then_some(
        MatchedEpisodes::Single {
            episode: EpisodeRef::Main { number },
            release_number: Some(*raw),
        },
    )
}

pub fn file_episode(
    episodes: &MatchedEpisodes,
    filename: &str,
    only_video: bool,
) -> Option<EpisodeRef> {
    let parsed = akaru_parse::habari::parse(filename);
    let number = match parsed.episode_number.as_slice() {
        [number] => number.parse::<u32>().ok(),
        _ => None,
    };

    match episodes {
        MatchedEpisodes::Single {
            episode,
            release_number,
        } if (only_video && (number.is_none() || *episode == EpisodeRef::Movie))
            || (release_number.is_some() && *release_number == number) =>
        {
            Some(episode.clone())
        }
        MatchedEpisodes::Batch {
            offset,
            first,
            last,
        } => {
            let number = number?.checked_add_signed(*offset)?;

            (first.is_none_or(|first| number >= first) && last.is_none_or(|last| number <= last))
                .then_some(EpisodeRef::Main { number })
        }
        _ => None,
    }
}
