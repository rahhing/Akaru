use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use akaru_anilist::{
    BrowseFilter, ListStatus, MediaFormat, MediaKind, MediaRelation, MediaSeason, MediaSummary,
    Page, ReleaseDate,
};
use akaru_ids::{CatalogId, Index, SeriesEpisode, SeriesId};

use crate::{
    AniListId, App, Availability, EpisodeCard, ServerId, ServerItemId, ServerTitleView, TitleKey,
};

const NODES: usize = 48;
const QUERIES: usize = 24;

#[derive(Clone, Debug, Default)]
pub struct WatchOrder {
    pub title: String,
    pub entries: Vec<WatchEntry>,
    pub partial: bool,
    pub library_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchState {
    Unwatched,
    Watching,
    Watched,
}

#[derive(Clone, Debug)]
pub struct WatchEntry {
    pub key: TitleKey,
    pub title: String,
    pub format: String,
    pub release: String,
    pub episodes: Option<u32>,
    pub step: Option<u32>,
    pub relation: String,
    pub after: Option<u32>,
    pub current: bool,
    pub available: bool,
    pub library: Option<LibrarySpan>,
    pub list: Option<ListProgress>,
    pub cover: Option<String>,
    pub banner: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LibrarySpan {
    pub label: String,
    pub total: u32,
    pub watched: u32,
    pub next: Option<EpisodeCard>,
    pub season: Option<TitleKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListProgress {
    pub status: ListStatus,
    pub progress: u32,
}

impl WatchEntry {
    pub fn extra(&self) -> bool {
        self.step.is_none()
    }

    pub fn state(&self) -> WatchState {
        let library = self.library.as_ref().filter(|span| span.total > 0);

        if self
            .list
            .is_some_and(|list| list.status == ListStatus::Completed)
            || library.is_some_and(|span| span.watched >= span.total)
        {
            return WatchState::Watched;
        }

        let listed = self.list.is_some_and(|list| {
            list.progress > 0 || matches!(list.status, ListStatus::Current | ListStatus::Repeating)
        });
        if listed || library.is_some_and(|span| span.watched > 0) {
            WatchState::Watching
        } else {
            WatchState::Unwatched
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.state() == WatchState::Watched {
            return 1.;
        }
        if let Some(span) = self.library.as_ref().filter(|span| span.total > 0) {
            return span.watched as f32 / span.total as f32;
        }
        match (self.list, self.episodes) {
            (Some(list), Some(total)) if total > 0 => (list.progress as f32 / total as f32).min(1.),
            _ => 0.,
        }
    }
}

impl WatchOrder {
    pub fn up_next(&self) -> Option<usize> {
        let main = || {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.extra())
        };
        let started = main().rfind(|(_, entry)| entry.state() != WatchState::Unwatched);
        match started {
            Some((index, entry)) if entry.state() == WatchState::Watching => Some(index),
            Some((index, _)) => main()
                .find(|(i, entry)| *i > index && entry.state() != WatchState::Watched)
                .map(|(i, _)| i),
            None => main().next().map(|(i, _)| i),
        }
    }

    pub fn main_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.extra()).count()
    }
}

#[derive(Clone, Debug)]
struct Found {
    id: AniListId,
    title: String,
    format: Option<MediaFormat>,
    date: (i32, u32, u32),
    release: String,
    episodes: Option<u32>,
    cover: Option<String>,
    banner: Option<String>,
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Found>,
    edges: Vec<(usize, usize, MediaRelation)>,
    partial: bool,
}

fn format_label(format: Option<MediaFormat>) -> &'static str {
    match format {
        Some(MediaFormat::Movie) => "Movie",
        Some(MediaFormat::Tv) => "TV",
        Some(MediaFormat::TvShort) => "TV short",
        Some(MediaFormat::Ova) => "OVA",
        Some(MediaFormat::Ona) => "ONA",
        Some(MediaFormat::Special) => "Special",
        _ => "Anime",
    }
}

fn release(date: Option<&ReleaseDate>, season: Option<MediaSeason>, year: Option<i32>) -> String {
    let year = year
        .or_else(|| date.and_then(|d| d.year))
        .filter(|n| (1..=9999).contains(n));
    let Some(year) = year else {
        return String::new();
    };
    match season {
        Some(MediaSeason::Winter) => format!("Winter {year}"),
        Some(MediaSeason::Spring) => format!("Spring {year}"),
        Some(MediaSeason::Summer) => format!("Summer {year}"),
        Some(MediaSeason::Fall) => format!("Fall {year}"),
        None => format!("{year}"),
    }
}

fn found(summary: &MediaSummary, adult: bool) -> Option<Found> {
    if summary.id().get() == 0
        || summary.kind != Some(MediaKind::Anime)
        || (!adult && summary.is_adult != Some(false))
    {
        return None;
    }
    if !matches!(
        summary.format,
        None | Some(
            MediaFormat::Tv
                | MediaFormat::TvShort
                | MediaFormat::Movie
                | MediaFormat::Special
                | MediaFormat::Ova
                | MediaFormat::Ona
        )
    ) {
        return None;
    }

    let names = summary.title.as_ref()?;
    let title = [
        &names.user_preferred,
        &names.english,
        &names.romaji,
        &names.native,
    ]
    .into_iter()
    .filter_map(|s| s.as_deref())
    .map(str::trim)
    .find(|s| !s.is_empty())?;
    let start = summary.start_date.as_ref();
    let date = (
        start
            .and_then(|d| d.year)
            .filter(|n| (1..=9999).contains(n))
            .unwrap_or(i32::MAX),
        start.and_then(|d| d.month).unwrap_or(13) as u32,
        start.and_then(|d| d.day).unwrap_or(32) as u32,
    );
    let cover = summary
        .cover_image
        .as_ref()
        .and_then(|image| {
            image
                .large
                .as_ref()
                .or(image.extra_large.as_ref())
                .or(image.medium.as_ref())
        })
        .filter(|url| url.starts_with("https://"))
        .cloned();
    let banner = summary
        .banner_image
        .clone()
        .filter(|url| url.starts_with("https://"));
    Some(Found {
        id: summary.id(),
        title: title.to_owned(),
        format: summary.format,
        date,
        release: release(start, summary.season, summary.season_year),
        episodes: summary
            .episodes
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0),
        cover,
        banner,
    })
}

fn kept(relation: MediaRelation) -> bool {
    use MediaRelation::*;
    matches!(
        relation,
        Prequel
            | Sequel
            | Parent
            | SideStory
            | Summary
            | Alternative
            | SpinOff
            | Other
            | Compilation
            | Contains
    )
}

