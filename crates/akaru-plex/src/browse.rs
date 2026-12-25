use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use akaru_servers::{
    Artwork, Browse, BrowseQuery, FilterValue, Filters, Hub, HubKind, Hubs, Item, Library,
    MediaKind, MediaRequest, Page, PageRequest, RequestMode, Search, SearchQuery, ServerError,
    ServerResult, SortBy, number, scalar, segment,
};
use akaru_types::{HubId, LibraryId, ServerId, ServerItemId, TitleKey};
use async_trait::async_trait;
use serde_json::Value;

use crate::{PlexClient, container, lookup::ids_from, rows};

const WIDEST_SEARCH: u32 = 768;

pub(crate) fn kind(value: &Value) -> MediaKind {
    match value.as_str().unwrap_or_default() {
        "movie" => MediaKind::Movie,
        "show" => MediaKind::Series,
        "season" => MediaKind::Season,
        "episode" => MediaKind::Episode,
        "artist" | "music" => MediaKind::Artist,
        "album" => MediaKind::Album,
        "track" => MediaKind::Track,
        "collection" => MediaKind::Collection,
        "playlist" => MediaKind::Playlist,
        "person" => MediaKind::Person,
        "folder" | "directory" => MediaKind::Folder,
        _ => MediaKind::Unknown,
    }
}

pub(crate) fn type_id(kind: MediaKind) -> Option<u8> {
    match kind {
        MediaKind::Movie => Some(1),
        MediaKind::Series => Some(2),
        MediaKind::Season => Some(3),
        MediaKind::Episode => Some(4),
        MediaKind::Artist => Some(8),
        MediaKind::Album => Some(9),
        MediaKind::Track => Some(10),
        MediaKind::Collection => Some(18),
        _ => None,
    }
}

fn played(row: &Value, kind: MediaKind) -> bool {
    if matches!(kind, MediaKind::Series | MediaKind::Season) {
        return number(&row["leafCount"])
            .filter(|&total| total > 0)
            .is_some_and(|total| number(&row["viewedLeafCount"]).unwrap_or(0) >= total);
    }

    number(&row["viewCount"]).unwrap_or(0) > 0
}

fn date_year(row: &Value) -> Option<u32> {
    let text = scalar(&row["originallyAvailableAt"])?;
    text.get(..4)?.parse::<u32>().ok().filter(|&year| year > 0)
}

pub(crate) fn map_item(server: &ServerId, row: &Value, fallback_kind: MediaKind) -> Option<Item> {
    let kind = match kind(&row["type"]) {
        MediaKind::Unknown => fallback_kind,
        value => value,
    };
    let id = ServerItemId::new(
        folder_path(row, kind)
            .or_else(|| scalar(&row["ratingKey"]))
            .or_else(|| {
                matches!(kind, MediaKind::Folder | MediaKind::Person)
                    .then(|| scalar(&row["id"]).or_else(|| scalar(&row["key"])))
                    .flatten()
            })?,
    );
    let title = scalar(&row["title"]).or_else(|| scalar(&row["tag"]))?;

    Some(Item {
        key: TitleKey::Server {
            server: server.clone(),
            item: id.clone(),
        },
        id,
        title,
        overview: scalar(&row["summary"]),
        genres: rows(&row["Genre"])
            .iter()
            .filter_map(|genre| scalar(&genre["tag"]))
            .collect(),
        kind,
        library: scalar(&row["librarySectionID"])
            .or_else(|| scalar(&row["librarySectionKey"]))
            .or_else(|| scalar(&row["targetLibrarySectionID"]))
            .map(LibraryId::new),
        parent: scalar(&row["parentRatingKey"]).map(ServerItemId::new),
        series: scalar(&row["grandparentRatingKey"]).map(ServerItemId::new),
        series_title: scalar(&row["grandparentTitle"]).or_else(|| {
            (kind == MediaKind::Album)
                .then(|| scalar(&row["parentTitle"]))
                .flatten()
        }),
        year: number(&row["year"])
            .and_then(|value| value.try_into().ok())
            .or_else(|| date_year(row)),
        season: number(
            &row[if kind == MediaKind::Season {
                "index"
            } else {
                "parentIndex"
            }],
        )
        .and_then(|value| value.try_into().ok()),
        episode: number(&row["index"]).and_then(|value| value.try_into().ok()),
        duration: number(&row["duration"]).map(Duration::from_millis),
        progress: Duration::from_millis(number(&row["viewOffset"]).unwrap_or(0)),
        played: played(row, kind),
        last_played: scalar(&row["lastViewedAt"]),
        date_added: scalar(&row["addedAt"]),
        album_title: (kind == MediaKind::Track)
            .then(|| scalar(&row["parentTitle"]))
            .flatten(),
        ids: ids_from(row, kind),
        artwork: Artwork {
            poster: scalar(&row["thumb"]).or_else(|| match kind {
                MediaKind::Track => scalar(&row["parentThumb"]),
                MediaKind::Playlist => scalar(&row["composite"]),
                _ => None,
            }),
            backdrop: scalar(&row["art"]).or_else(|| scalar(&row["grandparentArt"])),
            logo: None,
        },
    })
}

