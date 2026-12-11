use std::{future::Future, sync::Arc};

use akaru_servers::{Item, MediaKind, Page, PageRequest, ServerResult};
use futures_util::{StreamExt, stream};

use crate::{
    App, MediaError, QueueItem, ServerId, TitleKey, media::MediaProfile, server_catalog::capability,
};

const PAGE_SIZE: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerPlaylist {
    pub key: TitleKey,
    pub name: String,
}

impl App {
    pub async fn server_playlists(
        &self,
        server: Option<ServerId>,
    ) -> Result<Vec<ServerPlaylist>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let sessions = match server {
                    Some(server) => vec![owner.session(&server)?],
                    None => owner.sessions(),
                };
                let fetches = stream::iter(sessions.into_iter().map(|session| async move {
                    let browse = session
                        .source
                        .browse()
                        .ok_or_else(|| capability(&session, "playlist browsing"))?;

                    playlist_pages(|page| browse.playlists(page)).await
                }))
                .buffered(4);
                let mut playlists = Vec::new();
                let mut first_error = None;
                let mut succeeded = false;

                futures_util::pin_mut!(fetches);

                while let Some(result) = fetches.next().await {
                    match result {
                        Ok(items) => {
                            succeeded = true;
                            playlists.extend(items.into_iter().map(|item| ServerPlaylist {
                                key: item.key,
                                name: item.title,
                            }));
                        }
                        Err(error) => {
                            first_error.get_or_insert(error);
                        }
                    }
                }

                if let Some(error) = first_error.filter(|_| !succeeded) {
                    return Err(error);
                }

                Ok(playlists)
            })
            .await
    }

    pub async fn server_playlist_items(&self, key: TitleKey) -> Result<Vec<QueueItem>, MediaError> {
        let (_, items) = self.load_playlist(key).await?;

        Ok(items)
    }

    pub async fn play_server_playlist(
        &self,
        key: TitleKey,
        shuffle: bool,
    ) -> Result<QueueItem, MediaError> {
        let (profile, mut items) = self.load_playlist(key).await?;

        if shuffle {
            items.sort_by_cached_key(|_| uuid::Uuid::new_v4());
        }

        let mut items = items.into_iter();

        let first = items.next().ok_or(MediaError::NotPlayable)?;
        let _switch = self.profile_switch.lock().await;
        let (_, active) = self.media_profile()?;

        if !Arc::ptr_eq(&active, &profile) {
            return Err(MediaError::ConnectionChanged);
        }

        self.replace_queue(profile.profile.profile().id.clone(), items);

        Ok(first)
    }

    async fn load_playlist(
        &self,
        key: TitleKey,
    ) -> Result<(Arc<MediaProfile>, Vec<QueueItem>), MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        let items = profile
            .run(async move {
                owner.restore(&media).await?;

                let (session, id) = owner.target(&key)?;
                let browse = session
                    .source
                    .browse()
                    .ok_or_else(|| capability(&session, "playlist items"))?;

                let items = playlist_pages(|page| browse.playlist_items(&id, page)).await?;

                owner.ensure_current(&session)?;

                Ok(items
                    .iter()
                    .filter(|item| matches!(item.kind, MediaKind::Movie | MediaKind::Episode))
                    .map(QueueItem::from)
                    .collect())
            })
            .await?;

        Ok((profile, items))
    }
}

async fn playlist_pages<F: Future<Output = ServerResult<Page<Item>>>>(
    mut fetch: impl FnMut(PageRequest) -> F,
) -> Result<Vec<Item>, MediaError> {
    let mut request = PageRequest {
        offset: 0,
        limit: PAGE_SIZE,
    };
    let mut items = Vec::new();

    loop {
        let page = fetch(request).await?;
        let count = u32::try_from(page.items.len()).unwrap_or_default();

        if count == 0
            || (page.total.is_none() && request.offset > 0 && items.ends_with(&page.items))
        {
            return Ok(items);
        }

        items.extend(page.items);

        let Some(next) = request.offset.checked_add(count) else {
            return Ok(items);
        };

        if page
            .total
            .map_or(count < request.limit, |total| next >= total)
        {
            return Ok(items);
        }

        request.offset = next;
    }
}
