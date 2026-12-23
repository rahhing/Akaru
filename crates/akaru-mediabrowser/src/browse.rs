use akaru_servers::{
    Browse, BrowseQuery, FilterValue, Filters, Item, Library, MediaKind, MediaRequest, Page,
    PageRequest, RequestMode, Search, SearchQuery, ServerError, ServerFeature, ServerResult,
    SortBy, number, scalar, segment,
};
use akaru_types::{LibraryId, ServerId, ServerItemId, TitleKey};
use async_trait::async_trait;
use serde_json::Value;

use crate::{MediaBrowserClient, images::artwork, lookup::ids_from, rows, ticks_duration};

pub(crate) const BROWSE_FIELDS: &str = "ProviderIds,ParentId,Overview,Genres,MediaSources,MediaSourceCount,DateCreated,LastPlayedDate,PremiereDate";
const SORTS: [SortBy; 5] = [
    SortBy::Name,
    SortBy::Year,
    SortBy::DateAdded,
    SortBy::LastPlayed,
    SortBy::Random,
];

pub(crate) fn kind(value: &Value) -> MediaKind {
    match value.as_str().unwrap_or_default() {
        "Movie" | "movies" => MediaKind::Movie,
        "Series" | "tvshows" => MediaKind::Series,
        "Season" => MediaKind::Season,
        "Episode" => MediaKind::Episode,
        "Folder" | "CollectionFolder" => MediaKind::Folder,
        "BoxSet" => MediaKind::Collection,
        "Playlist" => MediaKind::Playlist,
        "Person" => MediaKind::Person,
        "MusicArtist" | "music" => MediaKind::Artist,
        "MusicAlbum" => MediaKind::Album,
        "Audio" => MediaKind::Track,
        "Book" | "books" => MediaKind::Book,
        _ => MediaKind::Unknown,
    }
}

pub(crate) fn wire_kind(kind: MediaKind) -> Option<&'static str> {
    match kind {
        MediaKind::Movie => Some("Movie"),
        MediaKind::Series => Some("Series"),
        MediaKind::Season => Some("Season"),
        MediaKind::Episode => Some("Episode"),
        MediaKind::Folder => Some("Folder"),
        MediaKind::Person => Some("Person"),
        MediaKind::Collection => Some("BoxSet"),
        MediaKind::Playlist => Some("Playlist"),
        MediaKind::Artist => Some("MusicArtist"),
        MediaKind::Album => Some("MusicAlbum"),
        MediaKind::Track => Some("Audio"),
        MediaKind::Book => Some("Book"),
        MediaKind::Unknown => None,
    }
}

pub(crate) fn wire_items(value: &Value) -> &[Value] {
    if value.is_array() {
        rows(value)
    } else {
        rows(&value["Items"])
    }
}

fn premiere_year(value: &Value) -> Option<u32> {
    let text = scalar(value)?;
    text.get(..4)?.parse::<u32>().ok().filter(|&year| year > 0)
}

pub(crate) fn map_item(client: &MediaBrowserClient, row: &Value) -> Option<Item> {
    map_item_for_server(client.connection.id(), row)
}

fn map_item_for_server(server: &ServerId, row: &Value) -> Option<Item> {
    let id = ServerItemId::new(scalar(&row["Id"])?);
    let kind = kind(&row["Type"]);
    let user = &row["UserData"];
    let series_title = match kind {
        MediaKind::Track | MediaKind::Album => rows(&row["Artists"])
            .iter()
            .find_map(scalar)
            .or_else(|| scalar(&row["AlbumArtist"])),
        _ => scalar(&row["SeriesName"]),
    };

    Some(Item {
        key: TitleKey::Server {
            server: server.clone(),
            item: id.clone(),
        },
        title: scalar(&row["Name"])?,
        overview: scalar(&row["Overview"]),
        genres: rows(&row["Genres"]).iter().filter_map(scalar).collect(),
        artwork: artwork(&id, row),
        id,
        kind,
        library: scalar(&row["CollectionFolderId"]).map(LibraryId::new),
        parent: if kind == MediaKind::Track {
            scalar(&row["AlbumId"]).or_else(|| scalar(&row["ParentId"]))
        } else if kind == MediaKind::Episode {
            scalar(&row["SeasonId"]).or_else(|| scalar(&row["ParentId"]))
        } else {
            scalar(&row["ParentId"])
        }
        .map(ServerItemId::new),
        series: scalar(&row["SeriesId"]).map(ServerItemId::new),
        series_title,
        year: number(&row["ProductionYear"])
            .and_then(|value| value.try_into().ok())
            .or_else(|| premiere_year(&row["PremiereDate"])),
        season: number(
            &row[if kind == MediaKind::Season {
                "IndexNumber"
            } else {
                "ParentIndexNumber"
            }],
        )
        .and_then(|value| value.try_into().ok()),
        episode: number(&row["IndexNumber"]).and_then(|value| value.try_into().ok()),
        duration: number(&row["RunTimeTicks"]).map(ticks_duration),
        progress: ticks_duration(number(&user["PlaybackPositionTicks"]).unwrap_or(0)),
        played: user["Played"] == true,
        last_played: scalar(&user["LastPlayedDate"]).or_else(|| scalar(&row["LastPlayedDate"])),
        date_added: scalar(&row["DateCreated"]),
        album_title: scalar(&row["Album"]),
        ids: ids_from(row, kind),
    })
}

