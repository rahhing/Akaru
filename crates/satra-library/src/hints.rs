use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use satra_ids::{CatalogId, Index};
use satra_types::{AniListId, TitleKey};
use serde::Deserialize;

use crate::{
    discovery::Sidecars,
    engine::LibraryError,
    matching::CandidateIndex,
    model::{HintSource, ParsedRelease, ReviewReason},
};

const MAX_SIDECAR_BYTES: u64 = 256 * 1024;

#[derive(Default)]
pub(crate) struct HintCache {
    entries: HashMap<PathBuf, Option<SidecarHint>>,
}

enum SidecarHint {
    Invalid(HintSource),
    Identity {
        source: HintSource,
        ids: Vec<CatalogId>,
        season: Option<u32>,
        episodes: Vec<String>,
    },
}

pub(crate) struct ResolvedHint {
    pub title: TitleKey,
    pub source: HintSource,
    pub release: ParsedRelease,
}

impl HintCache {
    pub(crate) fn resolve(
        &mut self,
        root: &Path,
        sidecars: &Sidecars,
        candidates: &CandidateIndex,
        mappings: Option<&Index>,
        release: &ParsedRelease,
    ) -> Result<Result<Option<ResolvedHint>, ReviewReason>, LibraryError> {
        for relative in &sidecars.paths {
            let path = root.join(relative);

            if !self.entries.contains_key(relative) {
                self.entries.insert(relative.clone(), read(&path)?);
            }

            match self.entries[relative].as_ref() {
                Some(SidecarHint::Invalid(source)) => {
                    return Ok(Err(ReviewReason::InvalidHint(*source)));
                }
                Some(SidecarHint::Identity {
                    source,
                    ids,
                    season,
                    episodes,
                }) => {
                    let mut release = release.clone();

                    release.season = season.or(release.season);

                    if !episodes.is_empty() {
                        release.episode_tokens.clone_from(episodes);
                    }

                    let title = resolve(ids, candidates, mappings, release.season, *source);

                    return Ok(title.map(|title| {
                        Some(ResolvedHint {
                            title,
                            source: *source,
                            release,
                        })
                    }));
                }
                None => continue,
            }
        }

        Ok(Ok(None))
    }
}

fn resolve(
    ids: &[CatalogId],
    catalog: &CandidateIndex,
    mappings: Option<&Index>,
    season: Option<u32>,
    source: HintSource,
) -> Result<TitleKey, ReviewReason> {
    let mut intersection: Option<BTreeSet<TitleKey>> = None;

    for id in ids {
        let options = titles(id, catalog, mappings, season);

        if options.is_empty() {
            continue;
        }

        intersection = Some(match intersection.take() {
            Some(current) => current.intersection(&options).cloned().collect(),
            None => options,
        });
    }

    match intersection {
        Some(found) if found.len() == 1 => found
            .into_iter()
            .next()
            .ok_or(ReviewReason::UnresolvedHint(source)),
        Some(_) => Err(ReviewReason::AmbiguousHint(source)),
        None => Err(ReviewReason::UnresolvedHint(source)),
    }
}

fn titles(
    id: &CatalogId,
    catalog: &CandidateIndex,
    mappings: Option<&Index>,
    season: Option<u32>,
) -> BTreeSet<TitleKey> {
    if let CatalogId::AniList(id) = id {
        return BTreeSet::from([TitleKey::AniList(AniListId::new(*id))]);
    }

    let mut titles: BTreeSet<_> = catalog.by_id(id).cloned().collect();

    let mut in_season: BTreeSet<_> = titles
        .iter()
        .filter(|title| {
            season.is_some() && catalog.get(title).and_then(|candidate| candidate.season) == season
        })
        .cloned()
        .collect();

    if let Some(mappings) = mappings {
        for entry in mappings.lookup(id) {
            for id in &entry.ids {
                if let CatalogId::AniList(id) = id {
                    let title = TitleKey::AniList(AniListId::new(*id));
                    let mapped_season = entry.tvdb_season.or(entry.tmdb_season).map(u32::from);

                    if season.is_some() && mapped_season == season {
                        in_season.insert(title.clone());
                    }

                    titles.insert(title);
                }
            }
        }
    }

    if in_season.is_empty() {
        titles
    } else {
        in_season
    }
}

fn read(path: &Path) -> Result<Option<SidecarHint>, LibraryError> {
    let source = match path.file_name().and_then(|name| name.to_str()) {
        Some(".satra.toml") => HintSource::FolderPin,
        Some(".plexmatch") => HintSource::PlexMatch,
        _ => HintSource::Nfo,
    };

    let mut bytes = Vec::new();

    let result =
        File::open(path).and_then(|file| file.take(MAX_SIDECAR_BYTES + 1).read_to_end(&mut bytes));

    match result {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LibraryError::ReadHint {
                path: path.to_owned(),
                source,
            });
        }
    }

    let Some(text) = std::str::from_utf8(&bytes)
        .ok()
        .filter(|text| text.len() as u64 <= MAX_SIDECAR_BYTES)
    else {
        return Ok(Some(SidecarHint::Invalid(source)));
    };
    let text = text.trim_start_matches('\u{feff}');

    Ok(match source {
        HintSource::FolderPin => pin(text),
        HintSource::PlexMatch => plex(text),
        HintSource::Nfo => nfo(text),
        HintSource::Download => None,
    })
}