fn story(relation: MediaRelation) -> bool {
    matches!(relation, MediaRelation::Prequel | MediaRelation::Sequel)
}

fn label(relation: MediaRelation, forward: bool) -> &'static str {
    use MediaRelation::*;
    match (relation, forward) {
        (SideStory | Prequel | Sequel, true) | (Parent, false) => "Side story",
        (SpinOff, _) => "Spin-off",
        (Summary, true) => "Recap",
        (Alternative, _) => "Alternate version",
        (Compilation, true) => "Compilation",
        (Contains, true) => "Included in",
        (Other, _) => "Extra",
        _ => "Related",
    }
}

impl Graph {
    fn position(&self, id: AniListId) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    fn insert(&mut self, node: Found) -> Option<usize> {
        if let Some(index) = self.position(node.id) {
            return Some(index);
        }
        if self.nodes.len() >= NODES {
            self.partial = true;
            return None;
        }
        self.nodes.push(node);
        Some(self.nodes.len() - 1)
    }

    fn absorb(
        &mut self,
        page: akaru_anilist::WatchRelations,
        adult: bool,
    ) -> Option<(usize, Vec<(AniListId, MediaRelation)>)> {
        let from = self.insert(found(&page.summary, adult)?)?;
        let Some(relations) = page.relations else {
            self.partial = true;
            return Some((from, Vec::new()));
        };
        let mut next = Vec::new();

        for edge in relations.edges {
            let Some(relation) = edge.relation_type.filter(|r| kept(*r)) else {
                continue;
            };
            let Some(node) = edge.node.as_ref().and_then(|n| found(n, adult)) else {
                continue;
            };
            let id = node.id;
            let Some(to) = self.insert(node) else {
                continue;
            };

            if to != from
                && !self
                    .edges
                    .iter()
                    .any(|&(a, b, _)| (a == from && b == to) || (a == to && b == from))
            {
                self.edges.push((from, to, relation));
            }
            next.push((id, relation));
        }
        Some((from, next))
    }

    fn neighbours(&self, index: usize) -> impl Iterator<Item = (usize, MediaRelation, bool)> + '_ {
        self.edges.iter().filter_map(move |&(a, b, relation)| {
            if a == index {
                Some((b, relation, true))
            } else if b == index {
                Some((a, relation, false))
            } else {
                None
            }
        })
    }

    fn primary(&self, seeds: &[AniListId]) -> Option<usize> {
        let tv = |f: Option<MediaFormat>| {
            matches!(
                f,
                Some(MediaFormat::Tv | MediaFormat::TvShort | MediaFormat::Ona) | None
            )
        };
        let mut present = seeds
            .iter()
            .filter_map(|id| self.position(*id))
            .collect::<Vec<_>>();

        present.sort_by_key(|&i| (self.nodes[i].date, i));
        if let Some(&index) = present.iter().find(|&&i| tv(self.nodes[i].format)) {
            return Some(index);
        }
        for &seed in &present {
            if let Some((index, _, _)) = self.neighbours(seed).find(|&(i, relation, forward)| {
                tv(self.nodes[i].format)
                    && (story(relation)
                        || (relation == MediaRelation::Parent && forward)
                        || (relation == MediaRelation::SideStory && !forward))
            }) {
                return Some(index);
            }
        }
        present
            .first()
            .copied()
            .or((!self.nodes.is_empty()).then_some(0))
    }

    fn arrange(&self, seeds: &[AniListId]) -> Vec<(usize, Option<u32>, Option<u32>, &'static str)> {
        let Some(primary) = self.primary(seeds) else {
            return Vec::new();
        };
        let mut main = vec![primary];
        let mut queue = VecDeque::from([primary]);

        while let Some(index) = queue.pop_front() {
            for (next, relation, _) in self.neighbours(index) {
                if story(relation) && !main.contains(&next) {
                    main.push(next);
                    queue.push_back(next);
                }
            }
        }
        main = self.story_order(&main);

        let step = |index: usize| main.iter().position(|&m| m == index);

        let mut extras: BTreeMap<usize, Vec<(usize, &'static str)>> = BTreeMap::new();

        for index in 0..self.nodes.len() {
            if step(index).is_some() {
                continue;
            }

            let date = self.nodes[index].date;
            let direct = self
                .neighbours(index)
                .filter_map(|(other, relation, forward)| {
                    step(other).map(|s| (s, label(relation, !forward)))
                })
                .collect::<Vec<_>>();

            let anchor = direct
                .iter()
                .filter(|(s, _)| self.nodes[main[*s]].date <= date)
                .max_by_key(|(s, _)| *s)
                .or_else(|| direct.iter().min_by_key(|(s, _)| *s))
                .copied()
                .or_else(|| self.nearest_main(index, &main));
            let (anchor, relation) = anchor.unwrap_or((main.len() - 1, "Related"));

            extras.entry(anchor).or_default().push((index, relation));
        }

        let mut order = Vec::new();

        for (position, &index) in main.iter().enumerate() {
            let number = position as u32 + 1;

            order.push((index, Some(number), None, ""));
            if let Some(list) = extras.get_mut(&position) {
                list.sort_by_key(|&(i, _)| (self.nodes[i].date, i));
                for &(extra, relation) in list.iter() {
                    order.push((extra, None, Some(number), relation));
                }
            }
        }
        order
    }

    fn story_order(&self, main: &[usize]) -> Vec<usize> {
        let rank = |i: usize| (self.nodes[i].date, main.iter().position(|&m| m == i));
        let mut before: HashMap<usize, BTreeSet<usize>> =
            main.iter().map(|&i| (i, BTreeSet::new())).collect();

        for &(a, b, relation) in &self.edges {
            if !(main.contains(&a) && main.contains(&b)) {
                continue;
            }

            let (first, then) = match relation {
                MediaRelation::Sequel => (a, b),
                MediaRelation::Prequel => (b, a),
                _ => continue,
            };

            before.entry(then).or_default().insert(first);
        }

        let mut order = Vec::with_capacity(main.len());
        let mut left = main.to_vec();

        while !left.is_empty() {
            let ready = left
                .iter()
                .copied()
                .filter(|i| before[i].iter().all(|b| order.contains(b)))
                .min_by_key(|&i| rank(i))
                .unwrap_or_else(|| left.iter().copied().min_by_key(|&i| rank(i)).unwrap());

            order.push(ready);
            left.retain(|&i| i != ready);
        }
        order
    }

    fn nearest_main(&self, start: usize, main: &[usize]) -> Option<(usize, &'static str)> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([(start, "Related")]);

        while let Some((index, first)) = queue.pop_front() {
            for (next, relation, forward) in self.neighbours(index) {
                if !seen.insert(next) {
                    continue;
                }

                let relation = if index == start {
                    label(relation, !forward)
                } else {
                    first
                };

                if let Some(step) = main.iter().position(|&m| m == next) {
                    return Some((step, relation));
                }
                queue.push_back((next, relation));
            }
        }
        None
    }
}