impl MediaBrowserClient {
    pub(crate) fn user_path(&self) -> String {
        format!("/Users/{}", segment(&self.user))
    }

    pub(crate) fn user_request(&self, path: impl Into<String>) -> MediaRequest {
        MediaRequest::get(path).param("userId", &self.user)
    }

    pub(crate) fn item_query(&self, path: impl Into<String>) -> MediaRequest {
        self.user_request(path)
            .param("Fields", BROWSE_FIELDS)
            .param("EnableImages", true)
            .param("ImageTypeLimit", 1)
            .param("EnableImageTypes", "Primary,Backdrop,Logo,Thumb")
    }

    pub(crate) async fn page(
        &self,
        request: MediaRequest,
        page: PageRequest,
        library: Option<&LibraryId>,
    ) -> ServerResult<Page<Item>> {
        let request = request
            .param("StartIndex", page.offset)
            .param("Limit", page.limit)
            .param("EnableTotalRecordCount", true);
        let response = self
            .connection
            .json(request, "MediaBrowser item page")
            .await?;
        let mut items: Vec<_> = wire_items(&response)
            .iter()
            .filter_map(|row| map_item(self, row))
            .collect();

        if let Some(library) = library {
            for item in &mut items {
                item.library.get_or_insert_with(|| library.clone());
            }
        }

        Ok(Page {
            items,
            total: number(&response["TotalRecordCount"]).and_then(|value| value.try_into().ok()),
        })
    }

    pub(crate) async fn item_wire(&self, id: &ServerItemId) -> ServerResult<Option<Value>> {
        let request = self
            .item_query(format!(
                "{}/Items/{}",
                self.user_path(),
                segment(id.as_str())
            ))
            .mode(RequestMode::LiveRead);
        let valid = |body: &Value| scalar(&body["Id"]).is_some() && scalar(&body["Name"]).is_some();
        match self
            .connection
            .json_checked(request, "MediaBrowser item", valid)
            .await
        {
            Err(ServerError::Status { code: 404 } | ServerError::InvalidPayload { .. }) => Ok(None),
            Ok(body) => Ok(body.is_object().then_some(body)),
            Err(error) => Err(error),
        }
    }
}

#[async_trait]
impl Browse for MediaBrowserClient {
    async fn libraries(&self) -> ServerResult<Vec<Library>> {
        let request = self.user_request(format!("{}/Views", self.user_path()));
        let body = self
            .connection
            .json(request, "MediaBrowser libraries")
            .await?;

        Ok(wire_items(&body)
            .iter()
            .filter_map(|row| {
                Some(Library {
                    id: LibraryId::new(scalar(&row["Id"])?),
                    name: scalar(&row["Name"])?,
                    kind: kind(&row["CollectionType"]),
                })
            })
            .collect())
    }

    async fn item(&self, id: &ServerItemId) -> ServerResult<Option<Item>> {
        Ok(self
            .item_wire(id)
            .await?
            .as_ref()
            .and_then(|row| map_item(self, row)))
    }

    async fn library_inventory(
        &self,
        id: &LibraryId,
        _kind: MediaKind,
    ) -> ServerResult<akaru_servers::LibraryInventory> {
        self.inventory_for(id).await
    }