pub(crate) fn hub_kind(identifier: &str) -> HubKind {
    let name = identifier.to_ascii_lowercase();

    if name.contains("continue") {
        HubKind::ContinueWatching
    } else if name.contains("nextup") || name.contains("next-up") || name.contains("ondeck") {
        HubKind::NextUp
    } else if name.contains("recent") {
        HubKind::Latest
    } else if name.contains("related") || name.contains("similar") {
        HubKind::Related
    } else if name.contains("recommend") {
        HubKind::Recommendations
    } else {
        HubKind::Other
    }
}

fn resumes(kind: HubKind) -> bool {
    matches!(kind, HubKind::ContinueWatching | HubKind::NextUp)
}

fn is_undated_episode(item: &Item) -> bool {
    item.kind == MediaKind::Episode && item.progress.is_zero() && item.last_played.is_none()
}

fn folder_path(row: &Value, kind: MediaKind) -> Option<String> {
    let path = row["key"].as_str()?;

    if kind != MediaKind::Folder || !path.starts_with("/library/sections/") {
        return None;
    }

    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let query = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| key == "parent")
        .collect::<Vec<_>>();

    if query.is_empty() {
        return Some(path.to_owned());
    }

    Some(
        url::form_urlencoded::Serializer::new(format!("{path}?"))
            .extend_pairs(query)
            .finish(),
    )
}

pub(crate) fn metadata_request(id: &ServerItemId) -> MediaRequest {
    MediaRequest::get(format!("/library/metadata/{}", segment(id.as_str())))
        .param("includeGuids", 1)
}

impl PlexClient {
    pub(crate) async fn metadata(
        &self,
        id: &ServerItemId,
        streams: bool,
    ) -> ServerResult<Option<Value>> {
        let request = metadata_request(id).mode(RequestMode::LiveRead);
        let request = if streams {
            request
                .param("includeStreams", 1)
                .param("includeMarkers", 1)
        } else {
            request
        };
        let valid = |body: &Value| {
            let container = container(body);

            container["Metadata"].is_array()
                && rows(&container["Metadata"]).iter().all(|row| {
                    scalar(&row["ratingKey"]).is_some() && scalar(&row["title"]).is_some()
                })
        };

        let body = match self
            .connection
            .json_checked(request, "Plex item", valid)
            .await
        {
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            result => result?,
        };
        let container = container(&body);

        if !container.is_object()
            || (!container["Metadata"].is_null() && !container["Metadata"].is_array())
        {
            return Err(ServerError::InvalidPayload {
                resource: "Plex item",
            });
        }

        Ok(rows(&container["Metadata"]).first().cloned())
    }

    pub(crate) async fn page(
        &self,
        request: MediaRequest,
        page: PageRequest,
        fallback: MediaKind,
    ) -> ServerResult<Page<Item>> {
        let request = request
            .param("X-Plex-Container-Start", page.offset)
            .param("X-Plex-Container-Size", page.limit);
        let response = self.connection.json(request, "Plex page").await?;
        let container = container(&response);
        let mut items: Vec<_> = rows(&container["Metadata"])
            .iter()
            .filter_map(|row| map_item(self.connection.id(), row, fallback))
            .collect();

        items.extend(
            rows(&container["Directory"])
                .iter()
                .filter_map(|row| map_item(self.connection.id(), row, MediaKind::Folder)),
        );

        Ok(Page {
            items,
            total: number(&container["totalSize"]).and_then(|value| value.try_into().ok()),
        })
    }

