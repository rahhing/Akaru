use std::{
    fmt,
    hash::{DefaultHasher, Hash, Hasher},
    num::NonZeroU32,
    sync::Arc,
    time::Duration,
};

use akaru_net::{
    ClientProfile, FetchError, FetchRequest, FetchResponse,
    server::{
        Endpoint, EndpointError, RateLimit, RetryPolicy, ServerWire, VerifiedEndpoint,
        can_failover, validate_http_url, validate_public_redirect, with_deadline,
    },
    websocket::{ServerSocket, open},
};
use akaru_types::{ServerBackend, ServerId};
use parking_lot::{Mutex, RwLock};
use serde_json::Value;
use tokio::{
    sync::{Mutex as AsyncMutex, broadcast},
    time::{Instant, sleep},
};
use url::Url;
use uuid::Uuid;

use crate::{Health, LibraryChange, ServerError, ServerResult, cache::Cache};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientIdentity(Uuid);

impl ClientIdentity {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn parse(value: &str) -> ServerResult<Self> {
        let id = Uuid::parse_str(value).map_err(|_| ServerError::InvalidInput {
            field: "installation identifier",
        })?;

        if id.get_version_num() != 4 {
            return Err(ServerError::InvalidInput {
                field: "installation identifier",
            });
        }

        Ok(Self(id))
    }

    pub fn installation_id(&self) -> String {
        self.0.to_string()
    }
}

#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Token([redacted])")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RequestMode {
    Read,
    LiveRead,
    HubRead,
    Health,
    Write,
    Report,
}

impl RequestMode {
    fn status_for_failover(self, method: &str, error: &ServerError) -> bool {
        self != Self::HubRead
            && matches!(self, Self::Read | Self::LiveRead)
            && (match error {
                ServerError::Status { code } => can_failover(method, Some(*code)),
                error if error.is_transient_transport() => can_failover(method, None),
                _ => false,
            })
    }
}

#[derive(Clone)]
pub struct MediaRequest {
    pub method: &'static str,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub body: Option<Value>,
    pub headers: Vec<(String, String)>,
    pub mode: RequestMode,
}

impl MediaRequest {
    pub fn get(path: impl Into<String>) -> Self {
        Self {
            method: "GET",
            path: path.into(),
            query: Vec::new(),
            body: None,
            headers: Vec::new(),
            mode: RequestMode::Read,
        }
    }

    pub fn write(method: &'static str, path: impl Into<String>) -> Self {
        Self {
            method,
            mode: RequestMode::Write,
            ..Self::get(path)
        }
    }

    pub fn mode(mut self, mode: RequestMode) -> Self {
        self.mode = mode;

        self
    }

    pub fn param(mut self, key: impl Into<String>, value: impl ToString) -> Self {
        self.query.push((key.into(), value.to_string()));

        self
    }

    pub fn header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((key.into(), value.into()));