#[derive(Default)]
struct Spans {
    found: HashMap<AniListId, (LibrarySpan, bool)>,
    specials: Option<LibraryExtra>,
}

struct LibraryExtra {
    key: TitleKey,
    title: String,
    span: LibrarySpan,
    cover: Option<String>,
    banner: Option<String>,
}

#[derive(Default)]
struct SpanBuilder {
    episodes: Vec<(u32, u32, bool)>,
    next: Option<(u32, u32, EpisodeCard)>,
    seasons: BTreeSet<u32>,
    season: Option<TitleKey>,
    opened: bool,
}

impl SpanBuilder {
    fn add(&mut self, season: u32, number: u32, played: bool, card: &EpisodeCard, key: &TitleKey) {
        if self
            .episodes
            .iter()
            .any(|&(s, n, _)| s == season && n == number)
        {
            return;
        }
        self.episodes.push((season, number, played));
        self.seasons.insert(season);
        if self.season.is_none() {
            self.season = Some(key.clone());
        }
        if !played
            && self
                .next
                .as_ref()
                .is_none_or(|(s, n, _)| (season, number) < (*s, *n))
        {
            self.next = Some((season, number, card.clone()));
        }
    }

    fn finish(mut self) -> LibrarySpan {
        self.episodes.sort();

        let total = self.episodes.len() as u32;
        let watched = self.episodes.iter().filter(|e| e.2).count() as u32;
        let label = match (
            self.seasons.len(),
            self.episodes.first(),
            self.episodes.last(),
        ) {
            (1, Some(&(season, first, _)), Some(&(_, last, _))) => {
                let name = if season == 0 {
                    "Specials".to_owned()
                } else {
                    format!("Season {season}")
                };
                let contiguous = last + 1 - first == total;
                if total == 1 {
                    format!("{name} · Episode {first}")
                } else if contiguous {
                    format!("{name} · Episodes {first}–{last}")
                } else {
                    format!("{name} · {total} episodes")
                }
            }
            (count, _, _) if count > 1 => {
                let numbered = self.seasons.iter().filter(|&&s| s > 0).collect::<Vec<_>>();
                match (numbered.first(), numbered.last()) {
                    (Some(a), Some(b)) if a != b => {
                        format!("Seasons {a} to {b} · {total} episodes")
                    }
                    (Some(a), _) => format!("Season {a} and specials · {total} episodes"),
                    _ => format!("{total} episodes"),
                }
            }
            _ => String::new(),
        };
        LibrarySpan {
            label,
            total,
            watched,
            next: self.next.map(|(_, _, card)| card),
            season: self.season,
        }
    }
}

fn series_ids(links: &akaru_types::IdLinks) -> Vec<SeriesId> {
    let mut ids = Vec::new();

    ids.extend(links.tvdb.map(|id| SeriesId::Tvdb(id.get())));
    ids.extend(
        links
            .tmdb
            .filter(|key| key.kind == crate::TmdbKind::Tv)
            .map(|key| SeriesId::Tmdb(key.id)),
    );
    ids
}

fn anilist_for_anidb(index: &Index, anidb: u32) -> Option<AniListId> {
    index.lookup(&CatalogId::AniDb(anidb)).find_map(|entry| {
        entry.ids.iter().find_map(|id| match id {
            CatalogId::AniList(id) => Some(AniListId::new(*id)),
            _ => None,
        })
    })
}

fn episode_owner(
    index: &Index,
    series: &[SeriesId],
    whole: &BTreeSet<AniListId>,
    season: u32,
    number: u32,
) -> Option<AniListId> {
    let (Ok(season16), Ok(number16)) = (u16::try_from(season), u16::try_from(number)) else {
        return None;
    };

    for &id in series {
        let episode = SeriesEpisode {
            series: id,
            season: season16,
            number: number16,
        };
        if let Some(found) = index
            .to_anime_episode(episode)
            .and_then(|m| anilist_for_anidb(index, m.anime.anidb))
        {
            return Some(found);
        }
    }
    for &id in series {
        let owners = index
            .anime_for_series(id, Some(season16))
            .into_iter()
            .filter_map(|anidb| anilist_for_anidb(index, anidb))
            .collect::<BTreeSet<_>>();
        if owners.len() == 1 {
            return owners.into_iter().next();
        }
    }
    (season > 0 && whole.len() == 1)
        .then(|| whole.iter().next().copied())
        .flatten()
}

fn episode_record<'a>(
    items: &'a HashMap<TitleKey, akaru_servers::Item>,
    server: &ServerId,
    show: &ServerItemId,
    card: &EpisodeCard,
) -> Option<&'a akaru_servers::Item> {
    let record = card.availability.iter().find_map(|source| {
        let Availability::ServerItem {
            server: origin,
            item,
            ..
        } = source
        else {
            return None;
        };
        (origin == server).then(|| {
            items.get(&TitleKey::Server {
                server: origin.clone(),
                item: item.clone(),
            })
        })?
    })?;
    (record.kind == akaru_servers::MediaKind::Episode
        && record.series.as_ref().is_none_or(|id| id == show))
    .then_some(record)
}

fn serial(format: Option<MediaFormat>) -> bool {
    matches!(
        format,
        None | Some(MediaFormat::Tv | MediaFormat::TvShort | MediaFormat::Ona)
    )
}

fn owner_at(parts: &[(AniListId, Option<u32>)], position: u32) -> Option<AniListId> {
    let mut remaining = position;

    for &(id, count) in parts {
        match count {
            Some(count) if remaining > count => remaining -= count,
            _ => return Some(id),
        }
    }
    None
}

