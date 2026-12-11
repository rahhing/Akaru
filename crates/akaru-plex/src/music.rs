use std::time::Duration;

use akaru_servers::{
    Browse, Item, MediaKind, MediaRequest, Music, Page, PageRequest, ServerError, ServerResult,
    collect_music_pages, lyrics_as_lrc, number, scalar, segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;
use roxmltree::Document;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    PlexClient,
    browse::{map_item, metadata_request},
    container, rows,
};

impl PlexClient {
    async fn artist_music(
        &self,
        id: &ServerItemId,
        kind: MediaKind,
        limit: Option<u32>,
    ) -> ServerResult<Vec<Item>> {
        let Some(artist) = self.metadata(id, false).await? else {
            return Ok(Vec::new());
        };
        let library =
            scalar(&artist["librarySectionID"]).or_else(|| scalar(&artist["librarySectionKey"]));
        let albums = kind == MediaKind::Album;
        let request = || match &library {
            Some(library) => {
                MediaRequest::get(format!("/library/sections/{}/all", segment(library)))
                    .param("type", if albums { 9 } else { 10 })
                    .param("artist.id", id)
                    .param(
                        "sort",
                        if albums {
                            "album.year:desc"
                        } else {
                            "track.viewCount:desc"
                        },
                    )
            }
            None => MediaRequest::get(format!(
                "/library/metadata/{}/{}",
                segment(id.as_str()),
                if albums { "children" } else { "allLeaves" },
            )),
        };

        if let Some(limit) = limit {
            let page = PageRequest { offset: 0, limit };

            return Ok(self.page(request(), page, kind).await?.items);
        }

        collect_music_pages(|page| self.page(request(), page, kind)).await
    }
}

#[async_trait]
impl Music for PlexClient {
    async fn albums(&self, artist: &ServerItemId) -> ServerResult<Vec<Item>> {
        self.artist_music(artist, MediaKind::Album, None).await
    }

    async fn tracks(&self, album: &ServerItemId) -> ServerResult<Vec<Item>> {
        collect_music_pages(|page| self.children(album, page)).await
    }

    async fn artist_tracks(
        &self,
        artist: &ServerItemId,
        limit: Option<u32>,
    ) -> ServerResult<Vec<Item>> {
        self.artist_music(artist, MediaKind::Track, limit).await
    }

    async fn music_playlists(&self, page: PageRequest) -> ServerResult<Page<Item>> {
        self.page(
            MediaRequest::get("/playlists").param("playlistType", "audio"),
            page,
            MediaKind::Playlist,
        )
        .await
    }

    async fn music_playlist(&self, id: &ServerItemId) -> ServerResult<Option<Item>> {
        let request = MediaRequest::get(format!("/playlists/{}", segment(id.as_str())));
        let response = match self.connection.json(request, "Plex music playlist").await {
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            result => result?,
        };

        Ok(rows(&container(&response)["Metadata"])
            .first()
            .filter(|row| row["playlistType"] == "audio")
            .and_then(|row| map_item(self.connection.id(), row, MediaKind::Playlist)))
    }

    async fn lyrics(&self, track: &ServerItemId) -> ServerResult<Option<String>> {
        let request = metadata_request(track)
            .param("includeStreams", 1)
            .param("checkFiles", 1);
        let response = match self
            .connection
            .json(request, "Plex track lyrics metadata")
            .await
        {
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            result => result?,
        };
        let path = entries(&container(&response)["Metadata"])
            .flat_map(|row| entries(&row["Media"]))
            .flat_map(|row| entries(&row["Part"]))
            .flat_map(|row| entries(&row["Stream"]))
            .filter(|row| number(&row["streamType"]) == Some(4))
            .filter_map(|row| {
                let path =
                    scalar(&row["key"]).filter(|key| key.starts_with("/library/streams/"))?;
                let format = scalar(&row["format"]).or_else(|| scalar(&row["codec"]));
                let synced = format.is_some_and(|format| format.eq_ignore_ascii_case("lrc"));

                Some((synced, path))
            })
            .max_by_key(|(synced, _)| *synced);

        let Some((_, path)) = path else {
            return Ok(None);
        };
        let request = MediaRequest::get(path)
            .param("format", "xml")
            .header("Accept", "application/xml");
        let body = match self
            .connection
            .request_checked(request, |response| {
                std::str::from_utf8(&response.body).is_ok()
            })
            .await
        {
            Err(ServerError::Status { code: 404 }) => return Ok(None),
            result => result?,
        };
        let body = std::str::from_utf8(&body.body).map_err(|_| ServerError::InvalidPayload {
            resource: "Plex lyrics",
        })?;

        parse_lyrics(body)
    }