        self
    }

    pub fn body(mut self, body: Value) -> Self {
        self.body = Some(body);

        self
    }

    pub fn url(&self, base: &Url) -> ServerResult<Url> {
        join_endpoint(base, &self.path, &self.query)
    }

    fn cache_key(&self, target: &Url) -> Option<String> {
        if !matches!(self.mode, RequestMode::Read | RequestMode::LiveRead)
            || self.method != "GET"
            || self.body.is_some()
        {
            return None;
        }

        // Credentials are scoped to this connection. Never put additional
        // per-request credentials or range/conditional headers in the cache.
        let accept = match self.headers.as_slice() {
            [] => "application/json",
            [(name, value)] if name.eq_ignore_ascii_case("accept") => value.as_str(),
            _ => return None,
        };
        // Use the logical path, not the active endpoint's proxy prefix:
        // failover may switch between different paths for the same server.
        Some(format!(
            "{}:{accept}{}:{}?{}",
            accept.len(),
            self.path.len(),
            self.path,
            target.query().unwrap_or_default(),
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerIdentity {
    pub id: ServerId,
    pub name: Option<String>,
    pub version: Option<String>,
    pub backend: Option<ServerBackend>,
}

#[derive(Clone)]
pub struct ServerHttp {
    wire: ServerWire,
    policy: RetryPolicy,
    limit: Arc<RateLimit>,
    tls_root: Option<Arc<[u8]>>,
    is_allowed: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl ServerHttp {
    pub fn new() -> ServerResult<Self> {
        Self::with_policy(RetryPolicy::default(), NonZeroU32::new(32).unwrap())
    }

    pub fn with_policy(policy: RetryPolicy, requests_per_second: NonZeroU32) -> ServerResult<Self> {
        let wire =
            ServerWire::new(server_client_profile()).map_err(|_| ServerError::ClientBuild)?;

        Ok(Self::with_wire(wire, policy, requests_per_second))
    }

    pub fn with_tls_root(der: &[u8]) -> ServerResult<Self> {
        let wire = ServerWire::with_tls_root(server_client_profile(), der)
            .map_err(|_| ServerError::InvalidCertificate)?;

        let mut http = Self::with_wire(wire, RetryPolicy::default(), NonZeroU32::new(32).unwrap());

        http.tls_root = Some(Arc::from(der));

        Ok(http)
    }

    fn with_wire(wire: ServerWire, policy: RetryPolicy, requests_per_second: NonZeroU32) -> Self {
        Self {
            wire,
            policy,
            limit: Arc::new(RateLimit::per_second(requests_per_second)),
            tls_root: None,
            is_allowed: Arc::new(|| true),
        }
    }

    pub fn while_allowed(mut self, is_allowed: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.is_allowed = Arc::new(is_allowed);
        self
    }

    async fn exchange(
        &self,
        request: &MediaRequest,
        url: &Url,
        mut headers: Vec<(String, String)>,
    ) -> ServerResult<FetchResponse> {
        if !request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            headers.push(("Accept".to_owned(), "application/json".to_owned()));
        }
        headers.extend(request.headers.iter().cloned());

        if request.body.is_some() {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }

        let wire = FetchRequest {
            url: url.to_string(),
            method: request.method.to_owned(),
            headers,
            body: request
                .body
                .as_ref()
                .map(|value| value.to_string().into_bytes()),
            ..FetchRequest::default()
        };

        self.limit.acquire().await;

        if !(self.is_allowed)() {
            return Err(ServerError::Offline);
        }

        self.wire.send(wire).await.map_err(map_fetch_error)
    }

    async fn public(&self, base: &Url, request: &MediaRequest) -> ServerResult<FetchResponse> {
        let mut target = request.url(base)?;

        for _ in 0..5 {
            let response = self.exchange(request, &target, Vec::new()).await?;

            if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                return check_status(response);
            }

            let next = target
                .join(
                    response
                        .header("location")
                        .ok_or(EndpointError::InvalidLocation)?,
                )
                .map_err(|_| EndpointError::InvalidLocation)?;

            validate_public_redirect(&target, &next)?;
            target = next;
        }

        Err(EndpointError::RedirectLimit.into())
    }

    pub async fn configured_service(
        &self,
        base: &Endpoint,
        request: &MediaRequest,
        headers: Vec<(String, String)>,
    ) -> ServerResult<FetchResponse> {
        base.authorize()?;

        let target = request.url(base.url())?;

        with_deadline(
            self.policy.deadline,
            self.exchange(request, &target, headers),
        )
        .await
        .map_err(|_| ServerError::Timeout)?
        .and_then(check_status)
    }

    pub async fn authenticated(
        &self,
        endpoint: &VerifiedEndpoint,
        request: &MediaRequest,
        headers: Vec<(String, String)>,
    ) -> ServerResult<FetchResponse> {
        let target = request.url(endpoint.url())?;

        endpoint.check_target(&target)?;

        check_status(self.exchange(request, &target, headers).await?)
    }

    pub async fn identify(
        &self,
        candidate: &Endpoint,
        path: &str,
        decode: fn(&Value) -> ServerResult<ServerIdentity>,
    ) -> ServerResult<(Url, ServerIdentity)> {
        let response = self
            .public(candidate.url(), &MediaRequest::get(path))
            .await?;
        let mut endpoint = Url::parse(&response.url).map_err(|_| EndpointError::InvalidUrl)?;

        let base_path = endpoint
            .path()
            .strip_suffix(path)
            .ok_or(EndpointError::InvalidLocation)?
            .to_owned();

        endpoint.set_path(&base_path);
        endpoint.set_query(None);

        let identity = decode(&decode_json(&response, "identity")?)?;

        Ok((endpoint, identity))
    }

    pub async fn verify(
        &self,
        candidate: &Endpoint,
        path: &str,
        decode: fn(&Value) -> ServerResult<ServerIdentity>,
        matches: impl FnOnce(&ServerIdentity) -> bool,
    ) -> ServerResult<(VerifiedEndpoint, ServerIdentity)> {
        with_deadline(
            self.policy.deadline,
            VerifiedEndpoint::verify(
                candidate,
                async |candidate| self.identify(candidate, path, decode).await,
                matches,
            ),
        )
        .await
        .map_err(|_| ServerError::Timeout)?
    }
}

fn server_client_profile() -> ClientProfile {
    ClientProfile {
        connect_timeout: Duration::from_secs(3),
        request_timeout: Duration::from_secs(5),
        max_concurrent_requests: 12,
        ..ClientProfile::default()
    }
}

fn check_status(response: FetchResponse) -> ServerResult<FetchResponse> {
    if response.is_success() {
        return Ok(response);
    }

    if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
        return Err(EndpointError::UnsafeRedirect.into());
    }

    Err(ServerError::Status {
        code: response.status,
    })
}

fn map_fetch_error(error: FetchError) -> ServerError {
    match error {
        FetchError::Timeout { .. } => ServerError::Timeout,
        FetchError::Transport { source, .. } if source.is_connect() => ServerError::Connect,
        FetchError::Transport { .. } => ServerError::Transport,
        FetchError::ClientBuild(_) => ServerError::ClientBuild,
        FetchError::BodyTooLarge { .. } => ServerError::BodyTooLarge,
        FetchError::Closed => ServerError::Closed,
        FetchError::InvalidHeader { .. } => ServerError::InvalidHeader,
        FetchError::RedirectRejected { .. } => EndpointError::UnsafeRedirect.into(),
        FetchError::InvalidMethod { .. } => ServerError::InvalidInput {
            field: "HTTP method",
        },
        FetchError::InvalidUrl { .. }
        | FetchError::UnsupportedScheme { .. }
        | FetchError::BlockedAddress { .. } => EndpointError::InvalidUrl.into(),
    }
}

fn join_endpoint(base: &Url, path: &str, query: &[(String, String)]) -> ServerResult<Url> {
    validate_http_url(base)?;

    if !path.starts_with('/') || path.starts_with("//") || path.contains('\\') {
        return Err(EndpointError::InvalidUrl.into());
    }

    let mut directory = base.clone();

    directory.set_query(None);

    let prefix = format!("{}/", directory.path().trim_end_matches('/'));

    directory.set_path(&prefix);

    let mut url = directory
        .join(&format!(".{path}"))
        .map_err(|_| EndpointError::InvalidUrl)?;

    if url.origin() != base.origin() || !url.path().starts_with(&prefix) {
        return Err(EndpointError::WrongOrigin.into());
    }

    validate_http_url(&url)?;

    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }

    Ok(url)
}