fn split_in_order(
    parts: &[(AniListId, Option<u32>)],
    episodes: &[(u32, u32)],
) -> HashMap<(u32, u32), AniListId> {
    let mut seasons = BTreeMap::<u32, Vec<u32>>::new();

    for &(season, number) in episodes {
        if season > 0 && number > 0 {
            seasons.entry(season).or_default().push(number);
        }
    }

    let mut owners = HashMap::new();
    let mut before = 0;

    for (season, numbers) in seasons {
        let lowest = numbers.iter().copied().min().unwrap_or(1);
        let highest = numbers.iter().copied().max().unwrap_or(0);
        let absolute = before > 0 && lowest > before;

        for number in numbers {
            let position = if absolute { number } else { before + number };
            if let Some(id) = owner_at(parts, position) {
                owners.insert((season, number), id);
            }
        }
        before = if absolute { highest } else { before + highest };
    }
    owners
}

fn normalized(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn pick_anime(
    names: &[&str],
    year: Option<i32>,
    movie: bool,
    adult: bool,
    media: &[MediaSummary],
) -> Option<AniListId> {
    let wanted = names
        .iter()
        .map(|name| normalized(name))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>();
    let extends = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|rest| rest.starts_with(' '))
    };
    media
        .iter()
        .filter(|m| m.id().get() > 0 && m.kind == Some(MediaKind::Anime))
        .filter(|m| adult || m.is_adult == Some(false))
        .filter(|m| {
            if movie {
                m.format == Some(MediaFormat::Movie)
            } else {
                m.format.is_some() && serial(m.format)
            }
        })
        .filter_map(|m| {
            let titles = m.title.as_ref()?;
            let found = [
                &titles.romaji,
                &titles.english,
                &titles.user_preferred,
                &titles.native,
            ]
            .into_iter()
            .flatten()
            .map(|title| normalized(title))
            .filter(|title| !title.is_empty())
            .collect::<Vec<_>>();
            let exact = found.iter().any(|title| wanted.contains(title));
            let close = found.iter().any(|title| {
                wanted
                    .iter()
                    .any(|name| extends(title, name) || extends(name, title))
            });
            let start = m.start_date.as_ref();
            let released = start.and_then(|d| d.year).or(m.season_year);
            let gap = year.zip(released).map(|(a, b)| (a - b).abs());
            let near = gap.is_some_and(|gap| gap <= 1);

            if !((exact && (gap.is_none() || near)) || (close && near)) {
                return None;
            }

            let date = (
                released.unwrap_or(i32::MAX),
                start.and_then(|d| d.month).unwrap_or(13),
            );
            Some(((!exact, gap.unwrap_or(2), date), m.id()))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, id)| id)
}

impl App {
    fn watch_key(&self, key: &TitleKey) -> TitleKey {
        if !matches!(key, TitleKey::Server { .. }) {
            return key.clone();
        }

        let Some(media) = self.media.as_ref().and_then(|m| m.current_profile()) else {
            return key.clone();
        };
        media
            .items
            .read()
            .get(key)
            .map(|item| {
                crate::catalog_graph::identity(item, &item.ids, self.local.mappings.as_deref())
            })
            .unwrap_or_else(|| key.clone())
    }

    fn mapped_anime(&self, key: &TitleKey) -> Vec<AniListId> {
        let Some(index) = self.local.mappings.as_deref() else {
            return Vec::new();
        };
        let Some(media) = self.media.as_ref().and_then(|m| m.current_profile()) else {
            return Vec::new();
        };
        let items = media.items.read();
        let Some(item) = items.get(key) else {
            return Vec::new();
        };

        if let Some(id) = item.ids.anilist {
            return vec![id];
        }
        crate::catalog_graph::anime_ids(
            &item.ids,
            item.kind == akaru_servers::MediaKind::Movie,
            index,
        )
        .into_iter()
        .collect()
    }

    fn provider_tree_root(&self, key: &TitleKey) -> Option<ServerTitleView> {
        let local = self.local_profile().ok()?;
        let media = self.media.as_ref()?.current_profile()?;

        if media.profile.cancellation().is_cancelled()
            || !self
                .scope
                .current_profile()
                .is_some_and(|p| Arc::ptr_eq(&p, &media.profile))
        {
            return None;
        }

        let items = media.items.read();
        let roots = local.server_titles.read();

        if matches!(key, TitleKey::Server { .. }) {
            return roots
                .get(key)
                .filter(|view| {
                    !view.seasons.snapshot().is_empty()
                        && items
                            .get(key)
                            .is_some_and(|item| item.kind == akaru_servers::MediaKind::Series)
                })
                .cloned();
        }
        roots
            .iter()
            .find(|(raw, view)| {
                !view.seasons.snapshot().is_empty()
                    && items.get(*raw).is_some_and(|item| {
                        item.kind == akaru_servers::MediaKind::Series
                            && (*raw == key
                                || crate::catalog_graph::identity(
                                    item,
                                    &item.ids,
                                    self.local.mappings.as_deref(),
                                ) == *key)
                    })
            })
            .map(|(_, view)| view.clone())
    }

    pub fn supports_watch_order(&self, key: &TitleKey) -> bool {
        match self.watch_key(key) {
            TitleKey::AniList(_) => true,
            TitleKey::Tmdb(tmdb) => tmdb.kind == crate::TmdbKind::Tv,
            TitleKey::Server { .. } => {
                !self.mapped_anime(key).is_empty()
                    || self.local_profile().ok().is_some_and(|local| {
                        local
                            .server_titles
                            .read()
                            .get(key)
                            .is_some_and(|view| !view.seasons.snapshot().is_empty())
                    })
            }
            TitleKey::Custom { .. } => false,
        }
    }

    pub async fn watch_order(&self, key: &TitleKey) -> Option<WatchOrder> {
        let owner = self.scope.current_profile()?;
        let cancelled = owner.cancellation();
        let root = self.provider_tree_root(key);
        let show = root
            .as_ref()
            .map(|root| root.title.card.key.clone())
            .filter(|show| matches!(show, TitleKey::Server { .. }))
            .or_else(|| matches!(key, TitleKey::Server { .. }).then(|| key.clone()));
        let mut seeds = match self.watch_key(key) {
            TitleKey::AniList(id) => vec![id],
            _ => self.mapped_anime(show.as_ref().unwrap_or(key)),
        };

        if seeds.is_empty() && !self.synthetic_catalog {
            seeds = self.searched_anime(key, show.as_ref()).await;
        }

        let library = || {
            let root = self.provider_tree_root(key)?;
            self.provider_order(&root)
        };

        if seeds.is_empty() || self.synthetic_catalog {
            let result = library()?;

            return (!cancelled.is_cancelled()).then_some(result);
        }

        let Some(graph) = self.crawl(&seeds).await else {
            return library().filter(|_| !cancelled.is_cancelled());
        };

        if cancelled.is_cancelled() {
            return None;
        }

        let mut order = self.annotate(&graph, &seeds, show.as_ref());

        if order.entries.is_empty() {
            return library().filter(|_| !cancelled.is_cancelled());
        }
        if let Some(root) = &root {
            order.title = root.title.card.title.clone();
        }
        (!cancelled.is_cancelled()).then_some(order)
    }

