use akaru_servers::{
    MediaRequest, PlayMethod, PlaybackReport, PlaybackState, PlaybackUpdate, RequestMode,
    ServerError, ServerFeature, ServerResult, WatchState, decode_json, number, segment,
};
use akaru_types::ServerItemId;
use async_trait::async_trait;
use serde_json::json;

use crate::{MediaBrowserClient, duration_ticks};

impl MediaBrowserClient {
    fn played_path(&self, item: &ServerItemId) -> String {
        if self.legacy_routes() {
            format!(
                "{}/PlayedItems/{}",
                self.user_path(),
                segment(item.as_str())
            )
        } else {
            format!("/UserPlayedItems/{}", segment(item.as_str()))
        }
    }

    fn favorite_path(&self, item: &ServerItemId) -> String {
        if self.legacy_routes() {
            format!(
                "{}/FavoriteItems/{}",
                self.user_path(),
                segment(item.as_str())
            )
        } else {
            format!("/UserFavoriteItems/{}", segment(item.as_str()))
        }
    }

    fn user_item_path(&self, item: &ServerItemId, route: &str) -> String {
        let id = segment(item.as_str());

        if self.legacy_routes() {
            format!("{}/Items/{id}/{route}", self.user_path())
        } else {
            format!("/UserItems/{id}/{route}")
        }
    }

    pub async fn close_live_stream(&self, id: &str) -> ServerResult<()> {
        self.connection
            .request(MediaRequest::write("POST", "/LiveStreams/Close").param("liveStreamId", id))
            .await?;

        Ok(())
    }

    fn session(&self, update: &PlaybackUpdate) -> Option<String> {
        update.play_session.clone().or_else(|| {
            self.profile
                .supports(ServerFeature::RequiredPlaySessionId)
                .then(|| format!("akaru-replay-{}", update.item))
        })
    }
}

#[async_trait]
impl PlaybackReport for MediaBrowserClient {
    async fn report(&self, update: &PlaybackUpdate) -> ServerResult<()> {
        let stopped = update.state == PlaybackState::Stopped;
        let path = match update.state {
            PlaybackState::Started => "/Sessions/Playing",
            PlaybackState::Playing | PlaybackState::Paused => "/Sessions/Playing/Progress",
            PlaybackState::Stopped => "/Sessions/Playing/Stopped",
        };
        let mut body = json!({
            "ItemId": update.item.as_str(),
            "PositionTicks": duration_ticks(update.position)
        });

        if stopped {
            body["Failed"] = json!(false);
        } else {
            let method = match update.method {
                PlayMethod::DirectPlay => "DirectPlay",
                PlayMethod::DirectStream => "DirectStream",
                PlayMethod::Transcode => "Transcode",
            };

            body["CanSeek"] = json!(true);
            body["IsPaused"] = json!(update.state == PlaybackState::Paused);
            body["IsMuted"] = json!(false);
            body["PlayMethod"] = json!(method);
            body["RepeatMode"] = json!("RepeatNone");
            body["PlaybackOrder"] = json!("Default");
        }

        if let Some(session) = self.session(update) {
            body["PlaySessionId"] = json!(session);
        }
        if let Some(version) = &update.version {
            body["MediaSourceId"] = json!(version.as_str());
        }
        if let Some(audio) = update.audio_stream {
            body["AudioStreamIndex"] = json!(audio);
        }
        if let Some(subtitle) = update.subtitle_stream {
            body["SubtitleStreamIndex"] = json!(subtitle);
        }
        if let Some(live) = &update.live_stream {
            body["LiveStreamId"] = json!(live);
        }

        let mode = if stopped {
            RequestMode::Write
        } else {
            RequestMode::Report
        };
        let report = self
            .connection
            .request(MediaRequest::write("POST", path).mode(mode).body(body))
            .await;
        let close = if stopped && let Some(live) = &update.live_stream {
            self.close_live_stream(live).await
        } else {
            Ok(())
        };

        report.and(close)
    }
}

#[async_trait]
impl WatchState for MediaBrowserClient {
    async fn set_watched(&self, item: &ServerItemId, watched: bool) -> ServerResult<()> {
        let method = if watched { "POST" } else { "DELETE" };
        let request =
            MediaRequest::write(method, self.played_path(item)).param("userId", &self.user);
        let response = self.connection.request(request).await?;

        if watched
            && let Ok(body) = decode_json(&response, "watch state")
            && number(&body["PlaybackPositionTicks"]).is_some_and(|ticks| ticks > 0)
        {
            let request = MediaRequest::write("POST", self.user_item_path(item, "UserData"))
                .param("userId", &self.user)
                .body(json!({ "PlaybackPositionTicks": 0 }));

            self.connection.request(request).await?;
        }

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

        let method = if rating.is_some() { "POST" } else { "DELETE" };
        let mut request = MediaRequest::write(method, self.user_item_path(item, "Rating"))
            .param("userId", &self.user);

        if let Some(rating) = rating {
            request = request.param("Likes", rating >= 6);
        }

        self.connection.request(request).await?;

        Ok(())
    }

    async fn set_favorite(&self, item: &ServerItemId, favorite: bool) -> ServerResult<()> {
        let method = if favorite { "POST" } else { "DELETE" };
        let request =
            MediaRequest::write(method, self.favorite_path(item)).param("userId", &self.user);

        self.connection.request(request).await?;

        Ok(())
    }

    async fn remove_from_continue_watching(&self, item: &ServerItemId) -> ServerResult<()> {
        if !self.profile.supports(ServerFeature::HideFromResume) {
            return Err(ServerError::Unsupported {
                feature: "hiding items from Continue Watching",
            });
        }

        let request = MediaRequest::write("POST", self.user_item_path(item, "HideFromResume"))
            .param("Hide", true);

        self.connection.request(request).await?;

        Ok(())
    }
}