    async fn fetch_hubs(&self, path: String, limit: u32) -> ServerResult<Vec<Hub>> {
        let request = MediaRequest::get(path)
            .param("count", limit)
            .param("includeEmpty", 0)
            .mode(RequestMode::HubRead);
        let response = self.connection.json(request, "Plex hubs").await?;
        let hubs = rows(&container(&response)["Hub"])
            .iter()
            .filter_map(|hub| {
                let id = scalar(&hub["hubIdentifier"]).or_else(|| scalar(&hub["key"]))?;
                let title = scalar(&hub["title"]).unwrap_or_else(|| id.clone());
                let items = rows(&hub["Metadata"])
                    .iter()
                    .filter_map(|row| map_item(self.connection.id(), row, MediaKind::Unknown))
                    .collect::<Vec<_>>();
                (!items.is_empty()).then_some(Hub {
                    kind: hub_kind(&id),
                    id: HubId::new(id),
                    title,
                    items,
                })
            })
            .collect();

        Ok(hubs)
    }

    async fn stamp_played_dates(&self, hubs: &mut [Hub]) {
        let shows: BTreeSet<_> = hubs
            .iter()
            .filter(|hub| resumes(hub.kind))
            .flat_map(|hub| hub.items.iter())
            .filter(|item| is_undated_episode(item))
            .filter_map(|item| item.series.as_ref())
            .map(|show| segment(show.as_str()))
            .collect();

        if shows.is_empty() {
            return;
        }

        let shows = shows.into_iter().collect::<Vec<_>>().join(",");
        let request =
            MediaRequest::get(format!("/library/metadata/{shows}")).mode(RequestMode::HubRead);
        let Ok(response) = self.connection.json(request, "Plex shows").await else {
            return;
        };
        let dates: BTreeMap<_, _> = rows(&container(&response)["Metadata"])
            .iter()
            .filter_map(|row| Some((scalar(&row["ratingKey"])?, scalar(&row["lastViewedAt"])?)))
            .collect();

        for item in hubs
            .iter_mut()
            .filter(|hub| resumes(hub.kind))
            .flat_map(|hub| hub.items.iter_mut())
            .filter(|item| is_undated_episode(item))
        {
            item.last_played = item
                .series
                .as_ref()
                .and_then(|show| dates.get(show.as_str()).cloned());
        }
    }

    async fn search(&self, query: &SearchQuery, people: bool) -> ServerResult<Vec<Item>> {
        let term = query.term.trim();

        if term.is_empty() || query.limit == 0 {
            return Ok(Vec::new());
        }

        let search_types = if people {
            "people"
        } else {
            match query.kind {
                Some(MediaKind::Movie) => "movies",
                Some(MediaKind::Series) => "tv",
                Some(MediaKind::Artist | MediaKind::Album | MediaKind::Track) => "music",
                _ => "movies,tv",
            }
        };
        let wanted = |item: &Item| {
            let titled = people
                || query.kind.map_or(
                    matches!(item.kind, MediaKind::Movie | MediaKind::Series),
                    |kind| item.kind == kind,
                );
            let shelved = query
                .library
                .as_ref()
                .is_none_or(|library| item.library.as_ref() == Some(library));

            titled && shelved
        };
        let fallback = if people {
            MediaKind::Person
        } else {
            MediaKind::Unknown
        };
        let key = if people { "Directory" } else { "Metadata" };
        let mut limit = if people {
            query.limit.max(100)
        } else {
            query.limit
        };
        let mut previous_rows = 0;

        loop {
            let request = MediaRequest::get("/library/search")
                .param("query", term)
                .param("limit", limit)
                .param("searchTypes", search_types)
                .param("includeGuids", 1)
                .param("X-Plex-Container-Size", limit)
                .param("includeCollections", u8::from(people))
                .param("includeExternalMedia", u8::from(people));
            let response = self.connection.json(request, "Plex search").await?;

            let entries = rows(&container(&response)["SearchResult"]);
            let items = entries
                .iter()
                .filter(|entry| !people || matches!(number(&entry[key]["tagType"]), Some(4 | 6)))
                .filter_map(|entry| map_item(self.connection.id(), &entry[key], fallback))
                .collect::<Vec<_>>();
            let received = items.len();
            let mut seen = BTreeSet::new();

            let mut matches = items.into_iter().filter(wanted).collect::<Vec<_>>();

            let hidden = received > matches.len();

            matches.retain(|item| seen.insert(item.id.clone()));

            let filled = matches.len() >= query.limit as usize;
            let exhausted = entries.len() < limit as usize || entries.len() <= previous_rows;

            if people || filled || !hidden || exhausted || limit >= WIDEST_SEARCH {
                matches.truncate(query.limit as usize);
                return Ok(matches);
            }

            previous_rows = entries.len();
            limit = limit.saturating_mul(4).min(WIDEST_SEARCH);
        }
    }
}

