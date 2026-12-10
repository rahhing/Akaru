use std::collections::{BTreeMap, BTreeSet};

use reqwest::Url;
use roxmltree::{Document, Node};
use satra_ids::{CatalogId, Dataset, Entry, EntryKind, EpisodeRule, EpisodeRuleKind, SeriesId};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("invalid anime-offline-database JSON")]
    Offline(#[source] serde_json::Error),
    #[error("invalid Fribb cross-ID JSON")]
    Fribb(#[source] serde_json::Error),
    #[error("invalid Anime-Lists XML")]
    AnimeLists(#[source] roxmltree::Error),
    #[error("Anime-Lists XML is not UTF-8")]
    XmlEncoding(#[source] std::str::Utf8Error),
    #[error("Anime-Lists XML lacks an anime-list root")]
    XmlRoot,
}

#[derive(Deserialize)]
struct Offline {
    data: Vec<OfflineRow>,
}

#[derive(Deserialize)]
struct OfflineRow {
    sources: Vec<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Default, Deserialize)]
struct Seasons<T> {
    tvdb: Option<T>,
    tmdb: Option<T>,
}

#[derive(Default, Deserialize)]
struct Tmdb {
    tv: Option<u32>,
    #[serde(default)]
    movie: Vec<u32>,
}

#[derive(Deserialize)]
struct FribbRow {
    #[serde(rename = "type")]
    kind: Option<String>,
    anidb_id: Option<u32>,
    anilist_id: Option<u32>,
    mal_id: Option<u32>,
    tvdb_id: Option<u32>,
    kitsu_id: Option<u32>,
    animecountdown_id: Option<u32>,
    animenewsnetwork_id: Option<u32>,
    #[serde(rename = "anime-planet_id")]
    anime_planet_id: Option<String>,
    anisearch_id: Option<u32>,
    livechart_id: Option<u32>,
    simkl_id: Option<u32>,
    #[serde(default)]
    imdb_id: Vec<String>,
    #[serde(default)]
    themoviedb_id: Tmdb,
    #[serde(default)]
    season: Seasons<u16>,
    #[serde(default)]
    episode_offset: Seasons<i32>,
}

fn kind(value: Option<&str>) -> EntryKind {
    match value {
        Some("TV") => EntryKind::Tv,
        Some("ONA") => EntryKind::Ona,
        Some("OVA") => EntryKind::Ova,
        Some("MOVIE") => EntryKind::Movie,
        Some("SPECIAL" | "TV_SPECIAL") => EntryKind::Special,
        Some("MUSIC") => EntryKind::Music,
        _ => EntryKind::Unknown,
    }
}

fn offline_id(source: &str) -> Option<CatalogId> {
    let source = Url::parse(source).ok()?;
    let domain = source.domain()?.trim_start_matches("www.");
    let id = source
        .path_segments()?
        .find(|segment| segment.parse::<u32>().is_ok());
    let text_id = || {
        source
            .path_segments()?
            .next_back()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    let id = || id?.parse::<u32>().ok().filter(|id| *id != 0);

    Some(match domain {
        "anidb.net" => CatalogId::AniDb(id()?),
        "anilist.co" => CatalogId::AniList(id()?),
        "myanimelist.net" => CatalogId::MyAnimeList(id()?),
        "kitsu.app" | "kitsu.io" => CatalogId::Kitsu(id()?),
        "anime-planet.com" => CatalogId::AnimePlanet(text_id()?),
        "animenewsnetwork.com" => CatalogId::AnimeNewsNetwork(
            source
                .query_pairs()
                .find(|(key, _)| key == "id")?
                .1
                .parse()
                .ok()?,
        ),
        "anisearch.com" => CatalogId::AniSearch(id()?),
        "livechart.me" => CatalogId::LiveChart(id()?),
        "simkl.com" => CatalogId::Simkl(id()?),
        "animecountdown.com" => CatalogId::AnimeCountdown(id()?),
        "notify.moe" => CatalogId::Notify(text_id()?),
        _ => return None,
    })
}

fn fribb_entry(row: FribbRow) -> (Entry, Vec<EpisodeRule>) {
    let tmdb = row.themoviedb_id;
    let mut ids = [
        row.anidb_id.map(CatalogId::AniDb),
        row.anilist_id.map(CatalogId::AniList),
        row.mal_id.map(CatalogId::MyAnimeList),
        row.tvdb_id.map(CatalogId::TvdbSeries),
        row.kitsu_id.map(CatalogId::Kitsu),
        row.animecountdown_id.map(CatalogId::AnimeCountdown),
        row.animenewsnetwork_id.map(CatalogId::AnimeNewsNetwork),
        row.anime_planet_id.map(CatalogId::AnimePlanet),
        row.anisearch_id.map(CatalogId::AniSearch),
        row.livechart_id.map(CatalogId::LiveChart),
        row.simkl_id.map(CatalogId::Simkl),
        tmdb.tv.map(CatalogId::TmdbSeries),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();

    ids.extend(tmdb.movie.into_iter().map(CatalogId::TmdbMovie));
    ids.extend(row.imdb_id.into_iter().map(CatalogId::Imdb));

    let mut rules = Vec::new();

    for (series, season, offset) in [
        (
            row.tvdb_id.map(SeriesId::Tvdb),
            row.season.tvdb,
            row.episode_offset.tvdb,
        ),
        (
            tmdb.tv.map(SeriesId::Tmdb),
            row.season.tmdb,
            row.episode_offset.tmdb,
        ),
    ] {
        if let (Some(anidb), Some(series), Some(series_season), Some(offset)) =
            (row.anidb_id, series, season, offset)
        {
            rules.push(EpisodeRule {
                anidb,
                anidb_season: 1,
                series,
                series_season,
                kind: EpisodeRuleKind::CrossIdOffset { offset },
            });
        }
    }

    (
        Entry {
            ids,
            kind: kind(row.kind.as_deref()),
            tvdb_season: row.season.tvdb,
            tmdb_season: row.season.tmdb,
        },
        rules,
    )
}

fn number<T: std::str::FromStr>(node: Node<'_, '_>, field: &str) -> Option<T> {
    node.attribute(field)?.parse().ok()
}

fn words<'a>(node: Node<'a, '_>, field: &str) -> impl Iterator<Item = &'a str> + use<'a> {
    node.attribute(field)
        .unwrap_or_default()
        .split([',', ';', ' '])
        .filter(|word| !word.is_empty())
}

fn xml_entry(node: Node<'_, '_>, rules: &mut Vec<EpisodeRule>) -> Option<Entry> {
    let anidb = number(node, "anidbid")?;
    let tvdb = number(node, "tvdbid");
    let tmdb = number(node, "tmdbtv");
    let mut ids = vec![CatalogId::AniDb(anidb)];

    ids.extend(tvdb.map(CatalogId::TvdbSeries));
    ids.extend(tmdb.map(CatalogId::TmdbSeries));
    ids.extend(
        words(node, "tmdbid")
            .filter_map(|id| id.parse().ok())
            .map(CatalogId::TmdbMovie),
    );
    ids.extend(
        words(node, "imdbid")
            .filter(|id| id.starts_with("tt"))
            .map(|id| CatalogId::Imdb(id.to_owned())),
    );

    let tvdb_season = number(node, "defaulttvdbseason");
    let tmdb_season = number(node, "tmdbseason");

    for (series, season, offset_field, season_field) in [
        (
            tvdb.map(SeriesId::Tvdb),
            tvdb_season,
            "episodeoffset",
            "tvdbseason",
        ),
        (
            tmdb.map(SeriesId::Tmdb),
            tmdb_season,
            "tmdboffset",
            "tmdbseason",
        ),
    ] {
        let Some(series) = series else {
            continue;
        };

        if let Some(series_season) = season {
            rules.push(EpisodeRule {
                series,
                series_season,
                anidb,
                anidb_season: 1,
                kind: EpisodeRuleKind::SeasonDefault {
                    offset: number(node, offset_field).unwrap_or(0),
                },
            });
        }

        for mapping in node
            .descendants()
            .filter(|child| child.has_tag_name("mapping"))
        {
            if let (Some(series_season), Some(anidb_season)) = (
                number(mapping, season_field),
                number(mapping, "anidbseason"),
            ) {
                let mut push = |kind| {
                    rules.push(EpisodeRule {
                        series,
                        series_season,
                        anidb,
                        anidb_season,
                        kind,
                    })
                };

                if let Some(start) = number(mapping, "start") {
                    push(EpisodeRuleKind::Range {
                        start,
                        end: number(mapping, "end"),
                        offset: number(mapping, "offset").unwrap_or(0),
                    });
                }

                for pair in mapping.text().unwrap_or_default().trim().split(';') {
                    let Some((from, targets)) = pair.trim().split_once('-') else {
                        continue;
                    };
                    let Ok(from) = from.parse() else {
                        continue;
                    };

                    for to in targets.split('+').filter_map(|target| target.parse().ok()) {
                        push(EpisodeRuleKind::Explicit { from, to });
                    }
                }
            }
        }
    }

    let kind = if node.attribute("tvdbid") == Some("movie") {
        EntryKind::Movie
    } else {
        EntryKind::Unknown
    };

    Some(Entry {
        ids,
        kind,
        tvdb_season,
        tmdb_season,
    })
}

#[derive(Default)]
struct Merge {
    entries: Vec<Entry>,
    owners: BTreeMap<CatalogId, BTreeSet<usize>>,
}

impl Merge {
    fn add_source(&mut self, mut entries: Vec<Entry>) {
        for entry in &mut entries {
            entry.ids.sort_unstable();
            entry.ids.dedup();
        }
        entries.sort_unstable();

        for entry in entries {
            if !entry.ids.is_empty() {
                self.insert(entry);
            }
        }
    }

    fn insert(&mut self, mut entry: Entry) {
        let anidb = entry.anidb();
        let direct = anidb
            .and_then(|id| self.owners.get(&CatalogId::AniDb(id)))
            .and_then(BTreeSet::first)
            .copied();
        let candidates: BTreeSet<_> = entry
            .ids
            .iter()
            .filter(|id| {
                !matches!(
                    id,
                    CatalogId::TvdbSeries(_)
                        | CatalogId::TvdbMovie(_)
                        | CatalogId::TmdbSeries(_)
                        | CatalogId::TmdbMovie(_)
                        | CatalogId::Imdb(_)
                )
            })
            .filter_map(|id| self.owners.get(id))
            .flatten()
            .copied()
            .filter(|&index| {
                let old = self.entries[index].anidb();

                anidb.is_none() || old.is_none() || anidb == old
            })
            .collect();

        let id = direct
            .or_else(|| {
                (candidates.len() == 1).then(|| *candidates.first().expect("single candidate"))
            })
            .unwrap_or(self.entries.len());

        for alias in &entry.ids {
            self.owners.entry(alias.clone()).or_default().insert(id);
        }

        if let Some(old) = self.entries.get_mut(id) {
            old.ids.append(&mut entry.ids);
            old.tvdb_season = old.tvdb_season.or(entry.tvdb_season);
            old.tmdb_season = old.tmdb_season.or(entry.tmdb_season);

            if old.kind == EntryKind::Unknown {
                old.kind = entry.kind;
            }
        } else {
            self.entries.push(entry);
        }
    }
}

pub fn merge(offline: &[u8], anime_lists: &[u8], fribb: &[u8]) -> Result<Dataset, SourceError> {
    let offline: Offline = serde_json::from_slice(offline).map_err(SourceError::Offline)?;
    let fribb: Vec<FribbRow> = serde_json::from_slice(fribb).map_err(SourceError::Fribb)?;
    let xml = std::str::from_utf8(anime_lists).map_err(SourceError::XmlEncoding)?;
    let document = Document::parse(xml).map_err(SourceError::AnimeLists)?;

    if !document.root_element().has_tag_name("anime-list") {
        return Err(SourceError::XmlRoot);
    }

    let mut merger = Merge::default();
    let mut rules = Vec::new();

    let fribb = fribb
        .into_iter()
        .map(|row| {
            let (entry, mut offsets) = fribb_entry(row);

            rules.append(&mut offsets);

            entry
        })
        .collect();
    let offline = offline
        .data
        .into_iter()
        .map(|row| Entry {
            ids: row
                .sources
                .iter()
                .filter_map(|source| offline_id(source))
                .collect(),
            kind: kind(row.kind.as_deref()),
            ..Entry::default()
        })
        .collect();
    let anime_lists = document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("anime"))
        .filter_map(|node| xml_entry(node, &mut rules))
        .collect();

    merger.add_source(fribb);
    merger.add_source(offline);
    merger.add_source(anime_lists);

    Ok(Dataset::new(merger.entries, rules))
}
