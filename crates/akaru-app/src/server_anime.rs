use std::{collections::BTreeSet, sync::Arc, time::Duration};

use akaru_anilist::{AniList, MediaFormat, MediaKind, MediaRelation, MediaStatus};
use akaru_metadata::{AniZipProvider, TvdbAnimeMap};
use akaru_store::{ReadCache, Store};
use akaru_types::{AniListId, TvdbId};

const MAP_TTL: Duration = Duration::from_secs(60 * 60 * 24);
const MAX_PARTS: usize = 6;

pub(crate) struct ServerAnime {
    zip: AniZipProvider,
    cache: ReadCache,
}

impl ServerAnime {
    pub(crate) fn new(zip: AniZipProvider, store: Arc<Store>) -> Self {
        Self {
            zip,
            cache: ReadCache::new(
                store,
                "server_anime_maps_v1",
                "server_anime_maps_lru_v1",
                MAP_TTL,
                8 * 1024 * 1024,
            ),
        }
    }

    async fn part(&self, series: TvdbId, anime: Option<AniListId>) -> Option<TvdbAnimeMap> {
        let key = format!("{series}:{}", anime.map_or(0, |id| id.get()));

        if let Some(bytes) = self.cache.get(&key, MAP_TTL)
            && let Ok(cached) = serde_json::from_slice::<Option<TvdbAnimeMap>>(&bytes)
        {
            return cached;
        }

        let result = self.zip.tvdb_episode_map(series, anime).await.ok()?;

        if let Ok(bytes) = serde_json::to_vec(&result) {
            self.cache.put(&key, bytes);
        }
        result
    }

    pub(crate) async fn target(
        &self,
        profile: &crate::TrackingProfile,
        client: &AniList,
        show: &akaru_servers::Item,
        item: &akaru_servers::Item,
    ) -> Option<akaru_anilist::ProgressTarget> {
        let series = show.ids.tvdb?;
        let season = u16::try_from(item.season?).ok()?;
        let number = u16::try_from(item.episode?).ok()?;
        let episode_id = item.ids.tvdb.filter(|id| *id != series);
        let cancel = profile.scope.cancellation();

        let (id, number, total) = tokio::select! {
            biased;
            () = cancel.cancelled() => None,
            found = tokio::time::timeout(Duration::from_secs(4), self.resolve(client, series, episode_id, season, number)) => found.ok().flatten(),
        }?;
        Some(akaru_anilist::ProgressTarget {
            key: crate::AniListKey::anime(id),
            number,
            total,
        })
    }

    pub(crate) async fn resolve(
        &self,
        client: &AniList,
        series: TvdbId,
        episode_id: Option<TvdbId>,
        season: u16,
        number: u16,
    ) -> Option<(AniListId, u32, Option<u32>)> {
        if season == 0 || number == 0 {
            return None;
        }

        let mut next = None;
        let mut visited = BTreeSet::new();

        for _ in 0..MAX_PARTS {
            let map = self.part(series, next).await?;

            if !visited.insert(map.anime) {
                return None;
            }

            let page = client.watch_relations(map.anime, false).await.ok()??;

            if page.summary.id() != map.anime
                || page.summary.kind != Some(MediaKind::Anime)
                || !serial(page.summary.format)
            {
                return None;
            }
            match locate(&map, episode_id, (season, number))? {
                Location::Found(progress) => {
                    let total = page
                        .summary
                        .episodes
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| *n > 0);

                    if total.is_some_and(|total| {
                        let highest = map.episodes.keys().next_back().copied().unwrap_or_default();
                        highest > total
                            || (highest < total
                                && page.summary.status == Some(MediaStatus::Finished))
                    }) {
                        return None;
                    }
                    return Some((map.anime, progress, total));
                }
                Location::Outside(direction) => {
                    let candidates: BTreeSet<_> = page
                        .relations?
                        .edges
                        .into_iter()
                        .filter(|edge| edge.relation_type == Some(direction))
                        .filter_map(|edge| edge.node)
                        .filter(|node| node.kind == Some(MediaKind::Anime) && serial(node.format))
                        .map(|node| node.id())
                        .collect();

                    if candidates.len() != 1 {
                        return None;
                    }
                    next = candidates.first().copied();
                }
            }
        }
        None
    }
}

fn serial(format: Option<MediaFormat>) -> bool {
    matches!(
        format,
        Some(MediaFormat::Tv | MediaFormat::TvShort | MediaFormat::Ona)
    )
}

enum Location {
    Found(u32),
    Outside(MediaRelation),
}

fn locate(map: &TvdbAnimeMap, id: Option<TvdbId>, wanted: (u16, u16)) -> Option<Location> {
    let mut hits = map.episodes.iter().filter(|(_, ep)| {
        let coords = ep.season.zip(ep.number);
        match id {
            Some(wanted_id) => ep.id == Some(wanted_id.get()),
            None => coords == Some(wanted),
        }
    });

    if let Some((&number, _)) = hits.next() {
        return hits.next().is_none().then_some(Location::Found(number));
    }

    let coords: BTreeSet<_> = map
        .episodes
        .values()
        .filter_map(|ep| ep.season.zip(ep.number))
        .collect();
    if wanted < *coords.first()? {
        Some(Location::Outside(MediaRelation::Prequel))
    } else if wanted > *coords.last()? {
        Some(Location::Outside(MediaRelation::Sequel))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use akaru_metadata::TvdbEpisode;

    use super::*;
    #[test]
    fn missing_conflicting_and_duplicate_coordinates_never_mark_an_unverified_episode() {
        let series = TvdbId::new(289906);
        let mut map = TvdbAnimeMap {
            anime: AniListId::new(20993),
            series,
            episodes: [(
                12,
                TvdbEpisode {
                    id: Some(5452569),
                    season: Some(1),
                    number: Some(24),
                },
            )]
            .into(),
        };

        assert!(matches!(
            locate(&map, None, (1, 24)),
            Some(Location::Found(12))
        ));
        assert!(matches!(
            locate(&map, Some(TvdbId::new(5452569)), (2, 12)),
            Some(Location::Found(12))
        ));
        assert!(locate(&map, Some(TvdbId::new(999)), (1, 24)).is_none());

        map.episodes.insert(
            1,
            TvdbEpisode {
                id: None,
                season: Some(1),
                number: Some(24),
            },
        );

        assert!(locate(&map, None, (1, 24)).is_none());
        assert!(locate(&map, Some(TvdbId::new(999)), (1, 24)).is_none());
    }
}
