mod auth;
mod books;
mod browse;
mod dialect;
mod discovery;
mod events;
mod history;
mod hubs;
mod images;
mod live_tv;
mod lookup;
mod music;
mod playback;
mod previews;
mod report;
mod subtitles;
mod transcode;

use std::sync::Arc;

use akaru_servers::{
    Books, Browse, ClientIdentity, DownloadResolve, Dvr, Endpoint, ExternalIds, FetchResponse,
    Health, Hubs, IdentityProtocol, LibraryEvents, LiveTv, Music, PlaybackInit, PlaybackReport,
    Search, SeekPreviews, ServerConnection, ServerError, ServerFeature, ServerHttp, ServerIdentity,
    ServerProfile, ServerResult, Source, Token, WatchState, scalar,
};
use akaru_types::ServerId;
use async_trait::async_trait;
pub use auth::{Credentials, MediaBrowserAuth, QuickConnect, QuickConnectStatus};
pub use dialect::Dialect;
pub use discovery::{
    DiscoveredServer, LanAnnouncement, discover, discover_inputs, discover_lan, expand_endpoints,
    probe,
};
use serde_json::Value;
use url::Url;

const IDENTITY: IdentityProtocol = IdentityProtocol {
    path: "/System/Info/Public",
    decode: decode_identity,
    prefer_https_failover: true,
};

pub struct MediaBrowserClient {
    connection: Arc<ServerConnection>,
    dialect: Dialect,
    profile: ServerProfile,
    client: ClientIdentity,
    user: String,
    token: Token,
}

impl MediaBrowserClient {
    pub async fn connect(
        http: ServerHttp,
        client: ClientIdentity,
        dialect: Dialect,
        server: ServerId,
        user: impl Into<String>,
        endpoints: Vec<Endpoint>,
        token: Token,
    ) -> ServerResult<Self> {
        let discovery = discover(&http, dialect, &endpoints, Some(&server)).await?;
        let credentials = Credentials {
            user_id: user.into(),
            token,
            is_administrator: false,
        };

        Self::from_discovery(http, client, discovery, credentials)
    }

    pub fn from_discovery(
        http: ServerHttp,
        client: ClientIdentity,
        discovery: DiscoveredServer,
        credentials: Credentials,
    ) -> ServerResult<Self> {
        if credentials.user_id.trim().is_empty() {
            return Err(ServerError::InvalidInput { field: "user ID" });
        }

        let DiscoveredServer {
            active,
            identity,
            endpoints,
            dialect,
        } = discovery;
        let mut identity = identity;

        identity.backend = Some(dialect.backend());

        let profile = dialect.profile(identity.version.clone());
        let headers = headers(&client, Some(&credentials.token));

        Ok(Self {
            connection: Arc::new(ServerConnection::new(
                http, active, endpoints, identity, IDENTITY, headers,
            )),
            dialect,
            profile,
            client,
            user: credentials.user_id,
            token: credentials.token,
        })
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

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    fn legacy_routes(&self) -> bool {
        self.profile.supports(ServerFeature::ScopedUserRoutes)
    }
}

#[async_trait]
impl Source for MediaBrowserClient {
    async fn check_health(&self) -> Option<Health> {
        let route = if self.legacy_routes() {
            self.user_path()
        } else {
            "/Users/Me".to_owned()
        };

        Some(self.connection.check_health(&route).await)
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
    fn artwork_url(&self, path: &str) -> ServerResult<Url> {
        self.connection.resource_url(path)
    }
    async fn fetch_artwork(
        &self,
        path: &str,
        width: u32,
        height: u32,
        _cover: bool,
    ) -> ServerResult<FetchResponse> {
        let url = self.thumbnail_url(path, Some(width), Some(height))?;

        self.connection.fetch_resource(&url).await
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
    fn books(&self) -> Option<&dyn Books> {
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
}

fn headers(client: &ClientIdentity, token: Option<&Token>) -> Vec<(String, String)> {
    let identity = format!(
        "MediaBrowser Client=\"Akaru\", Device=\"Akaru\", DeviceId=\"{}\", Version=\"{}\"",
        client.installation_id(),
        env!("CARGO_PKG_VERSION")
    );
    let mut headers = vec![("Authorization".to_owned(), identity)];

    if let Some(token) = token {
        headers.push(("X-Emby-Token".to_owned(), token.reveal().to_owned()));
    }

    headers
}

fn decode_identity(value: &Value) -> ServerResult<ServerIdentity> {
    let id = scalar(&value["Id"]).ok_or(ServerError::MissingIdentity)?;

    Ok(ServerIdentity {
        id: ServerId::new(id),
        name: scalar(&value["ServerName"]),
        version: scalar(&value["Version"]),
        backend: Dialect::detect(value).map(Dialect::backend),
    })
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn duration_ticks(value: std::time::Duration) -> u64 {
    u64::try_from(value.as_nanos() / 100).unwrap_or(u64::MAX)
}

fn ticks_duration(ticks: u64) -> std::time::Duration {
    std::time::Duration::from_secs(ticks / 10_000_000)
        + std::time::Duration::from_nanos((ticks % 10_000_000) * 100)
}
