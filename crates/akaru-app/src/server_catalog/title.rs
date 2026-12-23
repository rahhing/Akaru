use std::{collections::BTreeSet, sync::Arc};

use akaru_servers::{Item, MediaKind, ServerSession};

use super::{
    items::item_card,
    library::all_children,
    model::{ServerSeason, ServerTitleView},
};
use crate::{
    Card, MediaError, ServerItemId, TitleKey, TitleView, View,
    context::capability,
    media::{Media, MediaProfile},
    season_metadata::server_item_season_metadata,
};

impl crate::App {
    pub fn cached_spotlight_title(&self, key: &TitleKey) -> Option<(Card, String)> {
        let (_, profile) = self.media_profile().ok()?;
        let items = profile.items.read();
        let item = items.get(key)?;

        let item = if item.kind == MediaKind::Episode {
            let TitleKey::Server { server, .. } = key else {
                return None;
            };
            let get = |id: &ServerItemId| {
                items.get(&TitleKey::Server {
                    server: server.clone(),
                    item: id.clone(),
                })
            };
            episode_parent_ids(item, &item.id)
                .filter_map(get)
                .find_map(|parent| match parent.kind {
                    MediaKind::Series => Some(parent),
                    MediaKind::Season => episode_parent_ids(parent, &item.id)
                        .filter_map(get)
                        .find(|show| show.kind == MediaKind::Series),
                    _ => None,
                })?
        } else {
            item
        };
        Some((item_card(item), item.overview.clone().unwrap_or_default()))
    }

    pub async fn load_spotlight_title(&self, key: TitleKey) -> Option<(Card, String)> {
        if let Some(title) = self.cached_spotlight_title(&key) {
            return Some(title);
        }

        let TitleKey::Server { server, .. } = &key else {
            return None;
        };
        let (_, profile) = self.media_profile().ok()?;
        let episode = profile.items.read().get(&key).cloned()?;

        if episode.kind != MediaKind::Episode {
            return None;
        }

        let session = profile.session(server).ok()?;
        let series = episode_series(session.source.browse()?, &episode)
            .await
            .ok()??;

        profile.ensure_current(&session).ok()?;

        let overview = series.overview.clone().unwrap_or_default();
        Some((profile.remember(series), overview))
    }
}

impl MediaProfile {
    pub(crate) async fn title(
        &self,
        media: &Media,
        key: TitleKey,
        resolve_episode: bool,
    ) -> Result<ServerTitleView, MediaError> {
        self.restore(media).await?;

        let (session, id) = self.target(&key)?;
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(&session, "title metadata"))?;

        let mut item = browse
            .item(&id)
            .await?
            .ok_or_else(|| MediaError::UnknownTitle(key.clone()))?;

        let (key, item) = if resolve_episode && item.kind == MediaKind::Episode {
            self.enrich_episode_parent(&mut item);
            self.remember(item.clone());

            let series = episode_series(browse, &item)
                .await?
                .ok_or(MediaError::EpisodeSeriesUnavailable)?;
            (series.key.clone(), series)
        } else {
            (key, item)
        };
        let mut episodes = Vec::new();
        let mut seasons = Vec::new();

        match item.kind {
            MediaKind::Series => {
                let children = all_children(browse, &item.id).await?;

                for child in children {
                    match child.kind {
                        MediaKind::Season => {
                            let children = all_children(browse, &child.id).await?;
                            let cards = children
                                .into_iter()
                                .filter(|item| item.kind == MediaKind::Episode)
                                .map(|item| self.remember_episode(item, &key, MediaKind::Series))
                                .collect::<Vec<_>>();

                            let metadata =
                                server_item_season_metadata(Some(&item), &child, cards.len());

                            episodes.extend(cards.iter().cloned());
                            seasons.push(ServerSeason {
                                key: child.key.clone(),
                                number: child.season,
                                name: child.title.clone(),
                                metadata,
                                episodes: View::new(self.scope.child(), cards),
                            });

                            self.remember(child);
                        }
                        MediaKind::Episode => {
                            episodes.push(self.remember_episode(child, &key, MediaKind::Series))
                        }
                        _ => {}
                    }
                }
            }
            MediaKind::Season => {
                let children = all_children(browse, &item.id).await?;

                episodes.extend(
                    children
                        .into_iter()
                        .filter(|item| item.kind == MediaKind::Episode)
                        .map(|item| self.remember_episode(item, &key, MediaKind::Season)),
                );
            }
            _ => {}
        }

        let overview = item.overview.clone().unwrap_or_default();
        let mut card = self.remember(item);

        card.episode_count = episodes.len().try_into().unwrap_or(u32::MAX);

        Ok(ServerTitleView {
            title: TitleView {
                card,
                overview,
                episodes: View::new(self.scope.child(), episodes),
            },
            seasons: View::new(self.scope.child(), seasons),
        })
    }

    pub(crate) async fn watch(
        &self,
        media: &Media,
        key: TitleKey,
        watched: bool,
    ) -> Result<(), MediaError> {
        self.restore(media).await?;

        let (session, item) = self.target(&key)?;

        self.set_server_watch(&session, key, &item, watched).await
    }

    pub(crate) async fn set_server_watch(
        &self,
        session: &Arc<ServerSession>,
        key: TitleKey,
        item: &ServerItemId,
        watched: bool,
    ) -> Result<(), MediaError> {
        self.ensure_current(session)?;

        let watch = session
            .source
            .watch_state()
            .ok_or_else(|| capability(session, "watch state"))?;

        watch.set_watched(item, watched).await?;

        self.ensure_current(session)?;
        self.record_watch(key, watched);

        Ok(())
    }
}

pub(crate) fn episode_has_parent(item: &Item) -> bool {
    episode_parent_ids(item, &item.id).next().is_some()
}

fn episode_parent_ids<'a>(
    item: &'a Item,
    episode: &'a ServerItemId,
) -> impl Iterator<Item = &'a ServerItemId> {
    item.series
        .iter()
        .chain(
            item.parent
                .iter()
                .filter(|parent| item.series.as_ref() != Some(*parent)),
        )
        .filter(move |id| **id != item.id && *id != episode && !id.as_str().trim().is_empty())
}

async fn episode_series(
    browse: &dyn akaru_servers::Browse,
    episode: &Item,
) -> Result<Option<Item>, MediaError> {
    let mut seen = BTreeSet::new();

    for parent in episode_parent_ids(episode, &episode.id) {
        if !seen.insert(parent.clone()) {
            continue;
        }

        let Some(item) = browse.item(parent).await? else {
            continue;
        };
        match item.kind {
            MediaKind::Series => return Ok(Some(item)),
            MediaKind::Season => {
                for series in episode_parent_ids(&item, &episode.id) {
                    if seen.insert(series.clone())
                        && let Some(show) = browse.item(series).await?
                        && show.kind == MediaKind::Series
                    {
                        return Ok(Some(show));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(None)
}