#[async_trait]
impl Browse for PlexClient {
    async fn libraries(&self) -> ServerResult<Vec<Library>> {
        let response = self
            .connection
            .json(MediaRequest::get("/library/sections"), "Plex libraries")
            .await?;

        Ok(rows(&container(&response)["Directory"])
            .iter()
            .filter_map(|row| {
                Some(Library {
                    id: LibraryId::new(scalar(&row["key"])?),
                    name: scalar(&row["title"])?,
                    kind: kind(&row["type"]),
                })
            })
            .collect())
    }

    async fn item(&self, id: &ServerItemId) -> ServerResult<Option<Item>> {
        self.metadata(id, false)
            .await?
            .map(|row| {
                map_item(self.connection.id(), &row, MediaKind::Unknown).ok_or(
                    ServerError::InvalidPayload {
                        resource: "Plex item",
                    },
                )
            })
            .transpose()
    }

    async fn library_inventory(
        &self,
        id: &LibraryId,
        kind: MediaKind,
    ) -> ServerResult<akaru_servers::LibraryInventory> {
        self.inventory_for(id, kind).await
    }

    async fn library_items(&self, id: &LibraryId, query: &BrowseQuery) -> ServerResult<Page<Item>> {
        let path = if id.as_str() == "shared" {
            "/library/shared/all".to_owned()
        } else {
            format!("/library/sections/{}/all", segment(id.as_str()))
        };
        let mut request = MediaRequest::get(path).param("includeGuids", 1);

        if let Some(kind) = query.kind.and_then(type_id) {
            request = request.param("type", kind);
        }
        if let Some(year) = query.year {
            request = request.param("year", year);
        }
        if let Some(genre) = &query.genre {
            request = request.param("genre", genre);
        }
        if let Some(watched) = query.watched {
            request = request.param("unwatched", u8::from(!watched));
        }
        if let Some(sort) = query.sort {
            let sort = match sort {
                SortBy::Name => "titleSort",
                SortBy::Year => "year",
                SortBy::DateAdded => "addedAt",
                SortBy::LastPlayed => "lastViewedAt",
                SortBy::Random => "random",
            };
            let order = if query.descending { "desc" } else { "asc" };

            request = request.param("sort", format!("{sort}:{order}"));
        }

        let mut page = self.page(request, query.page, MediaKind::Unknown).await?;

        for item in &mut page.items {
            item.library.get_or_insert_with(|| id.clone());
        }

        Ok(page)
    }

    async fn children(&self, id: &ServerItemId, page: PageRequest) -> ServerResult<Page<Item>> {
        let request = if id.as_str().starts_with("/library/sections/") {
            MediaRequest::get(id.as_str())
        } else {
            MediaRequest::get(format!(
                "/library/metadata/{}/children",
                segment(id.as_str())
            ))
            .param("includeStreams", 1)
        };

        self.page(request, page, MediaKind::Unknown).await
    }

    async fn folders(&self, id: &LibraryId, page: PageRequest) -> ServerResult<Page<Item>> {
        self.page(
            MediaRequest::get(format!("/library/sections/{}/folder", segment(id.as_str())))
                .param("includeCollections", 0),
            page,
            MediaKind::Folder,
        )
        .await
    }

    async fn playlists(&self, page: PageRequest) -> ServerResult<Page<Item>> {
        self.page(
            MediaRequest::get("/playlists").param("playlistType", "video"),
            page,
            MediaKind::Playlist,
        )
        .await
    }

    async fn playlist_items(
        &self,
        id: &ServerItemId,
        page: PageRequest,
    ) -> ServerResult<Page<Item>> {
        self.page(
            MediaRequest::get(format!("/playlists/{}/items", segment(id.as_str()))),
            page,
            MediaKind::Unknown,
        )
        .await
    }

    async fn filters(&self, id: &LibraryId, _kind: MediaKind) -> ServerResult<Filters> {
        let request = MediaRequest::get(format!(
            "/library/sections/{}/categories",
            segment(id.as_str())
        ));
        let response = self
            .connection
            .json(request, "Plex library categories")
            .await?;
        let genres = rows(&container(&response)["Directory"])
            .iter()
            .filter_map(|row| {
                Some(FilterValue {
                    value: self
                        .connection
                        .resource_url(row["key"].as_str()?)
                        .ok()?
                        .query_pairs()
                        .find(|(key, _)| key == "genre")?
                        .1
                        .into_owned(),
                    label: scalar(&row["title"])?,
                })
            })
            .collect();

        Ok(Filters {
            genres,
            sorts: vec![
                SortBy::Name,
                SortBy::Year,
                SortBy::DateAdded,
                SortBy::LastPlayed,
                SortBy::Random,
            ],
            ..Filters::default()
        })
    }
}

