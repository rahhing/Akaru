use std::{collections::BTreeSet, sync::Arc};

use akaru_servers::{BrowseQuery, Item, MediaKind, Page, PageRequest, ServerSession, SortBy};

use super::model::{ServerLibrary, ServerLibraryKind, ServerLibraryQuery, ServerLibrarySort};
use crate::{
    Card, CollectionView, LibraryId, MediaError, ServerId, ServerItemId,
    catalog::RemotePage,
    context::capability,
    media::{Media, MediaProfile},
};

const CHILD_PAGE_SIZE: u32 = 100;

impl MediaProfile {
    pub(crate) async fn libraries(
        &self,
        media: &Media,
        server: ServerId,
    ) -> Result<Vec<ServerLibrary>, MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(&session, "libraries"))?;
        let libraries = browse.libraries().await?;

        Ok(libraries
            .into_iter()
            .map(|library| ServerLibrary {
                server: server.clone(),
                id: library.id,
                name: library.name,
                kind: match library.kind {
                    MediaKind::Movie => ServerLibraryKind::Movies,
                    MediaKind::Series => ServerLibraryKind::Shows,
                    _ => ServerLibraryKind::Mixed,
                },
            })
            .collect())
    }

    pub(crate) async fn library_cover_candidates(
        &self,
        media: &Media,
        server: ServerId,
        library: LibraryId,
    ) -> Result<(Vec<Card>, Option<usize>), MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let query = BrowseQuery {
            page: PageRequest {
                offset: 0,
                limit: 24,
            },
            sort: Some(SortBy::Random),
            ..Default::default()
        };

        let page = self.library_page(&session, &library, query).await?;

        self.ensure_current(&session)?;
        Ok((
            page.cards,
            page.total.and_then(|total| usize::try_from(total).ok()),
        ))
    }

    pub(crate) async fn library(
        self: &Arc<Self>,
        media: &Media,
        server: ServerId,
        library: LibraryId,
        settings: ServerLibraryQuery,
    ) -> Result<CollectionView, MediaError> {
        self.restore(media).await?;

        let session = self.session(&server)?;
        let limit = settings.page_size.unwrap_or(48).clamp(1, 200);
        let query = BrowseQuery {
            page: PageRequest { offset: 0, limit },
            kind: match settings.kind {
                Some(ServerLibraryKind::Movies) => Some(MediaKind::Movie),
                Some(ServerLibraryKind::Shows) => Some(MediaKind::Series),
                _ => None,
            },
            genre: settings.genre,
            year: settings.year,
            watched: settings.watched,
            sort: match settings.sort {
                ServerLibrarySort::Title => Some(SortBy::Name),
                ServerLibrarySort::Newest => Some(SortBy::DateAdded),
                _ => None,
            },
            descending: settings.sort == ServerLibrarySort::Newest,
        };

        let first = self.library_page(&session, &library, query.clone()).await?;
        let owner = Arc::downgrade(self);
        let session = Arc::downgrade(&session);

        Ok(CollectionView::paged(
            self.scope.child(),
            first,
            self.profile.clone(),
            Arc::new(move |offset| {
                let owner = owner.clone();
                let session = session.clone();
                let library = library.clone();
                let mut query = query.clone();

                query.page.offset = offset;

                Box::pin(async move {
                    let owner = owner.upgrade().ok_or(crate::ScopeClosed)?;
                    let session = session.upgrade().ok_or(MediaError::ConnectionChanged)?;

                    owner.ensure_current(&session)?;
                    owner.library_page(&session, &library, query).await
                })
            }),
        ))
    }

    async fn library_page(
        &self,
        session: &ServerSession,
        library: &LibraryId,
        query: BrowseQuery,
    ) -> Result<RemotePage, MediaError> {
        let browse = session
            .source
            .browse()
            .ok_or_else(|| capability(session, "library browsing"))?;
        let page = browse.library_items(library, &query).await?;
        let next = next_offset(query.page, &page);
        let cards = page
            .items
            .into_iter()
            .map(|item| self.remember(item))
            .collect();

        Ok(RemotePage {
            cards,
            next,
            total: page.total,
        })
    }
}

fn next_offset<T>(request: PageRequest, page: &Page<T>) -> Option<u32> {
    let count = u32::try_from(page.items.len()).unwrap_or(u32::MAX);
    let offset = request.offset.checked_add(count)?;

    (count != 0
        && page
            .total
            .map_or(count >= request.limit, |total| offset < total))
    .then_some(offset)
}

pub(crate) async fn all_children(
    browse: &dyn akaru_servers::Browse,
    id: &ServerItemId,
) -> Result<Vec<Item>, MediaError> {
    let mut request = PageRequest {
        offset: 0,
        limit: CHILD_PAGE_SIZE,
    };
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();

    loop {
        let page = browse.children(id, request).await?;
        let next = next_offset(request, &page);
        let before = items.len();

        items.extend(
            page.items
                .into_iter()
                .filter(|item| seen.insert(item.id.clone())),
        );

        match next {
            Some(offset) if items.len() > before => request.offset = offset,
            _ => return Ok(items),
        }
    }
}