    async fn searched_anime(&self, key: &TitleKey, show: Option<&TitleKey>) -> Vec<AniListId> {
        let Some(show) = show else {
            return Vec::new();
        };
        let chosen = self.title_overrides().ok().and_then(|overrides| {
            overrides
                .get(key)
                .or_else(|| overrides.get(show))?
                .source
                .as_deref()?
                .strip_prefix("AniList ")?
                .trim()
                .parse::<u32>()
                .ok()
        });

        if let Some(id) = chosen.filter(|id| *id > 0) {
            return vec![AniListId::new(id)];
        }
        if self.is_offline_mode() {
            return Vec::new();
        }

        let Some((title, year, movie)) = self
            .media
            .as_ref()
            .and_then(|m| m.current_profile())
            .and_then(|media| {
                let items = media.items.read();
                let item = items.get(show)?;
                matches!(
                    item.kind,
                    akaru_servers::MediaKind::Series | akaru_servers::MediaKind::Movie
                )
                .then(|| {
                    (
                        item.title.trim().to_owned(),
                        item.year
                            .and_then(|y| i32::try_from(y).ok())
                            .filter(|y| *y > 0),
                        item.kind == akaru_servers::MediaKind::Movie,
                    )
                })
            })
        else {
            return Vec::new();
        };

        if title.is_empty() {
            return Vec::new();
        }

        let Some(owner) = self.scope.current_profile() else {
            return Vec::new();
        };
        let cancelled = owner.cancellation();
        let Ok(profile) = self.tracking() else {
            return Vec::new();
        };
        let Ok(client) = profile.anilist() else {
            return Vec::new();
        };
        let search = client.browse(
            BrowseFilter {
                kind: MediaKind::Anime,
                search: Some(title.clone()),
                ..BrowseFilter::default()
            },
            Page {
                number: 1,
                size: 10,
            },
        );

        let reply = tokio::select! {
            biased;
            () = cancelled.cancelled() => return Vec::new(),
            reply = tokio::time::timeout(Duration::from_secs(8), search) => reply,
        };
        let Ok(Ok(page)) = reply else {
            return Vec::new();
        };
        pick_anime(
            &[title.as_str()],
            year,
            movie,
            profile.allows_adult_content(),
            &page.media,
        )
        .into_iter()
        .collect()
    }

    async fn crawl(&self, seeds: &[AniListId]) -> Option<Graph> {
        let owner = self.scope.current_profile()?;
        let cancelled = owner.cancellation();
        let profile = self.tracking().ok()?;
        let client = profile.anilist().ok()?;
        let adult = profile.allows_adult_content();
        let offline = self.is_offline_mode();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        let mut graph = Graph::default();
        let mut story = seeds.iter().copied().collect::<VecDeque<_>>();
        let mut side = VecDeque::new();
        let mut visited = HashSet::new();
        let mut queries = 0;

        while let Some(id) = story.pop_front().or_else(|| side.pop_front()) {
            if !visited.insert(id) {
                continue;
            }
            if queries >= QUERIES {
                graph.partial = true;
                break;
            }
            queries += 1;
            if !offline && self.is_offline_mode() {
                return None;
            }

            let reply = tokio::select! {
                biased;
                () = cancelled.cancelled() => return None,
                response = tokio::time::timeout_at(deadline, client.watch_relations(id, offline)) => response,
            };
            let Ok(Ok(Some(page))) = reply else {
                graph.partial = true;
                if reply.is_err() {
                    break;
                }
                continue;
            };

            if page.summary.id() != id {
                graph.partial = true;
                continue;
            }

            let Some((_, next)) = graph.absorb(page, adult) else {
                continue;
            };
            for (other, relation) in next {
                if visited.contains(&other) {
                    continue;
                }
                match relation {
                    MediaRelation::Prequel | MediaRelation::Sequel | MediaRelation::Parent => {
                        story.push_back(other)
                    }
                    MediaRelation::SideStory => side.push_back(other),
                    _ => {}
                }
            }
        }
        graph.partial |= !story.is_empty() || !side.is_empty();
        (!graph.nodes.is_empty()).then_some(graph)
    }

    fn annotate(
        &self,
        graph: &Graph,
        seeds: &[AniListId],
        opened: Option<&TitleKey>,
    ) -> WatchOrder {
        let arranged = graph.arrange(seeds);
        let wanted = arranged
            .iter()
            .map(|&(i, ..)| graph.nodes[i].id)
            .collect::<HashSet<_>>();
        let parts = arranged
            .iter()
            .filter(|&&(i, step, ..)| step.is_some() && serial(graph.nodes[i].format))
            .map(|&(i, ..)| (graph.nodes[i].id, graph.nodes[i].episodes))
            .collect::<Vec<_>>();

        let Spans {
            found: spans,
            specials,
        } = self.library_spans(&wanted, &parts, opened);
        let progress = self.list_progress();
        let local = self.local_profile().ok();

        let mut entries = arranged
            .into_iter()
            .map(|(index, step, after, relation)| {
                let node = &graph.nodes[index];
                let key = TitleKey::AniList(node.id);
                let span = spans.get(&node.id);

                let available = span.is_some()
                    || local
                        .as_ref()
                        .is_some_and(|l| l.visible_files(Some(&key)).is_ok_and(|f| !f.is_empty()));
                WatchEntry {
                    current: match opened {
                        Some(_) => span.is_some_and(|(_, opened)| *opened),
                        None => seeds.contains(&node.id),
                    },
                    key,
                    title: node.title.clone(),
                    format: format_label(node.format).to_owned(),
                    release: node.release.clone(),
                    episodes: node.episodes,
                    step,
                    relation: relation.to_owned(),
                    after,
                    available,
                    library: span.map(|(span, _)| span.clone()),
                    list: progress.get(&node.id).copied(),
                    cover: node.cover.clone(),
                    banner: node.banner.clone(),
                }
            })
            .collect::<Vec<_>>();

        if let Some(specials) = specials {
            let after = entries
                .iter()
                .filter(|e| e.library.is_some())
                .filter_map(|e| e.step.or(e.after))
                .max()
                .or_else(|| entries.iter().filter_map(|e| e.step).max());
            let at = entries
                .iter()
                .rposition(|e| after.is_some() && (e.step == after || e.after == after))
                .map_or(entries.len(), |i| i + 1);

            entries.insert(
                at,
                WatchEntry {
                    key: specials.key,
                    title: specials.title,
                    format: String::new(),
                    release: String::new(),
                    episodes: Some(specials.span.total),
                    step: None,
                    relation: "From your library".to_owned(),
                    after,
                    current: false,
                    available: true,
                    library: Some(specials.span),
                    list: None,
                    cover: specials.cover,
                    banner: specials.banner,
                },
            );
        }
        WatchOrder {
            title: entries
                .iter()
                .find(|e| e.step == Some(1))
                .map(|e| e.title.clone())
                .unwrap_or_default(),
            entries,
            partial: graph.partial,
            library_only: false,
        }
    }

