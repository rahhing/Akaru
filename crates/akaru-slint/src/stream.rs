use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::Arc,
    time::Duration,
};

use akaru_app::{MediaError, PlaybackSession, RequestHeader, live_tv::LiveStreamAccess};
use akaru_net::{
    FetchError, PROBE_CONNECTIONS, address_of, akaru_user_agent, place_of, public_media_client,
    validate_public_url,
};
use axum::{
    Router,
    body::Body,
    extract::{Path as RequestPath, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::{Client, Url, redirect::Policy};
use tokio::{net::TcpListener, sync::oneshot};
use uuid::Uuid;

const REDIRECTS: usize = 5;
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_RESOURCES: usize = 65_536;
const MEDIA_TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_AFTER: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_millis(750),
    Duration::from_secs(2),
];

pub struct StreamRelay {
    relay: Arc<Relay>,
    _close: oneshot::Sender<()>,
}

#[derive(Clone)]
pub struct RelayAddresses(Arc<Relay>);

impl RelayAddresses {
    pub fn resource(&self, url: &str) -> Result<String, StreamError> {
        self.0
            .resource(Url::parse(url).map_err(StreamError::Url)?, false)
    }
}

struct Relay {
    origin: SocketAddr,
    source: RelaySource,
    client: Client,
    resources: Mutex<Resources>,
}

enum RelaySource {
    Trailer(akaru_app::Trailer),
    Server(Arc<PlaybackSession>),
    Live(LiveStreamAccess),
    Public {
        origin: url::Origin,
        headers: Vec<(String, String)>,
    },
}

#[derive(Default)]
struct Resources {
    paths: HashMap<Url, String>,
    targets: HashMap<String, Url>,
}

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("the local playback connection could not open")]
    Listen(#[source] std::io::Error),
    #[error("the streaming client could not start")]
    Client(#[source] reqwest::Error),
    #[error("the public streaming connection is unavailable")]
    Public(#[source] FetchError),
    #[error("the media request contains embedded credentials")]
    Credentials,
    #[error("the server returned an invalid media URL")]
    Url(#[source] url::ParseError),
    #[error("the media request is outside the verified server")]
    Scope(#[source] MediaError),
    #[error("the server returned an invalid media header")]
    HeaderName(#[source] axum::http::header::InvalidHeaderName),
    #[error("the server returned an invalid media header value")]
    HeaderValue(#[source] axum::http::header::InvalidHeaderValue),
    #[error("the media resource is unavailable")]
    Missing,
    #[error("the media request failed")]
    Fetch(#[source] reqwest::Error),
    #[error("the server returned an invalid media redirect")]
    Redirect,
    #[error("the server returned too many media redirects")]
    RedirectLimit,
    #[error("the media playlist is too large")]
    ManifestLimit,
    #[error("the media playlist is invalid")]
    Manifest,
    #[error("the media session contains too many resources")]
    ResourceLimit,
}

impl IntoResponse for StreamError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Missing => StatusCode::NOT_FOUND,
            Self::Scope(_) | Self::Public(_) | Self::Credentials => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_GATEWAY,
        };

        status.into_response()
    }
}

impl StreamRelay {
    pub async fn trailer(clip: akaru_app::Trailer) -> Result<Self, StreamError> {
        Self::listen(RelaySource::Trailer(clip), server_client()?).await
    }

    pub async fn start(playback: Arc<PlaybackSession>) -> Result<Self, StreamError> {
        Self::listen(RelaySource::Server(playback), server_client()?).await
    }

    pub async fn live(access: LiveStreamAccess) -> Result<Self, StreamError> {
        Self::listen(RelaySource::Live(access), server_client()?).await
    }

    pub async fn public(url: &Url, headers: Vec<(String, String)>) -> Result<Self, StreamError> {
        let client = public_media_client(MEDIA_TIMEOUT).map_err(StreamError::Public)?;
        let source = RelaySource::Public {
            origin: url.origin(),
            headers,
        };

        Self::listen(source, client).await
    }

    async fn listen(source: RelaySource, client: Client) -> Result<Self, StreamError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(StreamError::Listen)?;
        let origin = listener.local_addr().map_err(StreamError::Listen)?;
        let relay = Arc::new(Relay {
            origin,
            source,
            client,
            resources: Mutex::default(),
        });
        let router = Router::new()
            .route("/{resource}", get(stream))
            .with_state(relay.clone());
        let (close, closing) = oneshot::channel();

        tokio::spawn(async move {
            let _result = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = closing.await;
                })
                .await;
        });

        Ok(Self {
            relay,
            _close: close,
        })
    }

    pub fn addresses(&self) -> RelayAddresses {
        RelayAddresses(Arc::clone(&self.relay))
    }

    pub fn resource(&self, url: &str) -> Result<String, StreamError> {
        self.addresses().resource(url)
    }

    pub fn playlist(&self, url: &Url) -> Result<String, StreamError> {
        self.relay.resource(url.clone(), true)
    }
}

impl Relay {
    fn resource(&self, mut target: Url, playlist: bool) -> Result<String, StreamError> {
        self.headers_for(&target)?;
        self.clean_url(&mut target);

        let mut resources = self.resources.lock();

        if let Some(path) = resources.paths.get(&target) {
            return Ok(format!("http://{}/{}", self.origin, path));
        }
        if resources.paths.len() >= MAX_RESOURCES {
            return Err(StreamError::ResourceLimit);
        }

        let mut path = Uuid::new_v4().simple().to_string();

        if playlist {
            path.push_str(".m3u8");
        } else if let Some(extension) = Path::new(target.path())
            .extension()
            .and_then(|ext| ext.to_str())
            && extension.len() <= 8
            && extension.chars().all(|c| c.is_ascii_alphanumeric())
        {
            path.push('.');
            path.push_str(extension);
        }

        let url = format!("http://{}/{}", self.origin, path);

        resources.paths.insert(target.clone(), path.clone());
        resources.targets.insert(path, target);

        Ok(url)
    }

    fn headers_for(&self, url: &Url) -> Result<Vec<RequestHeader>, StreamError> {
        match &self.source {
            RelaySource::Server(playback) => {
                playback.stream_headers(url).map_err(StreamError::Scope)
            }
            RelaySource::Live(access) => access.headers(url).map_err(StreamError::Scope),
            RelaySource::Trailer(clip) => clip.headers(url).map_err(StreamError::Scope),
            RelaySource::Public { origin, headers } => {
                if !url.username().is_empty() || url.password().is_some() {
                    return Err(StreamError::Credentials);
                }

                validate_public_url(url).map_err(StreamError::Public)?;

                let same_origin = *origin == url.origin();
                let fields = headers
                    .iter()
                    .filter(|(name, _)| {
                        !name.eq_ignore_ascii_case("user-agent")
                            && (same_origin
                                || name.eq_ignore_ascii_case("referer")
                                || name.eq_ignore_ascii_case("origin"))
                    })
                    .map(|(name, value)| RequestHeader {
                        name: name.clone(),
                        value: value.clone(),
                    })
                    .chain(std::iter::once(RequestHeader {
                        name: "User-Agent".to_owned(),
                        value: akaru_user_agent(),
                    }))
                    .collect();

                Ok(fields)
            }
        }
    }

    fn clean_url(&self, url: &mut Url) {
        if matches!(
            self.source,
            RelaySource::Server(_) | RelaySource::Live(_) | RelaySource::Trailer(_)
        ) {
            strip_credentials(url);
        } else {
            url.set_fragment(None);
        }
    }

    async fn fetch(
        &self,
        url: Url,
        method: Method,
        headers: &HeaderMap,
    ) -> Result<reqwest::Response, StreamError> {
        patiently(|| self.fetch_once(url.clone(), method.clone(), headers)).await
    }

    async fn fetch_once(
        &self,
        mut url: Url,
        method: Method,
        headers: &HeaderMap,
    ) -> Result<reqwest::Response, StreamError> {
        for _ in 0..=REDIRECTS {
            let authorized = self.headers_for(&url)?;

            self.clean_url(&mut url);

            let mut request = self
                .client
                .request(method.clone(), place_of(url.clone()))
                .header(header::ACCEPT_ENCODING, "identity");

            for field in [header::RANGE, header::IF_RANGE] {
                if let Some(value) = headers.get(&field) {
                    request = request.header(field, value);
                }
            }

            for field in authorized {
                let name = HeaderName::from_bytes(field.name.as_bytes())
                    .map_err(StreamError::HeaderName)?;
                let mut value =
                    HeaderValue::from_str(&field.value).map_err(StreamError::HeaderValue)?;

                value.set_sensitive(true);
                request = request.header(name, value);
            }

            let response = request
                .send()
                .await
                .map_err(|error| StreamError::Fetch(error.without_url()))?;

            if !response.status().is_redirection() {
                return Ok(response);
            }

            let next = response
                .headers()
                .get(header::LOCATION)
                .and_then(|loc| loc.to_str().ok())
                .ok_or(StreamError::Redirect)?;

            url = url.join(next).map_err(StreamError::Url)?;
        }

        Err(StreamError::RedirectLimit)
    }

    fn manifest(&self, base: &Url, manifest: &str) -> Result<String, StreamError> {
        if !manifest
            .trim_start_matches('\u{feff}')
            .starts_with("#EXTM3U")
        {
            return Err(StreamError::Manifest);
        }

        let mut rewritten = String::new();

        for line in manifest.lines() {
            let line = line.trim();

            if line.is_empty() || line.starts_with('#') {
                let mut rest = line;

                while let Some((before, after)) = rest.split_once("URI=\"") {
                    let (uri, tail) = after.split_once('"').ok_or(StreamError::Manifest)?;

                    rewritten.push_str(before);
                    rewritten.push_str("URI=\"");
                    rewritten.push_str(&self.manifest_uri(base, uri)?);
                    rewritten.push('"');
                    rest = tail;
                }

                rewritten.push_str(rest);
            } else {
                rewritten.push_str(&self.manifest_uri(base, line)?);
            }

            rewritten.push('\n');
        }

        Ok(rewritten)
    }

    fn manifest_uri(&self, base: &Url, uri: &str) -> Result<String, StreamError> {
        self.resource(base.join(uri).map_err(StreamError::Url)?, false)
    }
}

fn may_pass(answer: &Result<reqwest::Response, StreamError>) -> bool {
    match answer {
        Ok(response) => matches!(response.status().as_u16(), 429 | 500 | 502 | 503 | 504),
        Err(StreamError::Fetch(error)) => !error.is_timeout() && !error.is_builder(),
        Err(_) => false,
    }
}

async fn patiently<Answer>(ask: impl Fn() -> Answer) -> Result<reqwest::Response, StreamError>
where
    Answer: Future<Output = Result<reqwest::Response, StreamError>>,
{
    for wait in RETRY_AFTER {
        let answer = ask().await;

        if !may_pass(&answer) {
            return answer;
        }

        tokio::time::sleep(wait).await;
    }

    ask().await
}

fn server_client() -> Result<Client, StreamError> {
    Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .connect_timeout(MEDIA_TIMEOUT)
        .read_timeout(MEDIA_TIMEOUT)
        .tcp_keepalive(PROBE_CONNECTIONS)
        .build()
        .map_err(StreamError::Client)
}

fn strip_credentials(url: &mut Url) {
    if url.query().is_some() {
        let pairs = url
            .query_pairs()
            .filter(|(name, _)| {
                !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "x-plex-token"
                        | "x-emby-token"
                        | "api_key"
                        | "apikey"
                        | "token"
                        | "access_token"
                )
            })
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();

        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
    }

    url.set_fragment(None);
}

