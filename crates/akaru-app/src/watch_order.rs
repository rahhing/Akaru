//! Relationship evidence, not a fictional timeline. Dates are AniList start dates.
//! Server seasons stay in the selected server's namespace and do not imply release dates.
use crate::{AniListId, App, Availability, ServerTitleView, TitleKey};
use akaru_anilist::{ListStatus, MediaFormat, MediaKind, MediaRelation, MediaSummary, ReleaseDate};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};
const NODES: usize = 48;
const EDGES: usize = 96;
const QUERIES: usize = 6;

#[derive(Clone, Debug, Default)]
pub struct WatchOrder {
    pub nodes: Vec<WatchNode>,
    pub edges: Vec<WatchEdge>,
    pub partial: bool,
}
#[derive(Clone, Debug)]
pub struct WatchNode {
    pub key: TitleKey,
    pub title: String,
    pub format: String,
    pub release: String,
    pub progress: String,
    /// Positive evidence of an indexed copy only. False is unknown, not missing.
    pub available: bool,
    pub cover: Option<String>,
}
#[derive(Clone, Debug)]
pub struct WatchEdge {
    pub from: usize,
    pub to: usize,
    pub kind: String,
}

fn release(date: Option<&ReleaseDate>) -> String {
    let Some(date) = date else {
        return String::new();
    };
    let Some(year) = date.year.filter(|n| (1..=9999).contains(n)) else {
        return String::new();
    };
    let Some(month) = date.month.filter(|n| (1..=12).contains(n)) else {
        return format!("{year:04}");
    };
    let valid = date.day.and_then(|day| {
        time::Date::from_calendar_date(
            year,
            time::Month::try_from(month as u8).ok()?,
            day.try_into().ok()?,
        )
        .ok()
    });
    valid.map_or_else(
        || format!("{year:04}-{month:02}"),
        |d| format!("{year:04}-{month:02}-{:02}", d.day()),
    )
}
fn node(summary: &MediaSummary, adult: bool) -> Option<WatchNode> {
    if summary.id().get() == 0
        || summary.kind != Some(MediaKind::Anime)
        || (!adult && summary.is_adult != Some(false))
    {
        return None;
    }
    let title = summary.title.as_ref()?;
    let title = [
        &title.user_preferred,
        &title.english,
        &title.romaji,
        &title.native,
    ]
    .into_iter()
    .filter_map(|s| s.as_deref())
    .map(str::trim)
    .find(|s| !s.is_empty())?;
    let format = match summary.format {
        Some(MediaFormat::Movie) => "Movie",
        Some(MediaFormat::Tv) => "TV",
        Some(MediaFormat::TvShort) => "TV short",
        Some(MediaFormat::Ova) => "OVA",
        Some(MediaFormat::Ona) => "ONA",
        Some(MediaFormat::Special) => "Special",
        None => "Anime",
        _ => return None,
    };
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
    Some(WatchNode {
        key: TitleKey::AniList(summary.id()),
        title: title.to_owned(),
        format: format.to_owned(),
        release: release(summary.start_date.as_ref()),
        progress: String::new(),
        available: false,
        cover,
    })
}
fn relation(kind: MediaRelation) -> Option<&'static str> {
    use MediaRelation::*;
    Some(match kind {
        Prequel => "Prequel",
        Sequel => "Sequel",
        Parent => "Parent",
        SideStory => "Side story",
        SpinOff => "Spin-off",
        Summary => "Summary",
        Alternative => "Alternative",
        Compilation => "Compilation",
        Contains => "Contains",
        _ => return None,
    })
}

impl WatchOrder {
    fn link(&mut self, from: usize, next: WatchNode, kind: &str) {
        let known = self.nodes.iter().position(|n| n.key == next.key);
        if let Some(to) = known
            && (from == to
                || self
                    .edges
                    .iter()
                    .any(|e| (e.from == from && e.to == to) || (e.from == to && e.to == from)))
        {
            return;
        }
        if self.edges.len() >= EDGES || (known.is_none() && self.nodes.len() >= NODES) {
            self.partial = true;
            return;
        }
        let to = known.unwrap_or_else(|| {
            self.nodes.push(next);
            self.nodes.len() - 1
        });
        self.edges.push(WatchEdge {
            from,
            to,
            kind: kind.to_owned(),
        });
    }
    fn absorb(
        &mut self,
        id: AniListId,
        from: usize,
        page: akaru_anilist::WatchRelations,
        adult: bool,
    ) -> Option<()> {
        if page.summary.id() != id {
            return None;
        }
        let root = node(&page.summary, adult)?;
        if self.nodes.is_empty() {
            self.nodes.push(root)
        }
        if self.nodes.get(from)?.key != TitleKey::AniList(id) {
            return None;
        }
        let Some(mut relations) = page.relations else {
            self.partial = true;
            return Some(());
        };
        relations.edges.sort_by_key(|e| {
            !matches!(
                e.relation_type,
                Some(MediaRelation::Prequel | MediaRelation::Sequel)
            )
        });
        for edge in relations.edges {
            if let Some(kind) = edge.relation_type.and_then(relation)
                && let Some(next) = edge.node.as_ref().and_then(|n| node(n, adult))
            {
                self.link(from, next, kind);
            }
        }
        Some(())
    }
}

