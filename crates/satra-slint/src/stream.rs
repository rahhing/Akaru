use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Path as RequestPath, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use parking_lot::Mutex;
use reqwest::{Client, Url, redirect::Policy};
use satra_app::{MediaError, PlaybackSession};
use tokio::{net::TcpListener, sync::oneshot};
use uuid::Uuid;

const REDIRECTS: usize = 5;
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_RESOURCES: usize = 65_536;
const MEDIA_TIMEOUT: Duration = Duration::from_secs(20);

pub struct StreamRelay {
    relay: Arc<Relay>,
    _close: oneshot::Sender<()>,
}

struct Relay {
    origin: SocketAddr,
    playback: Arc<PlaybackSession>,
    client: Client,
    resources: Mutex<Resources>,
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
            Self::Scope(_) => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_GATEWAY,
        };

        status.into_response()
    }
}

impl StreamRelay {
    pub async fn start(playback: Arc<PlaybackSession>) -> Result<Self, StreamError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(StreamError::Listen)?;
        let origin = listener.local_addr().map_err(StreamError::Listen)?;
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .connect_timeout(MEDIA_TIMEOUT)
            .read_timeout(MEDIA_TIMEOUT)
            .build()
            .map_err(StreamError::Client)?;

        let relay = Arc::new(Relay {
            origin,
            playback,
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

    pub fn resource(&self, url: &str) -> Result<String, StreamError> {
        self.relay
            .resource(Url::parse(url).map_err(StreamError::Url)?)
    }
}

impl Relay {
    fn resource(&self, mut target: Url) -> Result<String, StreamError> {
        self.playback
            .stream_headers(&target)
            .map_err(StreamError::Scope)?;
        strip_credentials(&mut target);

        let mut resources = self.resources.lock();

        if let Some(path) = resources.paths.get(&target) {
            return Ok(format!("http://{}/{}", self.origin, path));
        }
        if resources.paths.len() >= MAX_RESOURCES {
            return Err(StreamError::ResourceLimit);
        }

        let mut path = Uuid::new_v4().simple().to_string();

        if let Some(extension) = Path::new(target.path())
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

    async fn fetch(
        &self,
        mut url: Url,
        method: Method,
        headers: &HeaderMap,
    ) -> Result<reqwest::Response, StreamError> {
        for _ in 0..=REDIRECTS {
            let authorized = self
                .playback
                .stream_headers(&url)
                .map_err(StreamError::Scope)?;

            strip_credentials(&mut url);

            let mut request = self
                .client
                .request(method.clone(), url.clone())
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

            let response = request.send().await.map_err(StreamError::Fetch)?;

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
        self.resource(base.join(uri).map_err(StreamError::Url)?)
    }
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
    let mut upstream = relay.fetch(target, method.clone(), &headers).await?;

    let status = upstream.status();

    if !status.is_success() && status != StatusCode::RANGE_NOT_SATISFIABLE {
        return Ok(status.into_response());
    }

    let is_manifest = upstream.url().path().ends_with(".m3u8")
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
        let rewritten = relay.manifest(upstream.url(), manifest)?;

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
        Body::from_stream(upstream.bytes_stream())
    };

    let mut response = Response::new(body);

    *response.status_mut() = status;
    *response.headers_mut() = forwarded;

    Ok(response)
}
