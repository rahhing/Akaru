use akaru_servers::{
    Browse, Item, MediaKind, Music, Page, PageRequest, ServerError, ServerFeature, ServerResult,
    collect_music_pages, lyrics_as_lrc, number, segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;

use crate::{MediaBrowserClient, browse::map_item, rows, ticks_duration};

#[async_trait]
impl Music for MediaBrowserClient {
    async fn albums(&self, artist: &ServerItemId) -> ServerResult<Vec<Item>> {
        collect_music_pages(|page| {
            let request = self
                .item_query("/Items")
                .param("AlbumArtistIds", artist)
                .param("IncludeItemTypes", "MusicAlbum")
                .param("Recursive", true)
                .param("SortBy", "PremiereDate,ProductionYear,SortName")
                .param("SortOrder", "Descending");

            self.page(request, page, None)
        })
        .await
    }

    async fn tracks(&self, album: &ServerItemId) -> ServerResult<Vec<Item>> {
        collect_music_pages(|page| {
            let request = self
                .item_query("/Items")
                .param("AlbumIds", album)
                .param("IncludeItemTypes", "Audio")
                .param("Recursive", true)
                .param("SortBy", "ParentIndexNumber,IndexNumber,SortName")
                .param("SortOrder", "Ascending");

            self.page(request, page, None)
        })
        .await
    }

    async fn artist_tracks(
        &self,
        artist: &ServerItemId,
        limit: Option<u32>,
    ) -> ServerResult<Vec<Item>> {
        let request = || {
            self.item_query("/Items")
                .param("ArtistIds", artist)
                .param("IncludeItemTypes", "Audio")
                .param("Recursive", true)
                .param("SortBy", "PlayCount,SortName")
                .param("SortOrder", "Descending")
        };

        if let Some(limit) = limit {
            let page = PageRequest { offset: 0, limit };

            return Ok(self.page(request(), page, None).await?.items);
        }

        collect_music_pages(|page| self.page(request(), page, None)).await
    }

    async fn music_playlists(&self, page: PageRequest) -> ServerResult<Page<Item>> {
        let request = self
            .item_query("/Items")
            .param("IncludeItemTypes", "Playlist")
            .param("MediaTypes", "Audio")
            .param("Recursive", true)
            .param("SortBy", "SortName");

        self.page(request, page, None).await
    }

    async fn music_playlist(&self, id: &ServerItemId) -> ServerResult<Option<Item>> {
        Ok(self
            .item(id)
            .await?
            .filter(|item| item.kind == MediaKind::Playlist))
    }

    async fn lyrics(&self, track: &ServerItemId) -> ServerResult<Option<String>> {
        if !self.profile.supports(ServerFeature::Lyrics) {
            return Ok(None);
        }

        let request = self.user_request(format!("/Audio/{}/Lyrics", segment(track.as_str())));
        let response = match self.connection.json(request, "Jellyfin lyrics").await {
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            result => result?,
        };

        Ok(lyrics_as_lrc(rows(&response["Lyrics"]).iter().filter_map(
            |line| {
                Some((
                    number(&line["Start"]).map(ticks_duration),
                    line["Text"].as_str()?,
                ))
            },
        )))
    }

    async fn instant_mix(&self, item: &ServerItemId) -> ServerResult<Vec<Item>> {
        let request = self
            .item_query(format!("/Items/{}/InstantMix", segment(item.as_str())))
            .param("Limit", 100);
        let response = self
            .connection
            .json(request, "MediaBrowser instant mix")
            .await?;

        Ok(crate::browse::wire_items(&response)
            .iter()
            .filter_map(|row| map_item(self, row))
            .filter(|item| item.kind == MediaKind::Track)
            .collect())
    }
}