    fn list_progress(&self) -> HashMap<AniListId, ListProgress> {
        let Ok(profile) = self.tracking() else {
            return HashMap::new();
        };
        let Ok(client) = profile.anilist() else {
            return HashMap::new();
        };
        client
            .snapshot(crate::anilist::active_scope(&client), MediaKind::Anime)
            .ok()
            .map(|list| {
                list.entries
                    .into_iter()
                    .map(|e| {
                        (
                            e.key.id,
                            ListProgress {
                                status: e.status,
                                progress: e.progress,
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn library_spans(
        &self,
        wanted: &HashSet<AniListId>,
        parts: &[(AniListId, Option<u32>)],
        opened: Option<&TitleKey>,
    ) -> Spans {
        let mut builders: HashMap<AniListId, SpanBuilder> = HashMap::new();
        let index = self.local.mappings.as_deref();
        let (Ok(local), Some(media)) = (
            self.local_profile(),
            self.media.as_ref().and_then(|m| m.current_profile()),
        ) else {
            return Spans::default();
        };
        let items = media.items.read();
        let roots = local.server_titles.read();
        let mut claimed = HashSet::new();

        for (show, view) in roots.iter() {
            let Some(index) = index else {
                break;
            };
            let Some(item) = items.get(show) else {
                continue;
            };
            let TitleKey::Server {
                server,
                item: show_id,
            } = show
            else {
                continue;
            };

            if item.kind == akaru_servers::MediaKind::Movie {
                let TitleKey::AniList(id) =
                    crate::catalog_graph::identity(item, &item.ids, Some(index))
                else {
                    continue;
                };

                if !wanted.contains(&id) {
                    continue;
                }

                let episodes = view.title.episodes.snapshot();
                let builder = builders.entry(id).or_default();

                builder.opened |= opened == Some(show);
                builder.episodes.push((1, 1, item.played));
                builder.seasons.insert(1);
                if !item.played {
                    builder.next = episodes.front().map(|card| (1, 1, card.clone()));
                }
                continue;
            }
            if item.kind != akaru_servers::MediaKind::Series {
                continue;
            }

            let whole = crate::catalog_graph::anime_ids(&item.ids, false, index);

            if !whole.iter().any(|id| wanted.contains(id)) && item.ids.anilist.is_none() {
                continue;
            }

            let series = series_ids(&item.ids);
            for season in view.seasons.snapshot().iter() {
                let Some(number) = season.number else {
                    continue;
                };
                for card in season.episodes.snapshot().iter() {
                    let Some(record) = episode_record(&items, server, show_id, card) else {
                        continue;
                    };
                    let Some(episode) = record.episode else {
                        continue;
                    };
                    let season_number = record.season.unwrap_or(number);

                    let owner =
                        item.ids.anilist.filter(|_| whole.len() <= 1).or_else(|| {
                            episode_owner(index, &series, &whole, season_number, episode)
                        });
                    let Some(owner) = owner.filter(|id| wanted.contains(id)) else {
                        continue;
                    };

                    if opened == Some(show) {
                        claimed.insert((season_number, episode));
                    }

                    let builder = builders.entry(owner).or_default();

                    builder.opened |= opened == Some(show);
                    builder.add(season_number, episode, record.played, card, &season.key);
                }
            }
        }

        let mut specials = None;

        if let Some(
            show @ TitleKey::Server {
                server,
                item: show_id,
            },
        ) = opened
            && let Some(view) = roots.get(show)
            && items
                .get(show)
                .is_some_and(|item| item.kind == akaru_servers::MediaKind::Series)
        {
            let seasons = view.seasons.snapshot();
            let mut listed = Vec::new();

            for season in seasons.iter() {
                let Some(number) = season.number else {
                    continue;
                };
                for card in season.episodes.snapshot().iter() {
                    let Some(record) = episode_record(&items, server, show_id, card) else {
                        continue;
                    };
                    let Some(episode) = record.episode else {
                        continue;
                    };

                    let at = (record.season.unwrap_or(number), episode);
                    if !claimed.contains(&at) {
                        listed.push((at, record.played, card.clone(), season));
                    }
                }
            }
            if !claimed.iter().any(|&(season, _)| season > 0) {
                let owners = split_in_order(
                    parts,
                    &listed.iter().map(|(at, ..)| *at).collect::<Vec<_>>(),
                );
                for ((season, number), played, card, from) in &listed {
                    let Some(owner) = owners.get(&(*season, *number)) else {
                        continue;
                    };
                    let builder = builders.entry(*owner).or_default();

                    builder.opened = true;
                    builder.add(*season, *number, *played, card, &from.key);
                }
            }

            let mut extra = SpanBuilder::default();
            let mut first = None;

            for ((season, number), played, card, from) in &listed {
                if *season == 0 {
                    first.get_or_insert(*from);
                    extra.add(0, *number, *played, card, &from.key);
                }
            }
            if let Some(from) = first {
                specials = Some(LibraryExtra {
                    key: from.key.clone(),
                    title: if from.name.trim().is_empty() {
                        "Specials".to_owned()
                    } else {
                        from.name.clone()
                    },
                    span: extra.finish(),
                    cover: view.title.card.artwork.poster.clone(),
                    banner: view.title.card.artwork.backdrop.clone(),
                });
            }
        }
        Spans {
            found: builders
                .into_iter()
                .filter(|(_, b)| !b.episodes.is_empty())
                .map(|(id, b)| {
                    let opened = b.opened;
                    (id, (b.finish(), opened))
                })
                .collect(),
            specials,
        }
    }

    fn provider_order(&self, root: &ServerTitleView) -> Option<WatchOrder> {
        let card = &root.title.card;
        let TitleKey::Server { server, item: show } = &card.key else {
            return None;
        };
        let media = self.media.as_ref()?.current_profile()?;
        let items = media.items.read();
        let mut seasons = root.seasons.snapshot().iter().cloned().collect::<Vec<_>>();

        seasons.sort_by_key(|s| (s.number == Some(0), s.number, s.key.clone()));

        let mut order = WatchOrder {
            title: card.title.clone(),
            library_only: true,
            ..WatchOrder::default()
        };
        let mut step = 0;

        for season in seasons {
            if media.profile.cancellation().is_cancelled() {
                return None;
            }

            let TitleKey::Server {
                server: source,
                item: season_id,
            } = &season.key
            else {
                continue;
            };

            if order.entries.len() >= NODES {
                order.partial = true;
                break;
            }
            if source != server || season_id == show {
                continue;
            }

            let Some(item) = items.get(&season.key) else {
                continue;
            };

            if item.kind != akaru_servers::MediaKind::Season
                || item.series.as_ref().is_some_and(|id| id != show)
            {
                continue;
            }

            let Some(number) = season.number else {
                order.partial = true;
                continue;
            };
            let mut builder = SpanBuilder::default();

            for episode in season.episodes.snapshot().iter() {
                let Some(record) = episode.availability.iter().find_map(|s| {
                    let Availability::ServerItem {
                        server: origin,
                        item,
                        ..
                    } = s
                    else {
                        return None;
                    };

                    if origin != server {
                        return None;
                    }
                    items.get(&TitleKey::Server {
                        server: origin.clone(),
                        item: item.clone(),
                    })
                }) else {
                    continue;
                };

                if record.kind != akaru_servers::MediaKind::Episode
                    || record.season.is_some_and(|n| n != number)
                    || record.series.as_ref().is_some_and(|id| id != show)
                    || record
                        .parent
                        .as_ref()
                        .is_some_and(|id| id != season_id && id != show)
                {
                    continue;
                }

                let Some(episode_number) = record.episode else {
                    continue;
                };

                builder.add(number, episode_number, record.played, episode, &season.key);
            }

            let specials = number == 0;
            let fallback = if specials {
                "Specials".to_owned()
            } else {
                format!("Season {number}")
            };
            let span = (!builder.episodes.is_empty()).then(|| builder.finish());
            let last = order.entries.iter().filter_map(|e| e.step).next_back();

            if !specials {
                step += 1;
            }
            order.entries.push(WatchEntry {
                key: season.key.clone(),
                title: if season.name.is_empty() {
                    fallback.clone()
                } else {
                    season.name.clone()
                },
                format: fallback,
                release: String::new(),
                episodes: span.as_ref().map(|s| s.total),
                step: (!specials).then_some(step),
                relation: if specials { "Specials" } else { "" }.to_owned(),
                after: if specials { last } else { None },
                current: false,
                available: span.is_some() && media.session(server).is_ok(),
                library: span,
                list: None,
                cover: card.artwork.poster.clone(),
                banner: card.artwork.backdrop.clone(),
            });
        }
        (!order.entries.is_empty()).then_some(order)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn summary(id: u32, format: &str, year: i32, month: u32) -> Value {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../akaru-anilist/tests/fixtures/public-anime.json"
        ))
        .unwrap();
        let mut node = fixture["data"]["Media"].clone();

        node["id"] = json!(id);
        node["isAdult"] = json!(false);
        node["format"] = json!(format);
        node["title"]["userPreferred"] = json!(format!("Title {id}"));
        node["startDate"] = json!({"year": year, "month": month, "day": 1});
        node["seasonYear"] = json!(year);
        node["season"] = Value::Null;
        node
    }

    fn page(node: Value, edges: &[(&str, Value)]) -> akaru_anilist::WatchRelations {
        let mut root = node;

        root["relations"] = json!({"edges": edges
            .iter()
            .map(|(kind, node)| json!({"relationType": kind, "node": node}))
            .collect::<Vec<_>>()});
        serde_json::from_value(root).unwrap()
    }

    fn seraph() -> Graph {
        let first = summary(1, "TV", 2015, 4);
        let second = summary(2, "TV", 2015, 10);
        let shorts = summary(3, "SPECIAL", 2015, 6);
        let ova = summary(4, "OVA", 2016, 1);
        let alternate = summary(5, "TV", 2020, 1);
        let mut graph = Graph::default();

        graph.absorb(
            page(
                second.clone(),
                &[("PREQUEL", first.clone()), ("SIDE_STORY", ova.clone())],
            ),
            false,
        );
        graph.absorb(
            page(
                first.clone(),
                &[
                    ("SEQUEL", second.clone()),
                    ("SIDE_STORY", shorts.clone()),
                    ("ALTERNATIVE", alternate),
                ],
            ),
            false,
        );
        graph.absorb(page(ova, &[("PARENT", second)]), false);
        graph
    }

    #[test]
    fn main_story_follows_sequels_by_release_and_extras_follow_their_season() {
        let graph = seraph();
        let order = graph
            .arrange(&[AniListId::new(2), AniListId::new(1)])
            .into_iter()
            .map(|(i, step, after, relation)| (graph.nodes[i].id.get(), step, after, relation))
            .collect::<Vec<_>>();

        assert_eq!(
            order,
            [
                (1, Some(1), None, ""),
                (3, None, Some(1), "Side story"),
                (5, None, Some(1), "Alternate version"),
                (2, Some(2), None, ""),
                (4, None, Some(2), "Side story"),
            ]
        );
    }

    #[test]
    fn opening_an_extra_still_builds_the_main_story_around_it() {
        let graph = seraph();
        let order = graph.arrange(&[AniListId::new(4)]);

        let steps = order
            .iter()
            .filter(|(_, step, ..)| step.is_some())
            .map(|&(i, ..)| graph.nodes[i].id.get())
            .collect::<Vec<_>>();

        assert_eq!(steps, [1, 2]);
    }

    fn entry(
        step: Option<u32>,
        list: Option<(ListStatus, u32)>,
        library: Option<(u32, u32)>,
    ) -> WatchEntry {
        WatchEntry {
            key: TitleKey::AniList(AniListId::new(1)),
            title: String::new(),
            format: String::new(),
            release: String::new(),
            episodes: Some(12),
            step,
            relation: String::new(),
            after: None,
            current: false,
            available: library.is_some(),
            library: library.map(|(watched, total)| LibrarySpan {
                watched,
                total,
                ..LibrarySpan::default()
            }),
            list: list.map(|(status, progress)| ListProgress { status, progress }),
            cover: None,
            banner: None,
        }
    }

    #[test]
    fn up_next_continues_the_story_after_the_last_watched_season() {
        let order = |entries| WatchOrder {
            entries,
            ..WatchOrder::default()
        };
        let fresh = order(vec![
            entry(Some(1), None, Some((0, 12))),
            entry(Some(2), None, None),
        ]);

        assert_eq!(fresh.up_next(), Some(0));

        let finished_first = order(vec![
            entry(Some(1), None, Some((12, 12))),
            entry(None, None, None),
            entry(Some(2), Some((ListStatus::Planning, 0)), None),
        ]);

        assert_eq!(finished_first.up_next(), Some(2));

        let halfway = order(vec![
            entry(Some(1), Some((ListStatus::Completed, 12)), None),
            entry(Some(2), None, Some((9, 12))),
        ]);

        assert_eq!(halfway.up_next(), Some(1));
        assert!((halfway.entries[1].fraction() - 0.75).abs() < 0.001);

        let done = order(vec![entry(
            Some(1),
            Some((ListStatus::Completed, 12)),
            None,
        )]);

        assert_eq!(done.up_next(), None);
    }

    #[test]
    fn library_spans_describe_where_each_entry_lives() {
        let card = EpisodeCard {
            title_key: TitleKey::AniList(AniListId::new(1)),
            reference: crate::EpisodeRef::Main { number: 1 },
            season: None,
            title: String::new(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
            availability: Vec::new(),
        };
        let key = TitleKey::AniList(AniListId::new(9));
        let mut second = SpanBuilder::default();

        for n in 13..=24 {
            second.add(1, n, n < 22, &card, &key);
        }

        let span = second.finish();

        assert_eq!(span.label, "Season 1 · Episodes 13–24");
        assert_eq!((span.watched, span.total), (9, 12));
        assert!(span.next.is_some());

        let mut specials = SpanBuilder::default();

        specials.add(0, 3, true, &card, &key);

        let span = specials.finish();

        assert_eq!(span.label, "Specials · Episode 3");
        assert!(span.next.is_none());
    }

    #[test]
    fn release_labels_prefer_the_broadcast_season() {
        let date = ReleaseDate {
            year: Some(2015),
            month: Some(4),
            day: Some(4),
        };

        assert_eq!(
            release(Some(&date), Some(MediaSeason::Spring), Some(2015)),
            "Spring 2015"
        );
        assert_eq!(release(Some(&date), None, None), "2015");
        assert_eq!(release(None, None, None), "");
    }

    #[test]
    fn one_library_season_splits_between_the_entries_it_contains() {
        use akaru_ids::{Dataset, Entry, EntryKind, EpisodeRule, EpisodeRuleKind};

        let show = SeriesId::Tvdb(100);
        let cour = |anidb, offset| EpisodeRule {
            series: show,
            series_season: 1,
            anidb,
            anidb_season: 1,
            kind: EpisodeRuleKind::Range {
                start: 1,
                end: Some(12),
                offset,
            },
        };
        let entry = |anidb, anilist| Entry {
            ids: vec![CatalogId::AniDb(anidb), CatalogId::AniList(anilist)],
            kind: EntryKind::Tv,
            tvdb_season: Some(1),
            tmdb_season: None,
        };

        let index = Dataset::new(
            vec![entry(10, 1), entry(11, 2)],
            vec![cour(10, 0), cour(11, 12)],
        )
        .index();
        let whole = BTreeSet::from([AniListId::new(1), AniListId::new(2)]);

        let owner = |n| episode_owner(&index, &[show], &whole, 1, n).map(|id| id.get());

        assert_eq!(owner(5), Some(1));
        assert_eq!(owner(17), Some(2));
        assert_eq!(owner(30), None);
    }

    #[test]
    fn library_episodes_split_across_the_story_by_episode_count() {
        let id = |n| AniListId::new(n);
        let parts = [(id(1), Some(12)), (id(2), Some(12))];
        let one_season = (1..=24).map(|n| (1, n)).collect::<Vec<_>>();

        let owners = split_in_order(&parts, &one_season);

        assert_eq!(owners[&(1, 12)], id(1));
        assert_eq!(owners[&(1, 13)], id(2));
        assert_eq!(owners[&(1, 24)], id(2));

        let two_seasons = [(1, 1), (1, 12), (2, 1), (2, 12), (0, 1)];
        let owners = split_in_order(&parts, &two_seasons);

        assert_eq!(owners[&(1, 12)], id(1));
        assert_eq!(owners[&(2, 1)], id(2));
        assert!(!owners.contains_key(&(0, 1)));

        let absolute = [(1, 1), (1, 12), (2, 13), (2, 24)];
        let owners = split_in_order(&parts, &absolute);

        assert_eq!(owners[&(2, 13)], id(2));
        assert_eq!(owners[&(2, 24)], id(2));

        let airing = [(id(1), Some(12)), (id(2), None)];
        let owners = split_in_order(&airing, &[(3, 40)]);

        assert_eq!(owners[&(3, 40)], id(2));
        assert!(split_in_order(&parts, &[(1, 30)]).is_empty());
    }

    #[test]
    fn library_titles_find_the_first_season_on_anilist() {
        let media = |id: u32, format: &str, year: i32, month: u32, romaji: &str, english: &str| {
            let mut node = summary(id, format, year, month);

            node["title"] = json!({
                "romaji": romaji,
                "english": english,
                "native": null,
                "userPreferred": romaji,
            });
            serde_json::from_value::<MediaSummary>(node).unwrap()
        };
        let results = [
            media(
                2,
                "TV",
                2015,
                10,
                "Owari no Seraph: Nagoya Kessen-hen",
                "Seraph of the End: Battle in Nagoya",
            ),
            media(
                1,
                "TV",
                2015,
                4,
                "Owari no Seraph",
                "Seraph of the End: Vampire Reign",
            ),
            media(3, "MOVIE", 2015, 4, "Owari no Seraph Movie", "Seraph Movie"),
        ];
        let pick = |names: &[&str], year, movie| {
            pick_anime(names, year, movie, false, &results).map(|id| id.get())
        };

        assert_eq!(pick(&["Seraph of the End"], Some(2015), false), Some(1));
        assert_eq!(pick(&["Owari no Seraph"], None, false), Some(1));
        assert_eq!(pick(&["Seraph of the End"], None, false), None);
        assert_eq!(pick(&["Seraph of the End"], Some(2019), false), None);
        assert_eq!(pick(&["Some Other Show"], Some(2015), false), None);
        assert_eq!(pick(&["Owari no Seraph Movie"], Some(2015), true), Some(3));
    }
}
