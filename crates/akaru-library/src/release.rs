use std::{path::Path, sync::LazyLock};

use akaru_parse::{
    habari::{self, Metadata},
    scanner_utils::{extract_part_number, extract_season_number, extract_year},
};
use regex::Regex;

use crate::model::{EpisodeMarker, ParsedRelease};

static SEASON_EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Za-z0-9])s([0-9]{1,3})[ ._-]*e([0-9]+(?:\.[0-9]+)?)(?:[ ._]*(?:-\s*e?|e)([0-9]+(?:\.[0-9]+)?))?").unwrap()
});
static EPISODE_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:e(?:p(?:isode)?)?[ ._-]*)?([0-9]+(?:\.[0-9]+)?)(?:[ ._]*[-~][ ._]*e?([0-9]+(?:\.[0-9]+)?))?(?:v[0-9]+)?(?:$|[ ._\[(])").unwrap()
});
static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Za-z0-9])(ncop|nced|op|ed|ova|oad|oav|sp|special|creditless[ ._-]+opening|creditless[ ._-]+ending|opening|ending)[ ._-]*([0-9]+(?:\.[0-9]+)?)?(?:$|[^A-Za-z0-9])").unwrap()
});
static SEASON_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:season|series|s)[ ._-]*([0-9]+)|([0-9]+)(?:st|nd|rd|th)[ ._-]+season)(?:$|[ ._()\[])").unwrap()
});
static YEAR_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:[. _-]+|^)(?:\(([12][0-9]{3})\)|([12][0-9]{3}))$").unwrap()
});
static COMPACT_COORDINATES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Za-z0-9])s([0-9]{1,3})[ ._-]*p([0-9]{1,2})(?:$|[^A-Za-z0-9])")
        .unwrap()
});
static TECH_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[. _-]+(?:[0-9]{3,4}[pi]|web[ ._-]?(?:dl|rip)|blu[ ._-]?ray|h[ ._-]?26[45]|x26[45]|hevc|1080|2160)(?:$|[. _\[])").unwrap()
});

#[derive(Default)]
pub(crate) struct FolderContext {
    folders: Vec<Metadata>,
    title: String,
    season: Option<u32>,
    part: Option<u32>,
    year: Option<u32>,
    specials: bool,
}

pub(crate) fn group_key(release: &ParsedRelease) -> Option<String> {
    (!release.title.is_empty()).then(|| {
        let title = release.title.to_lowercase();
        let season = release.season.unwrap_or(1);
        let part = release.part.unwrap_or(1);

        format!("{title}\0{season}\0{part}")
    })
}

impl FolderContext {
    pub(crate) fn parse(path: &Path) -> Self {
        let mut context = Self::default();

        for component in path.iter() {
            let name = component.to_string_lossy();
            let folder = habari::parse(&name);
            let coordinates = COMPACT_COORDINATES.captures(&name);
            let season_folder = SEASON_FOLDER.captures(&name);

            let parsed_season = season_folder
                .as_ref()
                .and_then(|captures| captures.get(1).or_else(|| captures.get(2)))
                .and_then(|number| number.as_str().parse().ok())
                .or_else(|| {
                    coordinates
                        .as_ref()
                        .and_then(|captures| captures[1].parse().ok())
                })
                .or_else(|| positive_season(&folder.season_number, &name));
            let folder_title = if folder.title.is_empty() {
                name.as_ref()
            } else {
                &folder.title
            };
            let lower = name.to_ascii_lowercase();

            if let Some(season) = parsed_season {
                context.season = Some(season);
                context.specials = season == 0;
            }

            if matches!(lower.as_str(), "specials" | "special" | "ova" | "oad") {
                context.specials = true;
            }

            if season_folder.is_none() && !generic_folder(&lower) {
                context.title = folder_title.to_owned();
                context.year = number(&folder.year).or_else(|| detected(extract_year(&name)));
                context.part = coordinates
                    .as_ref()
                    .and_then(|captures| captures[2].parse().ok())
                    .or_else(|| first_number(&folder.part_number))
                    .or_else(|| detected(extract_part_number(&name)));
            }

            context.folders.push(folder);
        }

        context
    }