    async fn instant_mix(&self, item: &ServerItemId) -> ServerResult<Vec<Item>> {
        let server = segment(self.connection.id().as_str());
        let item = segment(item.as_str());
        let station = Uuid::new_v4();
        let uri = format!(
            "server://{server}/com.plexapp.plugins.library/library/metadata/{item}/station/{station}?type=10"
        );
        let request = MediaRequest::write("POST", "/playQueues")
            .param("type", "audio")
            .param("uri", uri)
            .param("shuffle", 0)
            .param("repeat", 0)
            .param("continuous", 0);
        let response = self.connection.json(request, "Plex instant mix").await?;

        Ok(rows(&container(&response)["Metadata"])
            .iter()
            .filter_map(|row| map_item(self.connection.id(), row, MediaKind::Track))
            .filter(|item| item.kind == MediaKind::Track)
            .take(100)
            .collect())
    }
}

fn entries(value: &Value) -> impl Iterator<Item = &Value> {
    let values = if value.is_object() || value.is_string() {
        std::slice::from_ref(value)
    } else {
        rows(value)
    };

    values.iter()
}

fn parse_lyrics(body: &str) -> ServerResult<Option<String>> {
    let body = body.trim_start_matches('\u{feff}').trim();
    let invalid = || ServerError::InvalidPayload {
        resource: "Plex lyrics",
    };

    if body.starts_with('<') {
        let document = Document::parse(body).map_err(|_| invalid())?;

        return Ok(document
            .descendants()
            .filter(|node| node.has_tag_name("Lyrics"))
            .find_map(|lyrics| {
                let timed = !matches!(lyrics.attribute("timed"), Some("0" | "false"));
                let lines = lyrics
                    .children()
                    .filter(|node| node.has_tag_name("Line"))
                    .map(|line| {
                        let mut spans = line
                            .children()
                            .filter(|node| node.has_tag_name("Span"))
                            .peekable();

                        let start = line
                            .attribute("startOffset")
                            .or_else(|| spans.peek().and_then(|span| span.attribute("startOffset")))
                            .and_then(|start| start.parse().ok())
                            .filter(|_| timed)
                            .map(Duration::from_millis);
                        let text = if spans.peek().is_some() {
                            spans
                                .filter_map(|span| span.attribute("text").or_else(|| span.text()))
                                .collect()
                        } else {
                            line.attribute("text")
                                .or_else(|| line.text())
                                .unwrap_or_default()
                                .to_owned()
                        };

                        (start, text)
                    })
                    .collect::<Vec<_>>();

                lyrics_as_lrc(lines.iter().map(|(start, line)| (*start, line.trim())))
            }));
    }
    if body.starts_with('{') {
        let value: Value = serde_json::from_str(body).map_err(|_| invalid())?;

        return Ok(entries(&container(&value)["Lyrics"]).find_map(|lyrics| {
            let timed = lyrics["timed"] != false
                && !matches!(scalar(&lyrics["timed"]).as_deref(), Some("0" | "false"));
            let lines = entries(&lyrics["Line"])
                .map(|line| {
                    let mut spans = entries(&line["Span"]).peekable();

                    let start = number(&line["startOffset"])
                        .or_else(|| spans.peek().and_then(|span| number(&span["startOffset"])))
                        .filter(|_| timed)
                        .map(Duration::from_millis);
                    let text = if spans.peek().is_some() {
                        spans.filter_map(lyric_text).collect()
                    } else {
                        lyric_text(line).unwrap_or_default()
                    };

                    (start, text)
                })
                .collect::<Vec<_>>();

            lyrics_as_lrc(lines.iter().map(|(start, line)| (*start, line.trim())))
        }));
    }

    Ok((!body.is_empty()).then(|| body.to_owned()))
}

fn lyric_text(value: &Value) -> Option<String> {
    scalar(value)
        .or_else(|| scalar(&value["text"]))
        .or_else(|| scalar(&value["Text"]))
}
