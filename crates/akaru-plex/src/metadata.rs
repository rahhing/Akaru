use akaru_servers::{
    EditableMetadata, MatchQuery, MediaRequest, MetadataEdit, RequestMode, ServerError,
    ServerMatch, ServerResult, decode_json, number, scalar, segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;
use serde_json::Value;

use crate::{
    PlexClient,
    browse::{kind, type_id},
    container, rows,
};

const FIELDS: [&str; 6] = [
    "title",
    "titleSort",
    "originalTitle",
    "summary",
    "studio",
    "contentRating",
];

#[async_trait]
impl MetadataEdit for PlexClient {
    async fn editable(&self, item: &ServerItemId) -> ServerResult<Option<EditableMetadata>> {
        Ok(self.metadata(item, false).await?.map(|row| editable(&row)))
    }

    async fn save_metadata(
        &self,
        item: &ServerItemId,
        before: &EditableMetadata,
        after: &EditableMetadata,
    ) -> ServerResult<()> {
        let row = self
            .metadata(item, false)
            .await?
            .ok_or(ServerError::InvalidPayload {
                resource: "Plex item",
            })?;
        let section = scalar(&row["librarySectionID"]).ok_or(ServerError::InvalidPayload {
            resource: "Plex item section",
        })?;
        let kind = type_id(kind(&row["type"])).ok_or(ServerError::Unsupported {
            feature: "metadata editing for this item",
        })?;

        let edit = || {
            MediaRequest::write(
                "PUT",
                format!("/library/sections/{}/all", segment(&section)),
            )
            .param("type", kind)
            .param("id", item)
        };
        let mut request = edit();
        let mut changed = false;

        for ((name, old), new) in FIELDS
            .into_iter()
            .zip(text_fields(before))
            .zip(text_fields(after))
        {
            if old != new {
                request = request
                    .param(format!("{name}.value"), new)
                    .param(format!("{name}.locked"), 1);
                changed = true;
            }
        }

        if before.year != after.year {
            request = request
                .param(
                    "year.value",
                    after.year.map(|year| year.to_string()).unwrap_or_default(),
                )
                .param("year.locked", 1);
            changed = true;
        }

        let removed: Vec<&String> = before
            .genres
            .iter()
            .filter(|genre| !after.genres.contains(genre))
            .collect();
        let (separate, joined): (Vec<&String>, Vec<&String>) =
            removed.into_iter().partition(|genre| genre.contains(','));

        if before.genres != after.genres {
            request = genres(request, &after.genres);

            if !joined.is_empty() {
                request = request.param(
                    "genre[].tag.tag-",
                    joined
                        .iter()
                        .map(|genre| genre.as_str())
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }

            changed = true;
        }

        if changed {
            self.connection.request(request).await?;
        }

        for genre in separate {
            self.connection
                .request(genres(edit(), &after.genres).param("genre[].tag.tag-", genre))
                .await?;
        }

        for (target, old, new) in [
            ("poster", &before.poster, &after.poster),
            ("art", &before.backdrop, &after.backdrop),
        ] {
            if let Some(url) = new.as_deref().filter(|url| {
                old.as_deref() != Some(*url)
                    && (url.starts_with("https://") || url.starts_with("http://"))
            }) {
                self.connection
                    .request(
                        MediaRequest::write(
                            "PUT",
                            format!("/library/metadata/{}/{target}", segment(item.as_str())),
                        )
                        .param("url", url),
                    )
                    .await?;
            }
        }

        Ok(())
    }

    async fn matches(
        &self,
        item: &ServerItemId,
        query: &MatchQuery,
    ) -> ServerResult<Vec<ServerMatch>> {
        let mut request = MediaRequest::get(format!(
            "/library/metadata/{}/matches",
            segment(item.as_str())
        ))
        .mode(RequestMode::LiveRead)
        .param("manual", 1);

        if !query.title.trim().is_empty() {
            request = request.param("title", query.title.trim());
        }
        if let Some(year) = query.year {
            request = request.param("year", year);
        }

        let body = decode_json(
            &self.connection.request(request).await?,
            "Plex match results",
        )?;

        Ok(rows(&container(&body)["SearchResult"])
            .iter()
            .filter_map(server_match)
            .collect())
    }

    async fn apply_match(&self, item: &ServerItemId, choice: &ServerMatch) -> ServerResult<()> {
        let mut request = MediaRequest::write(
            "PUT",
            format!("/library/metadata/{}/match", segment(item.as_str())),
        )
        .param("guid", &choice.guid);

        if !choice.name.is_empty() {
            request = request.param("name", &choice.name);
        }
        if let Some(year) = choice.year {
            request = request.param("year", year);
        }

        self.connection.request(request).await?;

        Ok(())
    }

    async fn refresh_metadata(&self, item: &ServerItemId) -> ServerResult<()> {
        self.connection
            .request(MediaRequest::write(
                "PUT",
                format!("/library/metadata/{}/refresh", segment(item.as_str())),
            ))
            .await?;

        Ok(())
    }
}

fn text_fields(metadata: &EditableMetadata) -> [&String; 6] {
    [
        &metadata.title,
        &metadata.sort_title,
        &metadata.original_title,
        &metadata.summary,
        &metadata.studio,
        &metadata.content_rating,
    ]
}

fn genres(mut request: MediaRequest, genres: &[String]) -> MediaRequest {
    for (index, genre) in genres.iter().enumerate() {
        request = request.param(format!("genre[{index}].tag.tag"), genre);
    }

    request.param("genre.locked", 1)
}

fn editable(row: &Value) -> EditableMetadata {
    let text = |name: &str| scalar(&row[name]).unwrap_or_default();

    EditableMetadata {
        title: text("title"),
        sort_title: text("titleSort"),
        original_title: text("originalTitle"),
        year: number(&row["year"]).and_then(|year| year.try_into().ok()),
        summary: text("summary"),
        studio: text("studio"),
        content_rating: text("contentRating"),
        genres: rows(&row["Genre"])
            .iter()
            .filter_map(|genre| scalar(&genre["tag"]))
            .collect(),
        poster: scalar(&row["thumb"]),
        backdrop: scalar(&row["art"]),
    }
}

fn server_match(row: &Value) -> Option<ServerMatch> {
    let guid = scalar(&row["guid"]).filter(|guid| !guid.is_empty())?;

    Some(ServerMatch {
        guid,
        name: scalar(&row["name"]).unwrap_or_default(),
        year: number(&row["year"]).and_then(|year| year.try_into().ok()),
        score: number(&row["score"]).and_then(|score| score.try_into().ok()),
        thumb: scalar(&row["thumb"]).filter(|thumb| !thumb.is_empty()),
        summary: scalar(&row["summary"]).filter(|summary| !summary.is_empty()),
        matched: row["matched"]
            .as_bool()
            .or_else(|| number(&row["matched"]).map(|value| value == 1))
            .unwrap_or(false),
    })
}
