use akaru_servers::{Hub, HubKind, MediaKind};
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;

use super::continue_watching::{continue_items, hub_items, next_items};
use crate::{
    Card, CatalogRail, CollectionView, HomeView, MediaError, RailKind, ServerId, TitleKey, View,
    catalog_graph::identity,
    context::capability,
    media::{Media, MediaProfile},
};

pub(super) const HUB_LIMIT: u32 = 24;

impl MediaProfile {
    pub(crate) fn home_view(&self) -> HomeView {
        let collection =
            || CollectionView::server(self.scope.child(), Vec::new(), self.profile.clone());
        let hero = collection();
        let continue_watching = collection();
        let trending = collection();

        let rails = [
            (
                RailKind::ContinueWatching,
                "Continue watching",
                continue_watching.clone(),
            ),
            (RailKind::OnDeck, "Next up", collection()),
            (RailKind::RecentlyAdded, "Recently added", collection()),
        ]
        .into_iter()
        .map(|(kind, title, cards)| CatalogRail {
            kind,
            title: title.into(),
            cards,
        })
        .collect();

        HomeView {
            hero,
            continue_watching,
            trending,
            aired_recently: View::new(self.scope.child(), []),
            rails,
            genres: Vec::new(),
            layout: self.profile.settings().home,
        }
    }

    pub(crate) async fn fill_home(
        &self,
        media: &Media,
        server: Option<ServerId>,
        hero: CollectionView,
        rails: Vec<CatalogRail>,
    ) -> Result<(), MediaError> {
        let mixed = server.is_none();
        let hubs = self.home_hubs(media, server).await?;

        self.fill_rails(hubs, mixed, &hero, rails);

        Ok(())
    }

    pub(crate) async fn refresh_home(
        &self,
        media: &Media,
        rails: Vec<CatalogRail>,
    ) -> Result<(), MediaError> {
        if media.downloads.is_offline_mode() {
            return Ok(());
        }

        let hero = CollectionView::server(self.scope.child(), Vec::new(), self.profile.clone());
        let (hubs, failure) = self.answered_hubs(media, None).await?;

        if let Some(failure) = failure {
            return Err(failure);
        }

        self.fill_rails(hubs, true, &hero, rails);

        Ok(())
    }

    fn fill_rails(
        &self,
        mut hubs: Vec<Hub>,
        mixed: bool,
        hero: &CollectionView,
        rails: Vec<CatalogRail>,
    ) {
        for hub in &mut hubs {
            if matches!(hub.kind, HubKind::ContinueWatching | HubKind::NextUp) {
                hub.items.retain(|item| self.can_continue(item));
            }
        }

        let mut hero_cards = Vec::new();
        let continuing = continue_items(&hubs, OffsetDateTime::now_utc());

        for rail in rails {
            let items = match rail.kind {
                RailKind::ContinueWatching => continuing.clone(),
                RailKind::OnDeck => next_items(&hubs, &continuing),
                RailKind::RecentlyAdded => hub_items(&hubs, HubKind::Latest),
                _ => continue,
            };

            let mut cards = Vec::<Card>::new();
            let mut winners = std::collections::BTreeMap::<TitleKey, usize>::new();

            for item in items {
                let card = self.remember(item.clone());

                if mixed
                    && rail.kind == RailKind::RecentlyAdded
                    && matches!(item.kind, MediaKind::Movie | MediaKind::Series)
                {
                    let key = identity(item, &item.ids, None);

                    if let Some(&first) = winners.get(&key) {
                        crate::catalog_graph::extend_sources(
                            &mut cards[first].playable_sources,
                            card.playable_sources,
                        );
                        continue;
                    }
                    winners.insert(key, cards.len());
                }
                cards.push(card);
            }

            if rail.kind == RailKind::RecentlyAdded {
                hero_cards.extend(cards.iter().take(6).cloned());
            }

            rail.cards.replace(cards);
        }

        hero.replace(hero_cards);
    }

    pub(super) async fn home_hubs(
        &self,
        media: &Media,
        server: Option<ServerId>,
    ) -> Result<Vec<Hub>, MediaError> {
        self.answered_hubs(media, server)
            .await
            .map(|(hubs, _)| hubs)
    }

    async fn answered_hubs(
        &self,
        media: &Media,
        server: Option<ServerId>,
    ) -> Result<(Vec<Hub>, Option<MediaError>), MediaError> {
        if media.downloads.is_offline_mode() {
            return Ok((Vec::new(), None));
        }
        self.restore(media).await?;
        if media.downloads.is_offline_mode() {
            return Ok((Vec::new(), None));
        }

        let sessions = match server {
            Some(server) => vec![self.session(&server)?],
            None => self.sessions(),
        };
        let mut work = stream::iter(sessions.into_iter().map(|session| async move {
            let hubs = session
                .source
                .hubs()
                .ok_or_else(|| capability(&session, "home hubs"))?;

            if media.downloads.is_offline_mode() {
                return Ok(Vec::new());
            }

            let rows = hubs.hubs(None, HUB_LIMIT).await?;

            self.ensure_current(&session)?;
            Ok::<_, MediaError>(rows)
        }))
        .buffered(4);
        let mut hubs = Vec::new();
        let mut error = None;
        let mut any_success = false;

        while let Some(result) = work.next().await {
            match result {
                Ok(found) => {
                    any_success = true;
                    hubs.extend(found);
                }
                Err(failure) => {
                    error.get_or_insert(failure);
                }
            }
        }

        if !any_success && let Some(error) = error {
            return Err(error);
        }

        self.drop_superseded(&mut hubs).await;

        Ok((hubs, error))
    }
}
