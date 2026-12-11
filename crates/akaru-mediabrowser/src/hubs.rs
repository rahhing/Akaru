use std::collections::{BTreeMap, BTreeSet};

use akaru_servers::{
    Hub, HubKind, Hubs, Item, MediaKind, MediaRequest, RequestMode, ServerError, ServerFeature,
    ServerResult, segment,
};
use akaru_types::{HubId, LibraryId, ServerItemId};
use async_trait::async_trait;

use crate::{
    MediaBrowserClient,
    browse::{map_item, wire_items},
};

impl MediaBrowserClient {
    fn scoped_hub_request(
        &self,
        path: impl Into<String>,
        library: Option<&LibraryId>,
        limit: u32,
    ) -> MediaRequest {
        let request = self
            .item_query(path)
            .param("Limit", limit)
            .param("EnableTotalRecordCount", false)
            .mode(RequestMode::HubRead);

        if let Some(library) = library {
            request.param("ParentId", library)
        } else {
            request
        }
    }

    async fn hub_rows(
        &self,
        request: MediaRequest,
        library: Option<&LibraryId>,
    ) -> ServerResult<Vec<Item>> {
        let response = self.connection.json(request, "MediaBrowser hub").await?;
        let mut items: Vec<_> = wire_items(&response)
            .iter()
            .filter_map(|row| map_item(self, row))
            .collect();

        if let Some(library) = library {
            for item in &mut items {
                item.library.get_or_insert_with(|| library.clone());
            }
        }

        Ok(items)
    }

    async fn optional_hub_rows(
        &self,
        request: MediaRequest,
        library: Option<&LibraryId>,
    ) -> ServerResult<Vec<Item>> {
        match self.hub_rows(request, library).await {
            Err(ServerError::Closed) => Err(ServerError::Closed),
            Err(_) => Ok(Vec::new()),
            result => result,
        }
    }

    pub async fn playback_hubs(
        &self,
        library: Option<&LibraryId>,
        limit: u32,
    ) -> ServerResult<Vec<Hub>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let path = if self.legacy_routes() {
            format!("{}/Items/Resume", self.user_path())
        } else {
            "/UserItems/Resume".to_owned()
        };
        let merged = self.profile.supports(ServerFeature::ResumeIncludesNextUp);
        let resume_limit = if merged { 300 } else { limit };

        let request = self
            .scoped_hub_request(path, library, resume_limit)
            .param("Recursive", true)
            .param("MediaTypes", "Video");
        let mut resume = self.hub_rows(request, library).await?;
        let mut next = Vec::new();

        if merged {
            next.extend(
                resume
                    .iter()
                    .filter(|item| {
                        item.kind == MediaKind::Episode && item.progress.is_zero() && !item.played
                    })
                    .cloned(),
            );
        } else if self.profile.supports(ServerFeature::GlobalNextUp) {
            let mut request = self
                .scoped_hub_request("/Shows/NextUp", library, limit)
                .param("EnableResumable", false);

            if self.profile.supports(ServerFeature::NextUpRewatching) {
                request = request.param("EnableRewatching", true);
            }

            next = self.optional_hub_rows(request, library).await?;
        }

        resume.retain(|item| !item.progress.is_zero() && !is_finished_bookmark(item));

        let mut seen: BTreeSet<_> = resume.iter().map(|item| item.id.clone()).collect();
        let resuming_series: BTreeSet<_> = resume
            .iter()
            .filter_map(|item| item.series.as_ref())
            .collect();

        next.retain(|item| {
            seen.insert(item.id.clone())
                && item
                    .series
                    .as_ref()
                    .is_none_or(|series| !resuming_series.contains(series))
        });
        self.stamp_played_dates(&mut next, library).await?;
        resume.truncate(limit as usize);
        next.truncate(limit as usize);

        let mut result = Vec::new();

        add_hub(
            &mut result,
            library,
            HubKind::ContinueWatching,
            "resume",
            "Continue Watching",
            resume,
        );
        add_hub(
            &mut result,
            library,
            HubKind::NextUp,
            "next-up",
            "Next Up",
            next,
        );

        Ok(result)
    }

    async fn stamp_played_dates(
        &self,
        next: &mut [Item],
        library: Option<&LibraryId>,
    ) -> ServerResult<()> {
        if !next
            .iter()
            .any(|item| item.last_played.is_none() && item.series.is_some())
        {
            return Ok(());
        }

        let request = self
            .scoped_hub_request("/Items", library, 192)
            .param("IncludeItemTypes", "Episode")
            .param("Filters", "IsPlayed")
            .param("Recursive", true)
            .param("SortBy", "DatePlayed")
            .param("SortOrder", "Descending");
        let recent = self.optional_hub_rows(request, library).await?;
        let mut dates = BTreeMap::new();

        for item in recent {
            if let Some((series, date)) = item.series.zip(item.last_played) {
                dates.entry(series).or_insert(date);
            }
        }

        for item in next {
            if item.last_played.is_none() {
                item.last_played = item
                    .series
                    .as_ref()
                    .and_then(|series| dates.get(series).cloned());
            }
        }

        Ok(())
    }
}

fn is_finished_bookmark(item: &Item) -> bool {
    item.played
        && item.duration.is_some_and(|duration| {
            !duration.is_zero()
                && item.progress.as_nanos().saturating_mul(10)
                    >= duration.as_nanos().saturating_mul(9)
        })
}

fn add_hub(
    hubs: &mut Vec<Hub>,
    library: Option<&LibraryId>,
    kind: HubKind,
    slug: &str,
    title: &str,
    items: Vec<Item>,
) {
    if !items.is_empty() {
        let id = library.map_or_else(|| slug.to_owned(), |library| format!("{library}.{slug}"));

        hubs.push(Hub {
            id: HubId::new(id),
            title: title.to_owned(),
            kind,
            items,
        });
    }
}

#[async_trait]
impl Hubs for MediaBrowserClient {
    async fn hubs(&self, library: Option<&LibraryId>, limit: u32) -> ServerResult<Vec<Hub>> {
        let mut hubs = self.playback_hubs(library, limit).await?;
        let request = self
            .scoped_hub_request(format!("{}/Items/Latest", self.user_path()), library, limit)
            .param("IncludeItemTypes", "Movie,Series,Episode");
        let latest = self.optional_hub_rows(request, library).await?;

        add_hub(
            &mut hubs,
            library,
            HubKind::Latest,
            "latest",
            "Recently Added",
            latest,
        );

        Ok(hubs)
    }

    async fn related(&self, item: &ServerItemId, limit: u32) -> ServerResult<Vec<Hub>> {
        let request = self.scoped_hub_request(
            format!("/Items/{}/Similar", segment(item.as_str())),
            None,
            limit,
        );
        let related = self.hub_rows(request, None).await?;
        let mut hubs = Vec::new();

        add_hub(
            &mut hubs,
            None,
            HubKind::Related,
            "similar",
            "More Like This",
            related,
        );

        Ok(hubs)
    }
}