pub fn decode_json(response: &FetchResponse, resource: &'static str) -> ServerResult<Value> {
    serde_json::from_slice(&response.body).map_err(|_| ServerError::InvalidPayload { resource })
}

pub fn segment(value: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::new();

    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").unwrap();
        }
    }

    encoded
}

pub fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

pub fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

pub struct ServerConnection {
    http: ServerHttp,
    id: ServerId,
    active: RwLock<VerifiedEndpoint>,
    candidates: Vec<Endpoint>,
    identity_path: &'static str,
    decode_identity: fn(&Value) -> ServerResult<ServerIdentity>,
    prefer_https_failover: bool,
    backend: Option<ServerBackend>,
    headers: Vec<(String, String)>,
    cache: Mutex<Cache>,
    cached_reads: [AsyncMutex<()>; 32],
    events: broadcast::Sender<LibraryChange>,
}

impl ServerConnection {
    pub fn new(
        http: ServerHttp,
        active: VerifiedEndpoint,
        candidates: Vec<Endpoint>,
        identity: ServerIdentity,
        protocol: IdentityProtocol,
        headers: Vec<(String, String)>,
    ) -> Self {
        let (events, _) = broadcast::channel(32);

        Self {
            http,
            id: identity.id,
            active: RwLock::new(active),
            candidates,
            identity_path: protocol.path,
            decode_identity: protocol.decode,
            prefer_https_failover: protocol.prefer_https_failover,
            backend: identity.backend,
            headers,
            cache: Mutex::new(Cache::default()),
            cached_reads: std::array::from_fn(|_| AsyncMutex::new(())),
            events,
        }
    }