    pub(crate) fn release(&self, name: &str) -> ParsedRelease {
        let file = habari::parse(name);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let no_group = without_group(stem);
        let season_episode = SEASON_EPISODE.captures(no_group);

        let episode_only = EPISODE_ONLY.captures(no_group).filter(|_| {
            file.title.is_empty()
                || file
                    .title
                    .chars()
                    .all(|character| character.is_ascii_digit())
        });
        let mut title = file.title.clone();
        let mut episode_tokens = file.episode_number.clone();
        let mut episode_marker = anime_marker(&file);

        if let Some(captures) = &season_episode {
            episode_tokens = capture_numbers(captures, 2);
            title = clean_prefix(&no_group[..captures.get(0).unwrap().start()]).to_owned();
        } else if let Some(captures) = &episode_only {
            title.clear();
            episode_tokens = capture_numbers(captures, 1);
        }

        if let Some(captures) = MARKER.captures(no_group) {
            let prefix = clean_prefix(&no_group[..captures.get(0).unwrap().start()]);
            let explicit_marker = &captures[1];

            let outside_title = captures.get(2).is_some()
                || !matches!(episode_marker, EpisodeMarker::Regular)
                || explicit_marker.eq_ignore_ascii_case("ncop")
                || explicit_marker.eq_ignore_ascii_case("nced")
                || (prefix.is_empty()
                    && captures
                        .get(0)
                        .is_some_and(|capture| capture.end() == no_group.len()));

            if outside_title {
                episode_marker = marker(&captures[1]);
                if !prefix.is_empty() || !self.title.is_empty() {
                    title = prefix.to_owned();
                }

                if let Some(number) = captures.get(2) {
                    episode_tokens = vec![number.as_str().to_owned()];
                }
            }
        }

        if title.is_empty() {
            title.clone_from(&self.title);
        } else if let Some(suffix) = TECH_SUFFIX.find(&title) {
            title.truncate(suffix.start());
        }

        let season = season_episode
            .as_ref()
            .and_then(|captures| captures[1].parse().ok())
            .or_else(|| positive_season(&file.season_number, &file.title))
            .or(self.season);
        let parsed_year = number(&file.year);
        let trailing_year = YEAR_SUFFIX.captures(&title).and_then(|match_| {
            let year: u32 = match_
                .get(1)
                .or_else(|| match_.get(2))?
                .as_str()
                .parse()
                .ok()?;

            (parsed_year == Some(year) || match_.get(1).is_some())
                .then(|| (year, match_.get(0).unwrap().start()))
        });

        if let Some((_, start)) = trailing_year {
            title.truncate(start);
        }

        let folder_evidence = title.eq_ignore_ascii_case(&self.title);
        let file_part = detected(extract_part_number(&file.formatted_title))
            .or_else(|| detected(extract_part_number(&title)))
            .or_else(|| {
                file.episode_title
                    .is_empty()
                    .then(|| first_number(&file.part_number))
                    .flatten()
            });

        if season == Some(0)
            || (self.specials
                && season_episode.is_none()
                && episode_marker == EpisodeMarker::Regular)
        {
            episode_marker = EpisodeMarker::Special;
        }

        ParsedRelease {
            season,
            year: parsed_year
                .or(trailing_year.map(|(year, _)| year))
                .or_else(|| detected(extract_year(&file.title)))
                .or(self.year.filter(|_| folder_evidence)),
            part: file_part.or(self.part.filter(|_| folder_evidence)),
            file,
            folders: self.folders.clone(),
            title,
            episode_tokens,
            episode_marker,
        }
    }
}

fn captured_marker(value: &str) -> &str {
    value.split([' ', '-', '_', '.']).next().unwrap_or(value)
}

fn marker(value: &str) -> EpisodeMarker {
    match value.to_ascii_lowercase().as_str() {
        "ova" | "oav" => EpisodeMarker::Ova,
        "oad" => EpisodeMarker::Oad,
        "ncop" | "op" | "opening" => EpisodeMarker::Opening,
        "nced" | "ed" | "ending" => EpisodeMarker::Ending,
        "movie" | "film" => EpisodeMarker::Movie,
        value if value.starts_with("creditless") && value.ends_with("opening") => {
            EpisodeMarker::Opening
        }
        value if value.starts_with("creditless") && value.ends_with("ending") => {
            EpisodeMarker::Ending
        }
        _ => EpisodeMarker::Special,
    }
}

fn anime_marker(file: &Metadata) -> EpisodeMarker {
    file.anime_type
        .iter()
        .find_map(|value| {
            let lower = value.to_ascii_lowercase();
            let token = captured_marker(&lower);

            matches!(
                token,
                "sp" | "special"
                    | "specials"
                    | "ova"
                    | "oav"
                    | "oad"
                    | "ncop"
                    | "nced"
                    | "op"
                    | "ed"
                    | "opening"
                    | "ending"
                    | "movie"
                    | "film"
            )
            .then(|| marker(token))
        })
        .unwrap_or_default()
}

fn generic_folder(name: &str) -> bool {
    matches!(
        name,
        "anime"
            | "series"
            | "movies"
            | "extras"
            | "bonus"
            | "specials"
            | "special"
            | "ova"
            | "oad"
            | "ncop"
            | "nced"
            | "bd"
            | "dvd"
            | "bluray"
            | "blu-ray"
            | "subtitles"
            | "1080p"
            | "720p"
            | "2160p"
    )
}

fn without_group(stem: &str) -> &str {
    stem.strip_prefix('[')
        .and_then(|text| text.split_once(']'))
        .map_or(stem, |(_, rest)| rest.trim_start_matches([' ', '_', '.']))
}

fn clean_prefix(prefix: &str) -> &str {
    prefix.trim_matches([' ', '.', '_', '-'])
}

fn capture_numbers(captures: &regex::Captures<'_>, start: usize) -> Vec<String> {
    (start..captures.len())
        .filter_map(|index| captures.get(index))
        .map(|value| {
            let value = value.as_str();
            match value.split_once('.') {
                Some((
                    episode,
                    "360" | "480" | "540" | "576" | "720" | "1080" | "1440" | "2160",
                )) => episode.to_owned(),
                _ => value.to_owned(),
            }
        })
        .collect()
}

fn number(value: &str) -> Option<u32> {
    value.parse().ok()
}

fn first_number(values: &[String]) -> Option<u32> {
    values.first().and_then(|value| number(value))
}

fn detected(value: i64) -> Option<u32> {
    u32::try_from(value).ok()
}

fn positive_season(values: &[String], name: &str) -> Option<u32> {
    first_number(values).or_else(|| detected(extract_season_number(name)))
}
