mod auth;
mod browse;
mod discover;
pub use discover::{DiscoverHub, DiscoverTitle};
mod events;
mod history;
mod images;
mod live_tv;
mod lookup;
mod metadata;
mod music;
mod playback;
mod previews;
mod report;
mod subtitles;
mod transcode;

use std::sync::Arc;

use akaru_servers::{
    Browse, ClientIdentity, DownloadResolve, Dvr, Endpoint, ExternalIds, FetchResponse, Health,
    Hubs, IdentityProtocol, LibraryEvents, LiveTv, MetadataEdit, Music, PlaybackInit,
    PlaybackReport, Search, SeekPreviews, ServerConnection, ServerError, ServerHttp,
    ServerIdentity, ServerProfile, ServerResult, Source, Token, VerifiedEndpoint, WatchState,
    scalar,
};
use akaru_types::{ServerBackend, ServerId};
use async_trait::async_trait;
pub use auth::{
    PlexAuth, PlexEndpoint, PlexPin, PlexPinStatus, PlexResource, connection_candidates,
};
use serde_json::Value;
use url::Url;

const IDENTITY: IdentityProtocol = IdentityProtocol {
    path: "/identity",
    decode: decode_identity,
    prefer_https_failover: false,
};

pub struct PlexClient {
    connection: Arc<ServerConnection>,
    profile: ServerProfile,
}

impl PlexClient {
    pub async fn connect(
        http: ServerHttp,
        identity: ClientIdentity,
        server: ServerId,
        endpoints: Vec<Endpoint>,
        token: Token,
    ) -> ServerResult<Self> {
        let mut last_error = ServerError::NoEndpoint;

        for endpoint in &endpoints {
            match http
                .verify(endpoint, IDENTITY.path, IDENTITY.decode, |found| {
                    found.id == server
                })
                .await
            {
                Ok((active, found)) => {
                    return Ok(Self::new(http, identity, active, endpoints, found, &token));
                }
                Err(error) => last_error = error,
            }
        }

        Err(last_error)
    }

    fn new(
        http: ServerHttp,
        client: ClientIdentity,
        active: VerifiedEndpoint,
        endpoints: Vec<Endpoint>,
        identity: ServerIdentity,
        token: &Token,
    ) -> Self {
        let profile = ServerProfile::new(ServerBackend::Plex, identity.version.clone());

        Self {
            connection: Arc::new(ServerConnection::new(
                http,
                active,
                endpoints,
                identity,
                IDENTITY,
                headers(&client, Some(token)),
            )),
            profile,
        }
    }

    pub fn endpoint(&self) -> Url {
        self.connection.endpoint()
    }

    pub fn candidates(&self) -> Vec<Endpoint> {
        self.connection.candidates()
    }

    pub fn stream_headers(&self, url: &Url) -> ServerResult<Vec<(String, String)>> {
        self.connection.stream_headers(url)
    }
}

#[async_trait]
impl Source for PlexClient {
    async fn check_health(&self) -> Option<Health> {
        Some(self.connection.check_health("/").await)
    }
    fn profile(&self) -> &ServerProfile {
        &self.profile
    }
    fn endpoint(&self) -> Option<Url> {
        Some(self.endpoint())
    }
    fn stream_headers(&self, url: &Url) -> ServerResult<Vec<(String, String)>> {
        self.connection.stream_headers(url)
    }
    fn playback_headers(
        &self,
        url: &Url,
        play_session: Option<&str>,
    ) -> ServerResult<Vec<(String, String)>> {
        let mut headers = self.connection.stream_headers(url)?;

        if let Some(id) = play_session {
            headers.push(("X-Plex-Session-Identifier".to_owned(), id.to_owned()));
        }

        Ok(headers)
    }
    fn artwork_url(&self, path: &str) -> ServerResult<Url> {
        self.connection.resource_url(path)
    }
    async fn fetch_artwork(
        &self,
        path: &str,
        width: u32,
        height: u32,
        cover: bool,
    ) -> ServerResult<FetchResponse> {
        self.fetch_thumbnail(path, Some(width), Some(height), cover)
            .await
    }
    fn playback_history(&self) -> Option<&dyn akaru_servers::PlaybackHistory> {
        Some(self)
    }
    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn search(&self) -> Option<&dyn Search> {
        Some(self)
    }
    fn hubs(&self) -> Option<&dyn Hubs> {
        Some(self)
    }
    fn watch_state(&self) -> Option<&dyn WatchState> {
        Some(self)
    }
    fn playback_init(&self) -> Option<&dyn PlaybackInit> {
        Some(self)
    }
    fn playback_report(&self) -> Option<&dyn PlaybackReport> {
        Some(self)
    }
    fn download_resolve(&self) -> Option<&dyn DownloadResolve> {
        Some(self)
    }
    fn external_ids(&self) -> Option<&dyn ExternalIds> {
        Some(self)
    }
    fn live_tv(&self) -> Option<&dyn LiveTv> {
        Some(self)
    }
    fn dvr(&self) -> Option<&dyn Dvr> {
        Some(self)
    }
    fn seek_previews(&self) -> Option<&dyn SeekPreviews> {
        Some(self)
    }
    fn music(&self) -> Option<&dyn Music> {
        Some(self)
    }
    fn library_events(&self) -> Option<&dyn LibraryEvents> {
        Some(self)
    }
    fn metadata_edit(&self) -> Option<&dyn MetadataEdit> {
        Some(self)
    }
}

fn headers(client: &ClientIdentity, token: Option<&Token>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("X-Plex-Product".to_owned(), "Akaru".to_owned()),
        (
            "X-Plex-Version".to_owned(),
            env!("CARGO_PKG_VERSION").to_owned(),
        ),
        (
            "X-Plex-Client-Identifier".to_owned(),
            client.installation_id(),
        ),
    ];

    if let Some(token) = token {
        headers.push(("X-Plex-Token".to_owned(), token.reveal().to_owned()));
    }

    headers
}

fn decode_identity(value: &Value) -> ServerResult<ServerIdentity> {
    let container = container(value);
    let id = scalar(&container["machineIdentifier"]).ok_or(ServerError::MissingIdentity)?;

    Ok(ServerIdentity {
        id: ServerId::new(id),
        name: scalar(&container["friendlyName"]),
        version: scalar(&container["version"]),
        backend: Some(ServerBackend::Plex),
    })
}

fn container(value: &Value) -> &Value {
    &value["MediaContainer"]
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