    pub fn id(&self) -> &ServerId {
        &self.id
    }

    pub fn endpoint(&self) -> Url {
        self.active.read().url().clone()
    }

    pub fn candidates(&self) -> Vec<Endpoint> {
        let active = Endpoint::from_verified(&self.active.read());

        std::iter::once(active.clone())
            .chain(
                self.candidates
                    .iter()
                    .filter(|endpoint| *endpoint != &active)
                    .cloned(),
            )
            .collect()
    }

    pub async fn fetch_resource(&self, target: &Url) -> ServerResult<FetchResponse> {
        let active = self.active.read().clone();
        let base = active.url().path().trim_end_matches('/');

        active.check_target(target)?;

        let path = target
            .path()
            .strip_prefix(base)
            .filter(|path| !path.is_empty())
            .unwrap_or("/");
        let mut request = MediaRequest::get(path).mode(RequestMode::Report);

        request.query = target.query_pairs().into_owned().collect();

        self.http
            .authenticated(&active, &request, self.headers.clone())
            .await
    }

    pub fn resource_url(&self, value: &str) -> ServerResult<Url> {
        let base = self.endpoint();
        let mut url = match Url::parse(value) {
            Ok(url) => url,
            Err(_) => {
                let value = value
                    .strip_prefix(base.path().trim_end_matches('/'))
                    .filter(|suffix| suffix.starts_with('/'))
                    .unwrap_or(value);
                let path = if value.starts_with('/') {
                    value.to_owned()
                } else {
                    format!("/{value}")
                };

                join_endpoint(&base, &path, &[])?
            }
        };

        self.active.read().check_target(&url)?;

        let pairs = url
            .query_pairs()
            .filter(|(key, _)| {
                !matches!(
                    key.to_ascii_lowercase().as_str(),
                    "x-plex-token"
                        | "x-emby-token"
                        | "api_key"
                        | "apikey"
                        | "token"
                        | "access_token"
                )
            })
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();

        url.set_query(None);

        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }

        Ok(url)
    }

    pub fn stream_headers(&self, target: &Url) -> ServerResult<Vec<(String, String)>> {
        self.active.read().check_target(target)?;

        Ok(self.headers.clone())
    }

    pub async fn socket(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> ServerResult<ServerSocket> {
        let endpoint = self.active.read().clone();
        let (endpoint, _) = self.verify(&Endpoint::from_verified(&endpoint)).await?;
        let target = join_endpoint(endpoint.url(), path, query)?;

        Ok(open(
            &endpoint,
            &target,
            &self.headers,
            self.http.tls_root.as_deref(),
        )
        .await?)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LibraryChange> {
        self.events.subscribe()
    }

    pub fn apply_library_change(&self, change: LibraryChange) {
        self.cache.lock().invalidate();

        let _ = self.events.send(change);
    }

    pub async fn json(&self, request: MediaRequest, resource: &'static str) -> ServerResult<Value> {
        self.json_checked(request, resource, |_| true).await
    }

    /// The predicate controls admission of a fresh response to the cache,
    /// not whether the caller can inspect it. Cached bytes are decoded on read.
    pub async fn json_checked(
        &self,
        request: MediaRequest,
        resource: &'static str,
        valid_cache_payload: impl FnOnce(&Value) -> bool,
    ) -> ServerResult<Value> {
        let mut decoded = None;
        let response = self
            .request_checked(request, |response| {
                let body = decode_json(response, resource);
                let valid = body.as_ref().is_ok_and(valid_cache_payload);
                decoded = Some(body);
                valid
            })
            .await?;

        // Cache hits, transport fallbacks and uncached requests skip admission.
        decoded.unwrap_or_else(|| decode_json(&response, resource))
    }

    pub async fn request(&self, request: MediaRequest) -> ServerResult<FetchResponse> {
        self.request_checked(request, |response| {
            serde_json::from_slice::<Value>(&response.body).is_ok()
        })
        .await
    }

    pub async fn request_checked(
        &self,
        request: MediaRequest,
        valid_cache_payload: impl FnOnce(&FetchResponse) -> bool,
    ) -> ServerResult<FetchResponse> {
        let target = request.url(&self.endpoint())?;
        let cache_key = request.cache_key(&target);
        let _fetch = if let Some(key) = &cache_key
            && request.mode == RequestMode::Read
        {
            let fresh = || self.cache.lock().get(key, Duration::from_secs(30));
            if let Some(cached) = fresh() {
                return Ok(cached);
            }
            // Overlapping page loads share the first successful GET. Live
            // reads, mutations and playback reports never wait on this cache.
            let mut hash = DefaultHasher::new();
            key.hash(&mut hash);
            let stripe = hash.finish() as usize % self.cached_reads.len();
            let guard = self.cached_reads[stripe].lock().await;
            if let Some(cached) = fresh() {
                return Ok(cached);
            }
            Some(guard)
        } else {
            None
        };
        let generation = self.cache.lock().generation();

        let result = with_deadline(self.http.policy.deadline, self.execute(&request))
            .await
            .unwrap_or(Err(ServerError::Timeout));

        if let Some(key) = cache_key {
            match &result {
                // Parsing a full media page must not block unrelated cache
                // hits or library invalidation. insert rechecks generation.
                Ok(response) if valid_cache_payload(response) => {
                    self.cache.lock().insert(generation, key, response.clone())
                }
                Err(error) => {
                    let mut cache = self.cache.lock();
                    if generation == cache.generation() {
                        if matches!(error, ServerError::Status { code: 404 }) {
                            cache.remove(&key);
                        } else if error.is_transient_transport()
                            && let Some(cached) = cache.get(&key, Duration::from_secs(300))
                        {
                            return Ok(cached);
                        }
                    }
                }
                _ => {}
            }
        } else if request.mode == RequestMode::Write && result.is_ok() {
            self.cache.lock().invalidate();
        }

        result
    }

    pub async fn check_health(&self, route: &str) -> Health {
        match self
            .request(MediaRequest::get(route).mode(RequestMode::Health))
            .await
        {
            Ok(_) => Health::Online,
            Err(ServerError::Status { code: 401 }) => Health::Unauthorized,
            Err(ServerError::Status { code: 403 }) => Health::Forbidden,
            Err(_) => Health::Offline,
        }
    }

    async fn verify(
        &self,
        candidate: &Endpoint,
    ) -> ServerResult<(VerifiedEndpoint, ServerIdentity)> {
        self.http
            .verify(
                candidate,
                self.identity_path,
                self.decode_identity,
                |identity| {
                    identity.id == self.id
                        && (identity.backend.is_none() || identity.backend == self.backend)
                },
            )
            .await
    }

    async fn execute(&self, request: &MediaRequest) -> ServerResult<FetchResponse> {
        let started = Instant::now();
        let active = self.active.read().clone();
        let mut result = self.send(&active, request).await;

        let retry_current = match request.mode {
            RequestMode::Health => result
                .as_ref()
                .is_err_and(ServerError::is_transient_transport),
            RequestMode::HubRead => matches!(result, Err(ServerError::Connect)),
            _ => false,
        };

        if retry_current
            && let Some(delay) = self.http.policy.delay(0, started.elapsed())
            && let Ok((endpoint, _)) = self.verify(&Endpoint::from_verified(&active)).await
        {
            sleep(delay).await;
            return self.send(&endpoint, request).await;
        }

        if !result
            .as_ref()
            .is_err_and(|error| request.mode.status_for_failover(request.method, error))
        {
            return result;
        }

        let mut tried = 0;
        let mut candidates: Vec<_> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.url() != active.url())
            .collect();

        if self.prefer_https_failover {
            candidates.sort_by_key(|candidate| candidate.url().scheme() != "https");
        }

        for candidate in candidates {
            let Some(delay) = self.http.policy.delay(tried, started.elapsed()) else {
                return result;
            };

            let Ok((verified, _)) = self.verify(candidate).await else {
                continue;
            };

            if verified.url() == active.url() {
                continue;
            }

            sleep(delay).await;

            let attempted = self.send(&verified, request).await;

            tried += 1;

            if attempted.is_ok() {
                let mut current = self.active.write();

                if current.url() == active.url() {
                    *current = verified;
                }
            }

            result = attempted;

            if !result
                .as_ref()
                .is_err_and(|error| request.mode.status_for_failover(request.method, error))
            {
                return result;
            }
        }

        if tried == 0
            && result
                .as_ref()
                .is_err_and(ServerError::is_transient_transport)
            && let Some(delay) = self.http.policy.delay(0, started.elapsed())
            && let Ok((verified, _)) = self.verify(&Endpoint::from_verified(&active)).await
        {
            sleep(delay).await;

            return self.send(&verified, request).await;
        }

        result
    }

    async fn send(
        &self,
        endpoint: &VerifiedEndpoint,
        request: &MediaRequest,
    ) -> ServerResult<FetchResponse> {
        self.http
            .authenticated(endpoint, request, self.headers.clone())
            .await
    }
}