    async fn library_items(&self, id: &LibraryId, query: &BrowseQuery) -> ServerResult<Page<Item>> {
        let artists = query.kind == Some(MediaKind::Artist);
        let path = if artists {
            "/Artists/AlbumArtists"
        } else {
            "/Items"
        };
        let mut request = self.item_query(path).param("ParentId", id);

        if !artists {
            request = request.param("Recursive", true);
            request = match query.kind.and_then(wire_kind) {
                Some(kind) => request.param("IncludeItemTypes", kind),
                None => request.param("ExcludeItemTypes", "Season,Episode"),
            };
        }
        if let Some(genre) = &query.genre {
            request = request.param("Genres", genre);
        }
        if let Some(year) = query.year {
            request = request.param("Years", year);
        }
        if let Some(watched) = query.watched {
            request = request.param("Filters", if watched { "IsPlayed" } else { "IsUnplayed" });
        }
        if let Some(sort) = query.sort {
            let sort = match sort {
                SortBy::Name => "SortName",
                SortBy::Year => "ProductionYear",
                SortBy::DateAdded => "DateCreated",
                SortBy::LastPlayed => "DatePlayed",
                SortBy::Random => "Random",
            };

            request = request.param("SortBy", sort).param(
                "SortOrder",
                if query.descending {
                    "Descending"
                } else {
                    "Ascending"
                },
            );
        }

        let mut page = self.page(request, query.page, Some(id)).await?;

        if artists && page.total == Some(0) && !page.items.is_empty() {
            page.total = None;
        }

        Ok(page)
    }

    async fn children(&self, id: &ServerItemId, page: PageRequest) -> ServerResult<Page<Item>> {
        let seasons = self.item_query(format!("/Shows/{}/Seasons", segment(id.as_str())));

        match self.page(seasons, page, None).await {
            Ok(page) if !page.items.is_empty() || page.total.is_some_and(|count| count > 0) => {
                return Ok(page);
            }
            Err(ServerError::Closed) => return Err(ServerError::Closed),
            _ => {}
        }

        let request = self
            .item_query("/Items")
            .param("ParentId", id)
            .param("SortBy", "ParentIndexNumber,IndexNumber,SortName");

        self.page(request, page, None).await
    }

    async fn folders(&self, id: &LibraryId, page: PageRequest) -> ServerResult<Page<Item>> {
        let request = self
            .item_query("/Items")
            .param("ParentId", id)
            .param("IsFolder", true)
            .param("Recursive", false)
            .param("SortBy", "SortName");

        self.page(request, page, Some(id)).await
    }

    async fn playlists(&self, page: PageRequest) -> ServerResult<Page<Item>> {
        let request = self
            .item_query("/Items")
            .param("IncludeItemTypes", "Playlist")
            .param("Recursive", true);

        self.page(request, page, None).await
    }

    async fn playlist_items(
        &self,
        id: &ServerItemId,
        page: PageRequest,
    ) -> ServerResult<Page<Item>> {
        let request = self.item_query(format!("/Playlists/{}/Items", segment(id.as_str())));

        self.page(request, page, None).await
    }

    async fn filters(&self, id: &LibraryId, kind: MediaKind) -> ServerResult<Filters> {
        if self.profile.supports(ServerFeature::AggregateFilters) {
            let mut request = self.user_request("/Items/Filters").param("ParentId", id);

            if let Some(kind) = wire_kind(kind) {
                request = request.param("IncludeItemTypes", kind);
            }

            let result = self.connection.json(request, "MediaBrowser filters").await;

            match result {
                Ok(response) => {
                    return Ok(Filters {
                        genres: filter_values(rows(&response["Genres"])),
                        tags: filter_values(rows(&response["Tags"])),
                        ratings: filter_values(rows(&response["OfficialRatings"])),
                        years: filter_values(rows(&response["Years"])),
                        sorts: SORTS.to_vec(),
                    });
                }
                Err(ServerError::Status { code: 404 | 405 }) => {}
                Err(error) => return Err(error),
            }
        }

        let facet = async |name: &'static str| -> ServerResult<Vec<FilterValue>> {
            let request = self
                .user_request(name)
                .param("ParentId", id)
                .param("Recursive", true);
            let result = self
                .connection
                .json(request, "MediaBrowser filter facet")
                .await;

            match result {
                Ok(body) => Ok(filter_values(wire_items(&body))),
                Err(ServerError::Status { code: 404 | 405 }) => Ok(Vec::new()),
                Err(error) => Err(error),
            }
        };
        let (genres, tags, ratings, years) = tokio::try_join!(
            facet("/Genres"),
            facet("/Tags"),
            facet("/OfficialRatings"),
            facet("/Years")
        )?;