async fn stream(
    State(relay): State<Arc<Relay>>,
    RequestPath(resource): RequestPath<String>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, StreamError> {
    let target = relay
        .resources
        .lock()
        .targets
        .get(&resource)
        .cloned()
        .ok_or(StreamError::Missing)?;
    let playlist = resource.ends_with(".m3u8");
    let headers = if playlist { HeaderMap::new() } else { headers };

    let mut upstream = relay.fetch(target, method.clone(), &headers).await?;

    let status = upstream.status();

    if !status.is_success() && status != StatusCode::RANGE_NOT_SATISFIABLE {
        return Ok(status.into_response());
    }

    let is_manifest = playlist
        || upstream.url().path().ends_with(".m3u8")
        || upstream
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_some_and(|kind| kind.to_ascii_lowercase().contains("mpegurl"));
    let mut forwarded = HeaderMap::new();

    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::ETAG,
        header::LAST_MODIFIED,
    ] {
        if let Some(value) = upstream.headers().get(&name) {
            forwarded.insert(name, value.clone());
        }
    }

    let body = if method == Method::HEAD {
        Body::empty()
    } else if is_manifest {
        let mut bytes = Vec::new();

        while let Some(chunk) = upstream.chunk().await.map_err(StreamError::Fetch)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
                return Err(StreamError::ManifestLimit);
            }

            bytes.extend_from_slice(&chunk);
        }

        let manifest = std::str::from_utf8(&bytes).map_err(|_| StreamError::Manifest)?;
        let rewritten = relay.manifest(&address_of(upstream.url().clone()), manifest)?;

        forwarded.remove(header::CONTENT_LENGTH);
        forwarded.remove(header::CONTENT_RANGE);
        forwarded.remove(header::ACCEPT_RANGES);
        forwarded.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/vnd.apple.mpegurl"),
        );

        Body::from(rewritten)
    } else if status == StatusCode::RANGE_NOT_SATISFIABLE {
        forwarded.remove(header::CONTENT_LENGTH);

        Body::empty()
    } else {
        Body::from_stream(
            upstream
                .bytes_stream()
                .map(|chunk| chunk.map_err(|error| error.without_url())),
        )
    };

    let mut response = Response::new(body);

    *response.status_mut() = if is_manifest && method != Method::HEAD && status.is_success() {
        StatusCode::OK
    } else {
        status
    };
    *response.headers_mut() = forwarded;

    Ok(response)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn answer(status: StatusCode) -> Result<reqwest::Response, StreamError> {
        let mut response = axum::http::Response::new(String::new());

        *response.status_mut() = status;

        Ok(response.into())
    }

    async fn asked(statuses: &[StatusCode]) -> (usize, StatusCode) {
        let asked = Cell::new(0);

        let response = patiently(|| {
            let status = statuses[asked.get().min(statuses.len() - 1)];

            asked.set(asked.get() + 1);
            std::future::ready(answer(status))
        })
        .await
        .unwrap();

        (asked.get(), response.status())
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_is_briefly_busy_is_asked_again() {
        let recovered = asked(&[StatusCode::SERVICE_UNAVAILABLE, StatusCode::PARTIAL_CONTENT]);
        let refused = asked(&[StatusCode::FORBIDDEN]);
        let down = asked(&[StatusCode::BAD_GATEWAY]);

        assert_eq!(recovered.await, (2, StatusCode::PARTIAL_CONTENT));
        assert_eq!(refused.await, (1, StatusCode::FORBIDDEN));
        assert_eq!(down.await, (4, StatusCode::BAD_GATEWAY));
    }
}
