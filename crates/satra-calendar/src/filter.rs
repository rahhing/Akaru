use std::collections::BTreeSet;

use satra_types::{AniListId, TitleKey};

use crate::{CalendarEntry, CalendarSourceKind, ReleaseFilter, ReleaseKind, TimeRange};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum TitleGroupKey {
    AniList(AniListId),
    Title(TitleKey),
    Unmatched {
        source: CalendarSourceKind,
        title: String,
    },
}

impl TitleGroupKey {
    fn of(entry: &CalendarEntry) -> Self {
        if let Some(id) = entry.anilist_id.or(match entry.title_key {
            Some(TitleKey::AniList(id)) => Some(id),
            _ => None,
        }) {
            return Self::AniList(id);
        }

        if let Some(key) = &entry.title_key {
            return Self::Title(key.clone());
        }

        Self::Unmatched {
            source: entry.source.clone(),
            title: entry.title.to_ascii_lowercase(),
        }
    }
}

pub fn merge_and_filter<T>(
    entries: impl IntoIterator<Item = T>,
    entry: impl Fn(&T) -> &CalendarEntry,
    range: Option<TimeRange>,
    filter: ReleaseFilter,
) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut coverage = BTreeSet::new();
    let mut deduped = Vec::new();

    for value in entries {
        let item = entry(&value);

        if range.is_some_and(|window| !window.contains(item.air_time)) {
            continue;
        }

        let group = TitleGroupKey::of(item);

        if seen.insert((group.clone(), item.episode_number, item.release_kind)) {
            coverage.insert((group, item.release_kind));
            deduped.push(value);
        }
    }

    deduped.retain(|value| {
        let item = entry(value);

        match (filter, item.release_kind) {
            (ReleaseFilter::Both, _) => true,
            (ReleaseFilter::SubOnly, kind) => kind == ReleaseKind::Sub,
            (ReleaseFilter::DubOnly, kind) => kind == ReleaseKind::Dub,
            (ReleaseFilter::PreferSub, ReleaseKind::Dub) => {
                !coverage.contains(&(TitleGroupKey::of(item), ReleaseKind::Sub))
            }
            (ReleaseFilter::PreferDub, ReleaseKind::Sub) => {
                !coverage.contains(&(TitleGroupKey::of(item), ReleaseKind::Dub))
            }
            _ => true,
        }
    });
    deduped.sort_by(|left, right| {
        let left = entry(left);
        let right = entry(right);

        left.air_time
            .cmp(&right.air_time)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.episode_number.cmp(&right.episode_number))
            .then_with(|| left.release_kind.cmp(&right.release_kind))
    });

    deduped
}