        Ok(Filters {
            genres,
            tags,
            ratings,
            years,
            sorts: SORTS.to_vec(),
        })
    }
}

fn filter_values(rows: &[Value]) -> Vec<FilterValue> {
    rows.iter()
        .filter_map(|row| {
            let label = scalar(row).or_else(|| scalar(&row["Name"]))?;
            let value = label.clone();

            Some(FilterValue { value, label })
        })
        .collect()
}

#[async_trait]
impl Search for MediaBrowserClient {
    async fn search_items(&self, query: &SearchQuery) -> ServerResult<Vec<Item>> {
        let term = query.term.trim();

        if term.is_empty() || query.limit == 0 {
            return Ok(Vec::new());
        }

        let mut request = self
            .item_query("/Items")
            .param("SearchTerm", term)
            .param("Recursive", true);
        let emby_movie = self
            .profile
            .supports(ServerFeature::MovieScopeThroughMediaType)
            && query.library.is_some()
            && query.kind == Some(MediaKind::Movie);

        if emby_movie {
            request = request.param("MediaTypes", "Video");
        } else {
            request = request.param(
                "IncludeItemTypes",
                query
                    .kind
                    .and_then(wire_kind)
                    .unwrap_or("Movie,Series,Episode"),
            );
        }

        if let Some(library) = &query.library {
            request = request.param("ParentId", library);
        }

        let page = self
            .page(
                request,
                PageRequest {
                    offset: 0,
                    limit: query.limit,
                },
                query.library.as_ref(),
            )
            .await?;

        Ok(page
            .items
            .into_iter()
            .filter(|item| query.kind.is_none_or(|kind| item.kind == kind))
            .collect())
    }

    async fn search_people(&self, query: &SearchQuery) -> ServerResult<Vec<Item>> {
        let term = query.term.trim();

        if term.is_empty() || query.limit == 0 {
            return Ok(Vec::new());
        }

        let request = if self.profile.supports(ServerFeature::PeopleThroughItems) {
            self.item_query("/Items")
                .param("IncludeItemTypes", "Person")
                .param("Recursive", true)
        } else {
            self.item_query("/Persons")
        };
        let request = request.param("SearchTerm", term);
        let page = self
            .page(
                request,
                PageRequest {
                    offset: 0,
                    limit: query.limit,
                },
                None,
            )
            .await?;

        Ok(page.items)
    }
}

#[cfg(test)]
mod season_tests {
    use akaru_types::ServerId;
    use serde_json::json;

    use super::*;

    #[test]
    fn mediabrowser_season_maps_image_tags_overview_and_premiere_date() {
        let server = ServerId::new("jf");
        let row = json!({
            "Id": "season-2",
            "Name": "The Storm Gate",
            "Type": "Season",
            "IndexNumber": 2,
            "Overview": "A new journey begins beyond the storm.",
            "PremiereDate": "2023-10-01T00:00:00.0000000Z",
            "ImageTags": { "Primary": "tag-p2" },
            "BackdropImageTags": ["tag-b2"]
        });

        let item = map_item_for_server(&server, &row).unwrap();

        assert_eq!(item.kind, MediaKind::Season);
        assert_eq!(item.title, "The Storm Gate");
        assert_eq!(item.season, Some(2));
        assert_eq!(item.year, Some(2023));
        assert_eq!(
            item.overview.as_deref(),
            Some("A new journey begins beyond the storm.")
        );
        assert_eq!(
            item.artwork.poster.as_deref(),
            Some("/Items/season-2/Images/Primary?tag=tag-p2")
        );
        assert_eq!(
            item.artwork.backdrop.as_deref(),
            Some("/Items/season-2/Images/Backdrop/0?tag=tag-b2")
        );
    }
}