#[derive(Clone, Copy)]
pub struct IdentityProtocol {
    pub path: &'static str,
    pub decode: fn(&Value) -> ServerResult<ServerIdentity>,
    pub prefer_https_failover: bool,
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::MediaRequest;

    #[test]
    fn cache_separates_representations_and_excludes_request_specific_data() {
        let base = Url::parse("https://example.test/plex/").unwrap();
        let key = |request: MediaRequest| request.cache_key(&request.url(&base).unwrap());
        let get = || MediaRequest::get("/library").param("page", 1);
        let json = key(get()).unwrap();
        assert_eq!(
            key(get().header("ACCEPT", "application/json")).unwrap(),
            json
        );
        assert_ne!(
            key(get().header("Accept", "application/xml")).unwrap(),
            json
        );
        assert_ne!(key(MediaRequest::get("/library?page=2")).unwrap(), json);
        assert!(key(get().header("Range", "bytes=0-9")).is_none());
        assert!(key(get().header("X-User", "other")).is_none());
        assert!(key(get().body(serde_json::json!({"page": 2}))).is_none());
        assert!(key(get().mode(super::RequestMode::Report)).is_none());
    }

    #[test]
    fn a_colon_in_the_first_segment_stays_a_path_on_the_server() {
        let base = Url::parse("http://127.0.0.1:32400/plex/").unwrap();

        let grid = MediaRequest::get("/tv.plex.providers.epg.cloud:5/grid")
            .url(&base)
            .unwrap();
        let timeline = MediaRequest::get("/:/timeline").url(&base).unwrap();

        assert_eq!(
            grid.as_str(),
            "http://127.0.0.1:32400/plex/tv.plex.providers.epg.cloud:5/grid"
        );
        assert_eq!(timeline.as_str(), "http://127.0.0.1:32400/plex/:/timeline");
    }
}