impl App {
    // A title-page eligibility check must never activate a media session.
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
            TitleKey::Server { .. } => self.local_profile().ok().is_some_and(|local| {
                local
                    .server_titles
                    .read()
                    .get(key)
                    .is_some_and(|view| !view.seasons.snapshot().is_empty())
            }),
            TitleKey::Custom { .. } => false,
        }
    }
    pub async fn watch_order(&self, key: &TitleKey) -> Option<WatchOrder> {
        let owner = self.scope.current_profile()?;
        let cancelled = owner.cancellation();
        let TitleKey::AniList(id) = self.watch_key(key) else {
            let root = self.provider_tree_root(key)?;
            let result = self.provider_order(&root)?;
            return (!cancelled.is_cancelled()).then_some(result);
        };
        if self.synthetic_catalog {
            return None;
        }
        let profile = self.tracking().ok()?;
        let client = profile.anilist().ok()?;
        let adult = profile.allows_adult_content();
        let offline = self.is_offline_mode();
        let mut tree = WatchOrder::default();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
        let mut from = 0;
        while from < QUERIES && (from == 0 || from < tree.nodes.len()) {
            let current = if from == 0 {
                id
            } else {
                let TitleKey::AniList(child) = tree.nodes[from].key else {
                    break;
                };
                child
            };
            if !offline && self.is_offline_mode() {
                return None;
            }
            let reply = tokio::select! {
            biased;
            ()=cancelled.cancelled()=>return None,
            response=tokio::time::timeout_at(deadline,client.watch_relations(current,offline))=>response,
            };
            let Ok(Ok(Some(page))) = reply else {
                tree.partial = true;
                break;
            };
            if tree.absorb(current, from, page, adult).is_none() {
                tree.partial = true;
                break;
            }
            from += 1;
        }
        if tree.nodes.is_empty() || cancelled.is_cancelled() {
            return None;
        }
        tree.partial |= from < tree.nodes.len();
        let progress = client
            .snapshot(crate::anilist::active_scope(&client), MediaKind::Anime)
            .ok()
            .map(|list| {
                list.entries
                    .into_iter()
                    .map(|e| (e.key.id, (e.status, e.progress)))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let local = self.local_profile().ok()?;
        let server = self
            .media
            .as_ref()
            .and_then(|m| m.current_profile())
            .filter(|p| Arc::ptr_eq(&p.profile, &owner));
        let mut copies = HashSet::new();
        if !offline
            && !self.is_offline_mode()
            && let Some(server) = server
        {
            let wanted = tree.nodes.iter().map(|n| &n.key).collect::<HashSet<_>>();
            let items = server.items.read();
            for (key, item) in items.iter() {
                if !matches!(
                    item.kind,
                    akaru_servers::MediaKind::Movie | akaru_servers::MediaKind::Series
                ) {
                    continue;
                }
                let TitleKey::Server {
                    server: server_id, ..
                } = key
                else {
                    continue;
                };
                let canonical =
                    crate::catalog_graph::identity(item, &item.ids, self.local.mappings.as_deref());
                if !wanted.contains(&canonical) || server.session(server_id).is_err() {
                    continue;
                }
                if item.kind == akaru_servers::MediaKind::Movie
                    || local
                        .server_titles
                        .read()
                        .get(key)
                        .is_some_and(|v| !v.title.episodes.snapshot().is_empty())
                {
                    copies.insert(canonical);
                }
            }
        }
        for n in &mut tree.nodes {
            if cancelled.is_cancelled() {
                return None;
            }
            let TitleKey::AniList(id) = n.key else {
                continue;
            };
            n.available = copies.contains(&n.key)
                || local
                    .visible_files(Some(&n.key))
                    .is_ok_and(|files| !files.is_empty());
            if let Some(&(status, count)) = progress.get(&id) {
                n.progress = match status {
                    ListStatus::Completed => "Completed".into(),
                    ListStatus::Repeating => format!("Rewatch · {count}"),
                    _ if count > 0 => format!("{count} watched"),
                    _ => String::new(),
                };
            }
        }
        profile.check_open().ok()?;
        Some(tree)
    }

    fn provider_order(&self, root: &ServerTitleView) -> Option<WatchOrder> {
        let card = &root.title.card;
        let TitleKey::Server { server, item: show } = &card.key else {
            return None;
        };
        let media = self.media.as_ref()?.current_profile()?;
        let items = media.items.read();
        let mut tree = WatchOrder::default();
        let mut seasons = root.seasons.snapshot().iter().cloned().collect::<Vec<_>>();
        seasons.sort_by_key(|s| (s.number == Some(0), s.number, s.key.clone()));
        let online = !self.is_offline_mode() && media.session(server).is_ok();
        tree.nodes.push(WatchNode {
            key: card.key.clone(),
            title: card.title.clone(),
            format: "Series".into(),
            release: String::new(),
            progress: String::new(),
            available: false,
            cover: card.artwork.poster.clone(),
        });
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
            if tree.nodes.len() >= NODES {
                tree.partial = true;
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
                tree.partial = true;
                continue;
            };
            let mut total = 0;
            let mut seen = HashSet::new();
            let mut watched = 0;
            for episode in &season.episodes.snapshot() {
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
                    || !seen.insert(&record.key)
                    || record.season.is_some_and(|n| n != number)
                    || record.series.as_ref().is_some_and(|id| id != show)
                    || record
                        .parent
                        .as_ref()
                        .is_some_and(|id| id != season_id && id != show)
                {
                    continue;
                }
                total += 1;
                watched += usize::from(record.played);
            }
            let specials = number == 0;
            let format = if specials {
                "Specials".to_owned()
            } else {
                format!("Season {number}")
            };
            let progress = if total > 0 {
                format!("{watched}/{total} watched")
            } else {
                String::new()
            };
            tree.link(
                0,
                WatchNode {
                    key: season.key,
                    title: if season.name.is_empty() {
                        format.clone()
                    } else {
                        season.name
                    },
                    format,
                    release: String::new(),
                    progress,
                    available: online && total > 0,
                    cover: None,
                },
                if specials { "Specials" } else { "Season" },
            );
        }
        tree.nodes[0].available = tree.nodes.iter().skip(1).any(|n| n.available);
        (tree.nodes.len() > 1).then_some(tree)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn page(id: u32, edges: &[(&str, u32)]) -> akaru_anilist::WatchRelations {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../akaru-anilist/tests/fixtures/public-anime.json"
        ))
        .unwrap();
        let mut root = fixture["data"]["Media"].clone();
        root["id"] = json!(id);
        root["isAdult"] = json!(false);
        let edges = edges
            .iter()
            .map(|(kind, to)| {
                let mut copy = root.clone();
                copy["id"] = json!(to);
                if *to == 99 {
                    copy["isAdult"] = json!(true);
                }
                if *to == 98 {
                    copy["type"] = json!("MANGA");
                }
                json!({"relationType":kind,"node":copy})
            })
            .collect::<Vec<_>>();
        root["relations"] = json!({"edges":edges});
        serde_json::from_value(root).unwrap()
    }
    #[test]
    fn watch_tree_requires_verified_ids_filters_unrelated_and_breaks_cycles() {
        let id = AniListId::new;
        let mut tree = WatchOrder::default();
        assert!(tree.absorb(id(1), 0, page(2, &[]), false).is_none());
        tree.absorb(
            id(1),
            0,
            page(
                1,
                &[
                    ("SEQUEL", 2),
                    ("SEQUEL", 2),
                    ("PREQUEL", 1),
                    ("OTHER", 3),
                    ("SIDE_STORY", 99),
                    ("PARENT", 98),
                ],
            ),
            false,
        )
        .unwrap();
        tree.absorb(
            id(2),
            1,
            page(2, &[("PREQUEL", 1), ("SIDE_STORY", 4)]),
            false,
        )
        .unwrap();
        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(tree.edges.len(), 2);
        assert_eq!(tree.nodes[2].key, TitleKey::AniList(id(4)));
        assert_eq!(tree.edges[1].from, 1);
        assert!(
            tree.nodes
                .iter()
                .all(|n| !n.available && n.progress.is_empty())
        );
        let mut copy = tree.nodes[0].clone();
        for n in 5..200 {
            copy.key = TitleKey::AniList(id(n));
            tree.link(0, copy.clone(), "Sequel");
        }
        assert_eq!(tree.nodes.len(), NODES);
        for from in 1..NODES {
            for to in 1..NODES {
                tree.link(from, tree.nodes[to].clone(), "Side story")
            }
        }
        assert_eq!(tree.edges.len(), EDGES);
        assert!(tree.partial);
    }
    #[test]
    fn watch_dates_never_invent_missing_precision_or_invalid_days() {
        let date = |year, month, day| release(Some(&ReleaseDate { year, month, day }));
        assert_eq!(date(None, Some(3), None), "");
        assert_eq!(date(Some(2026), None, Some(2)), "2026");
        assert_eq!(date(Some(2026), Some(2), Some(29)), "2026-02");
        assert_eq!(date(Some(2024), Some(2), Some(29)), "2024-02-29");
    }
}
