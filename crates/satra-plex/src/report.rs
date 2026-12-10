use async_trait::async_trait;
use satra_servers::{
    MediaRequest, PlaybackReport, PlaybackState, PlaybackUpdate, RequestMode, ServerError,
    ServerResult, WatchState, decode_json, duration_millis, scalar,
};
use satra_types::ServerItemId;

use crate::{PlexClient, container};

#[async_trait]
impl PlaybackReport for PlexClient {
    async fn report(&self, update: &PlaybackUpdate) -> ServerResult<()> {
        let state = match update.state {
            PlaybackState::Started | PlaybackState::Playing => "playing",
            PlaybackState::Paused => "paused",
            PlaybackState::Stopped => "stopped",
        };
        let mode = if update.state == PlaybackState::Stopped {
            RequestMode::Write
        } else {
            RequestMode::Report
        };

        let mut request = MediaRequest::write("POST", "/:/timeline")
            .mode(mode)
            .param("ratingKey", &update.item)
            .param("key", format!("/library/metadata/{}", update.item))
            .param("state", state)
            .param("time", update.position_millis());

        if let Some(duration) = update.duration {
            request = request.param("duration", duration_millis(duration));
        }
        if let Some(session) = &update.play_session {
            request = request.header("X-Plex-Session-Identifier", session);
        }

        let response = self.connection.request(request).await?;

        if update.state != PlaybackState::Stopped && !response.body.is_empty() {
            let body = decode_json(&response, "Plex timeline")?;

            if let Some(code) =
                scalar(&container(&body)["terminationCode"]).and_then(|code| code.parse().ok())
            {
                return Err(ServerError::PlaybackTerminated { code });
            }
        }

        Ok(())
    }
}

#[async_trait]
impl WatchState for PlexClient {
    async fn set_watched(&self, item: &ServerItemId, watched: bool) -> ServerResult<()> {
        let path = if watched {
            "/:/scrobble"
        } else {
            "/:/unscrobble"
        };

        self.connection
            .request(
                MediaRequest::write("GET", path)
                    .param("key", item)
                    .param("identifier", "com.plexapp.plugins.library"),
            )
            .await?;

        Ok(())
    }

    async fn save_progress(&self, update: &PlaybackUpdate) -> ServerResult<()> {
        let mut update = update.clone();

        update.state = PlaybackState::Stopped;
        self.report(&update).await
    }

    async fn rate(&self, item: &ServerItemId, rating: Option<u8>) -> ServerResult<()> {
        if rating.is_some_and(|value| value > 10) {
            return Err(ServerError::InvalidInput { field: "rating" });
        }

        self.connection
            .request(
                MediaRequest::write("PUT", "/:/rate")
                    .param("key", item)
                    .param("identifier", "com.plexapp.plugins.library")
                    .param("rating", rating.map_or(-1, i32::from)),
            )
            .await?;

        Ok(())
    }

    async fn set_favorite(&self, _item: &ServerItemId, _favorite: bool) -> ServerResult<()> {
        Err(ServerError::Unsupported {
            feature: "Plex favorites",
        })
    }

    async fn remove_from_continue_watching(&self, item: &ServerItemId) -> ServerResult<()> {
        self.connection
            .request(
                MediaRequest::write("PUT", "/actions/removeFromContinueWatching")
                    .param("ratingKey", item),
            )
            .await?;

        Ok(())
    }
}