#[async_trait]
impl Search for PlexClient {
    async fn search_items(&self, query: &SearchQuery) -> ServerResult<Vec<Item>> {
        self.search(query, false).await
    }

    async fn search_people(&self, query: &SearchQuery) -> ServerResult<Vec<Item>> {
        self.search(query, true).await
    }
}

#[async_trait]
impl Hubs for PlexClient {
    async fn hubs(&self, library: Option<&LibraryId>, limit: u32) -> ServerResult<Vec<Hub>> {
        let path = library.map_or_else(
            || "/hubs".to_owned(),
            |id| format!("/hubs/sections/{}", segment(id.as_str())),
        );

        let mut hubs = self.fetch_hubs(path, limit).await?;

        self.stamp_played_dates(&mut hubs).await;

        Ok(hubs)
    }

    async fn related(&self, item: &ServerItemId, limit: u32) -> ServerResult<Vec<Hub>> {
        self.fetch_hubs(
            format!("/hubs/metadata/{}/related", segment(item.as_str())),
            limit,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use akaru_servers::HubKind;

    use super::hub_kind;

    #[test]
    fn plex_web_home_hubs_keep_their_meaning() {
        assert_eq!(hub_kind("home.continue"), HubKind::ContinueWatching);
        assert_eq!(hub_kind("home.continueWatching"), HubKind::ContinueWatching);
        assert_eq!(hub_kind("home.ondeck"), HubKind::NextUp);
        assert_eq!(hub_kind("tv.ondeck"), HubKind::NextUp);
        assert_eq!(hub_kind("home.movies.recent"), HubKind::Latest);
        assert_eq!(hub_kind("movie.similar"), HubKind::Related);
        assert_eq!(hub_kind("home.playlists"), HubKind::Other);
    }
}

#[cfg(test)]
mod watch_tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn plex_shows_and_seasons_use_episode_completion_not_play_count() {
        let server = ServerId::new("fixture");

        for kind in ["show", "season"] {
            for (total, viewed, watched) in [
                (12, 0, false),
                (12, 1, false),
                (12, 12, true),
                (0, 0, false),
            ] {
                let row = json!({
                    "ratingKey": "7", "title": "Fixture", "type": kind,
                    "viewCount": 1, "leafCount": total, "viewedLeafCount": viewed
                });

                assert_eq!(
                    map_item(&server, &row, MediaKind::Unknown).unwrap().played,
                    watched
                );
            }

            let missing =
                json!({"ratingKey": "7", "title": "Fixture", "type": kind, "viewCount": 1});

            assert!(
                !map_item(&server, &missing, MediaKind::Unknown)
                    .unwrap()
                    .played
            );
        }

        for (plays, watched) in [(0, false), (1, true)] {
            let row = json!({"ratingKey": "8", "title": "Fixture", "type": "episode",
                "viewCount": plays, "viewOffset": 120000, "globalViewCount": 500});

            assert_eq!(
                map_item(&server, &row, MediaKind::Unknown).unwrap().played,
                watched
            );
        }
    }

    #[test]
    fn plex_season_maps_thumb_art_summary_and_year() {
        let server = ServerId::new("fixture");
        let row = json!({
            "ratingKey": "101",
            "type": "season",
            "title": "The Storm Gate",
            "index": 2,
            "thumb": "/library/metadata/101/thumb/9",
            "art": "/library/metadata/101/art/9",
            "summary": "Beyond the gate lies the second arc.",
            "originallyAvailableAt": "2024-04-06"
        });

        let item = map_item(&server, &row, MediaKind::Unknown).unwrap();

        assert_eq!(item.kind, MediaKind::Season);
        assert_eq!(item.title, "The Storm Gate");
        assert_eq!(item.season, Some(2));
        assert_eq!(item.year, Some(2024));
        assert_eq!(
            item.overview.as_deref(),
            Some("Beyond the gate lies the second arc.")
        );
        assert_eq!(
            item.artwork.poster.as_deref(),
            Some("/library/metadata/101/thumb/9")
        );
        assert_eq!(
            item.artwork.backdrop.as_deref(),
            Some("/library/metadata/101/art/9")
        );
    }
}