#[derive(Deserialize)]
struct FolderPin {
    title: PinIds,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PinIds {
    anilist: Option<u32>,
    mal: Option<u32>,
    anidb: Option<u32>,
    tvdb: Option<u32>,
    tmdb: Option<u32>,
    imdb: Option<String>,
    movie: bool,
}

impl PinIds {
    fn ids(self) -> Vec<CatalogId> {
        [
            self.anilist
                .filter(|&value| value > 0)
                .map(CatalogId::AniList),
            self.mal
                .filter(|&value| value > 0)
                .map(CatalogId::MyAnimeList),
            self.anidb.filter(|&value| value > 0).map(CatalogId::AniDb),
            self.tvdb
                .filter(|&value| value > 0)
                .map(|id| tvdb_id(id, self.movie)),
            self.tmdb
                .filter(|&value| value > 0)
                .map(|id| tmdb_id(id, self.movie)),
            self.imdb.as_deref().and_then(imdb_id),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

fn pin(text: &str) -> Option<SidecarHint> {
    let source = HintSource::FolderPin;

    match toml::from_str::<FolderPin>(text) {
        Ok(pin) => {
            let ids = pin.title.ids();

            if ids.is_empty() {
                Some(SidecarHint::Invalid(source))
            } else {
                Some(SidecarHint::Identity {
                    source,
                    ids,
                    season: None,
                    episodes: Vec::new(),
                })
            }
        }
        Err(_) => Some(SidecarHint::Invalid(source)),
    }
}

fn plex(text: &str) -> Option<SidecarHint> {
    let items: Vec<_> = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();
    let season = items
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("season"))
        .and_then(|(_, value)| value.parse().ok());
    let ids = items
        .iter()
        .filter_map(|(key, value)| provider_id(key, value, false))
        .collect::<Vec<_>>();

    (!ids.is_empty()).then_some(SidecarHint::Identity {
        source: HintSource::PlexMatch,
        ids,
        season,
        episodes: Vec::new(),
    })
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Nfo {
    uniqueid: Vec<NfoId>,
    id: Option<String>,
    anilistid: Option<u32>,
    malid: Option<u32>,
    anidbid: Option<u32>,
    tvdbid: Option<u32>,
    tmdbid: Option<u32>,
    imdbid: Option<String>,
    season: Option<u32>,
    episode: Option<u32>,
    endepisode: Option<u32>,
}

#[derive(Deserialize)]
struct NfoId {
    #[serde(rename = "@type", default)]
    kind: String,
    #[serde(rename = "$text", default)]
    value: String,
}

fn nfo(text: &str) -> Option<SidecarHint> {
    let source = HintSource::Nfo;
    let Ok(data) = quick_xml::de::from_str::<Nfo>(text) else {
        return Some(SidecarHint::Invalid(source));
    };
    let mut reader = quick_xml::Reader::from_str(text);

    let movie = loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(event)) => break event.name().as_ref() == "movie",
            Ok(
                quick_xml::events::Event::Decl(_)
                | quick_xml::events::Event::Text(_)
                | quick_xml::events::Event::Comment(_),
            ) => {}
            _ => break false,
        }
    };
    let mut ids = PinIds {
        anilist: data.anilistid,
        mal: data.malid,
        anidb: data.anidbid,
        tvdb: data.tvdbid,
        tmdb: data.tmdbid,
        imdb: data.imdbid,
        movie,
    }
    .ids();

    ids.extend(
        data.uniqueid
            .iter()
            .filter_map(|id| provider_id(&id.kind, &id.value, movie)),
    );
    ids.extend(data.id.as_deref().and_then(imdb_id));

    (!ids.is_empty()).then(|| SidecarHint::Identity {
        source,
        ids,
        season: data.season,
        episodes: data
            .episode
            .into_iter()
            .chain(data.endepisode)
            .map(|episode| episode.to_string())
            .collect(),
    })
}

fn provider_id(provider: &str, value: &str, movie: bool) -> Option<CatalogId> {
    let clean = value.trim();
    let number = || clean.parse::<u32>().ok().filter(|&value| value > 0);

    match provider.trim().to_ascii_lowercase().as_str() {
        "anilist" | "anilistid" => number().map(CatalogId::AniList),
        "mal" | "malid" | "myanimelist" => number().map(CatalogId::MyAnimeList),
        "anidb" | "anidbid" => number().map(CatalogId::AniDb),
        "tvdb" | "tvdbid" => number().map(|value| tvdb_id(value, movie)),
        "tmdb" | "tmdbid" => number().map(|value| tmdb_id(value, movie)),
        "imdb" | "imdbid" => imdb_id(clean),
        _ => None,
    }
}

fn tvdb_id(id: u32, movie: bool) -> CatalogId {
    if movie {
        CatalogId::TvdbMovie(id)
    } else {
        CatalogId::TvdbSeries(id)
    }
}

fn tmdb_id(id: u32, movie: bool) -> CatalogId {
    if movie {
        CatalogId::TmdbMovie(id)
    } else {
        CatalogId::TmdbSeries(id)
    }
}

fn imdb_id(id: &str) -> Option<CatalogId> {
    id.strip_prefix("tt")
        .filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|_| CatalogId::Imdb(id.to_owned()))
}
