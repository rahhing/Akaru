use std::{fmt, net::IpAddr, sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use reqwest::{
    Certificate, Client, Method, StatusCode,
    cookie::Jar,
    header::{HeaderName, HeaderValue},
    redirect::{Attempt, Policy},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use url::{Host, Url};

use crate::{
    guard::{AddressPolicy, GuardedResolver},
    stage,
    tls::ensure_crypto_provider,
};

const IN_THE_HAND: bool = cfg!(any(target_os = "ios", target_os = "android"));
const KEEP_IDLE_CONNECTIONS: Duration = Duration::from_secs(if IN_THE_HAND { 20 } else { 90 });

pub const PROBE_CONNECTIONS: Duration = Duration::from_secs(if IN_THE_HAND { 60 } else { 15 });
const HEADERS_MANAGED_BY_CLIENT: [&str; 5] = [
    "accept-encoding",
    "connection",
    "content-length",
    "host",
    "transfer-encoding",
];

pub fn akaru_user_agent() -> String {
    format!("Akaru/{}", env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, Debug)]
pub struct ClientProfile {
    pub default_user_agent: String,
    pub request_timeout: Duration,
    pub connect_timeout: Duration,
    pub max_body_bytes: usize,
    pub max_redirects: usize,
    pub max_concurrent_requests: usize,
    pub address_policy: AddressPolicy,
}

impl Default for ClientProfile {
    fn default() -> Self {
        Self {
            default_user_agent: akaru_user_agent(),
            request_timeout: Duration::from_secs(35),
            connect_timeout: Duration::from_secs(15),
            max_body_bytes: 32 * 1024 * 1024,
            max_redirects: 10,
            max_concurrent_requests: 50,
            address_policy: AddressPolicy::PublicOnly,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RedirectMode {
    #[default]
    Follow,
    Manual,
    Error,
}

#[derive(Clone, Default)]
pub struct FetchRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
    pub redirect: RedirectMode,
}

impl fmt::Debug for FetchRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchRequest")
            .field("redirect", &self.redirect)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl FetchRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method: "GET".to_owned(),
            ..Self::default()
        }
    }
}

pub struct FetchStreamResponse {
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub redirected: bool,
    pub headers: Vec<(String, String)>,
    pub content_length: Option<u64>,
    response: reqwest::Response,
    _permit: OwnedSemaphorePermit,
}

impl fmt::Debug for FetchStreamResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchStreamResponse")
            .field("status", &self.status)
            .field("redirected", &self.redirected)
            .field("content_length", &self.content_length)
            .finish_non_exhaustive()
    }
}

impl FetchStreamResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub async fn chunk(&mut self) -> Result<Option<Bytes>, FetchError> {
        self.response
            .chunk()
            .await
            .map_err(|source| classify(&self.url, source))
    }
}

#[derive(Clone)]
pub struct FetchResponse {
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub redirected: bool,
    pub headers: Vec<(String, String)>,
    pub body: Bytes,
}

impl fmt::Debug for FetchResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchResponse")
            .field("status", &self.status)
            .field("redirected", &self.redirected)
            .finish_non_exhaustive()
    }
}

impl FetchResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("invalid URL {url}: {source}")]
    InvalidUrl {
        url: String,
        source: url::ParseError,
    },
    #[error("unsupported URL scheme {scheme}")]
    UnsupportedScheme { scheme: String },
    #[error("address {host} is not reachable by extensions")]
    BlockedAddress { host: String },
    #[error("invalid HTTP method {method}")]
    InvalidMethod { method: String },
    #[error("invalid header {name}")]
    InvalidHeader { name: String },
    #[error("response body exceeds {limit} bytes")]
    BodyTooLarge { limit: usize },
    #[error("request to {url} timed out")]
    Timeout { url: String },
    #[error("redirect from {url} rejected by redirect mode")]
    RedirectRejected { url: String },
    #[error("request to {url} failed: {source}")]
    Transport { url: String, source: reqwest::Error },
    #[error("HTTP client could not be built: {0}")]
    ClientBuild(reqwest::Error),
    #[error("HTTP client is shutting down")]
    Closed,
}

#[derive(Debug, thiserror::Error)]
enum RedirectRefusal {
    #[error("too many redirects")]
    TooMany,
    #[error("redirect target is not reachable by extensions")]
    BlockedTarget,
    #[error("redirect mode is error")]
    ModeIsError,
}

#[derive(Clone, Debug)]
pub struct ScopedClient {
    follow: Client,
    manual: Client,
    refuse: Client,
    permits: Arc<Semaphore>,
    profile: Arc<ClientProfile>,
}

impl ScopedClient {
    pub fn new(profile: ClientProfile) -> Result<Self, FetchError> {
        Self::build(profile, Some(Arc::new(Jar::default())), None)
    }

    /// A separate scope for reading unverified public documents without cookies or a proxy.
    pub fn public_uncredentialed(mut profile: ClientProfile) -> Result<Self, FetchError> {
        profile.address_policy = AddressPolicy::PublicOnly;
        Self::without_cookies(profile, None)
    }

    pub(crate) fn without_cookies(
        profile: ClientProfile,
        root: Option<&Certificate>,
    ) -> Result<Self, FetchError> {
        Self::build(profile, None, root)
    }

    fn build(
        profile: ClientProfile,
        jar: Option<Arc<Jar>>,
        root: Option<&Certificate>,
    ) -> Result<Self, FetchError> {
        ensure_crypto_provider();

        let max_redirects = profile.max_redirects;
        let policy = profile.address_policy;

        let follow = build_client(
            &profile,
            jar.as_ref(),
            root,
            Policy::custom(move |attempt| follow_redirect(attempt, max_redirects, policy)),
        )?;
        let manual = build_client(&profile, jar.as_ref(), root, Policy::none())?;
        let refuse = build_client(
            &profile,
            jar.as_ref(),
            root,
            Policy::custom(|attempt| attempt.error(RedirectRefusal::ModeIsError)),
        )?;

        Ok(Self {
            follow,
            manual,
            refuse,
            permits: Arc::new(Semaphore::new(profile.max_concurrent_requests)),
            profile: Arc::new(profile),
        })
    }

    pub fn profile(&self) -> &ClientProfile {
        &self.profile
    }

    pub async fn fetch(&self, request: FetchRequest) -> Result<FetchResponse, FetchError> {
        let mut streamed = self.fetch_stream(request).await?;
        let limit = self.profile.max_body_bytes;
        let mut body = BytesMut::new();

        while let Some(chunk) = streamed.chunk().await? {
            if body.len() + chunk.len() > limit {
                return Err(FetchError::BodyTooLarge { limit });
            }
            body.extend_from_slice(&chunk);
        }

        Ok(FetchResponse {
            status: streamed.status,
            status_text: streamed.status_text,
            redirected: streamed.redirected,
            url: streamed.url,
            headers: streamed.headers,
            body: body.freeze(),
        })
    }

    pub async fn fetch_stream(
        &self,
        request: FetchRequest,
    ) -> Result<FetchStreamResponse, FetchError> {
        let url = Url::parse(&request.url).map_err(|source| FetchError::InvalidUrl {
            url: "<invalid>".to_owned(),
            source,
        })?;

        let url = stage::place_of(url);

        ensure_reachable(&url, self.profile.address_policy)?;

        let method_name = if request.method.is_empty() {
            "GET".to_owned()
        } else {
            request.method.to_ascii_uppercase()
        };
        let method =
            Method::from_bytes(method_name.as_bytes()).map_err(|_| FetchError::InvalidMethod {
                method: method_name.clone(),
            })?;

        let client = match request.redirect {
            RedirectMode::Follow => &self.follow,
            RedirectMode::Manual => &self.manual,
            RedirectMode::Error => &self.refuse,
        };
        let mut builder = client
            .request(method, url.clone())
            .timeout(request.timeout.unwrap_or(self.profile.request_timeout));

        for (name, value) in &request.headers {
            if HEADERS_MANAGED_BY_CLIENT
                .iter()
                .any(|managed| name.eq_ignore_ascii_case(managed))
            {
                continue;
            }

            let header_name = HeaderName::from_bytes(name.trim().as_bytes())
                .map_err(|_| FetchError::InvalidHeader { name: name.clone() })?;
            let header_value = HeaderValue::from_str(value)
                .map_err(|_| FetchError::InvalidHeader { name: name.clone() })?;

            builder = builder.header(header_name, header_value);
        }

        if let Some(body) = request.body {
            builder = builder.body(body);
        }

        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| FetchError::Closed)?;
        let response = builder
            .send()
            .await
            .map_err(|source| classify(&request.url, source))?;

        let status = response.status();
        let final_url = response.url().clone();
        let content_length = response.content_length();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();

        Ok(FetchStreamResponse {
            status: status.as_u16(),
            status_text: reason_phrase(status),
            redirected: final_url != url,
            url: stage::address_of(final_url).into(),
            headers,
            content_length,
            response,
            _permit: permit,
        })
    }
}

pub fn public_media_client(timeout: Duration) -> Result<Client, FetchError> {
    ensure_crypto_provider();

    Client::builder()
        .user_agent(akaru_user_agent())
        .no_proxy()
        .redirect(Policy::none())
        .dns_resolver(GuardedResolver::new(AddressPolicy::PublicOnly))
        .connect_timeout(timeout)
        .read_timeout(timeout)
        .tcp_keepalive(PROBE_CONNECTIONS)
        .tls_backend_rustls()
        .build()
        .map_err(FetchError::ClientBuild)
}

pub fn validate_public_url(url: &Url) -> Result<(), FetchError> {
    ensure_reachable(url, AddressPolicy::PublicOnly)
}

fn build_client(
    profile: &ClientProfile,
    jar: Option<&Arc<Jar>>,
    root: Option<&Certificate>,
    redirect: Policy,
) -> Result<Client, FetchError> {
    let builder = Client::builder()
        .user_agent(profile.default_user_agent.as_str())
        .tls_certs_merge(root.cloned());
    let builder = match jar {
        Some(jar) => builder.cookie_provider(Arc::clone(jar)),
        None => builder.no_proxy().retry(reqwest::retry::never()),
    };

    builder
        .dns_resolver(GuardedResolver::new(profile.address_policy))
        .connect_timeout(profile.connect_timeout)
        .pool_idle_timeout(KEEP_IDLE_CONNECTIONS)
        .tcp_keepalive(PROBE_CONNECTIONS)
        .redirect(redirect)
        .tls_backend_rustls()
        .build()
        .map_err(FetchError::ClientBuild)
}

fn follow_redirect(
    attempt: Attempt<'_>,
    max_redirects: usize,
    policy: AddressPolicy,
) -> reqwest::redirect::Action {
    if attempt.previous().len() >= max_redirects {
        return attempt.error(RedirectRefusal::TooMany);
    }

    if ensure_reachable(attempt.url(), policy).is_err() {
        return attempt.error(RedirectRefusal::BlockedTarget);
    }

    attempt.follow()
}

fn ensure_reachable(url: &Url, policy: AddressPolicy) -> Result<(), FetchError> {
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(FetchError::UnsupportedScheme {
                scheme: other.to_owned(),
            });
        }
    }

    let literal_address = match url.host() {
        Some(Host::Ipv4(address)) => Some(IpAddr::V4(address)),
        Some(Host::Ipv6(address)) => Some(IpAddr::V6(address)),
        Some(Host::Domain(domain)) if domain.eq_ignore_ascii_case("localhost") => {
            return match policy {
                AddressPolicy::AllowPrivate => Ok(()),
                AddressPolicy::PublicOnly => Err(FetchError::BlockedAddress {
                    host: domain.to_owned(),
                }),
            };
        }
        Some(Host::Domain(_)) => None,
        None => {
            return Err(FetchError::BlockedAddress {
                host: String::new(),
            });
        }
    };

    match literal_address {
        Some(address) if !policy.permits(address) => Err(FetchError::BlockedAddress {
            host: address.to_string(),
        }),
        _ => Ok(()),
    }
}

fn classify(url: &str, source: reqwest::Error) -> FetchError {
    let host = Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_owned))
        .unwrap_or_else(|| "<unknown>".to_owned());
    let source = source.without_url();

    if source.is_timeout() {
        return FetchError::Timeout { url: host };
    }

    if source.is_redirect() && is_mode_refusal(&source) {
        return FetchError::RedirectRejected { url: host };
    }

    FetchError::Transport { url: host, source }
}

fn is_mode_refusal(error: &reqwest::Error) -> bool {
    let mut source = std::error::Error::source(error);

    while let Some(current) = source {
        if let Some(refusal) = current.downcast_ref::<RedirectRefusal>() {
            return matches!(refusal, RedirectRefusal::ModeIsError);
        }
        source = current.source();
    }
    false
}

fn reason_phrase(status: StatusCode) -> String {
    status.canonical_reason().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{FetchError, ensure_reachable};
    use crate::guard::AddressPolicy;

    #[test]
    fn request_diagnostics_omit_private_fields() {
        let request = super::FetchRequest {
            url: "https://example.invalid/synthetic-private-path".into(),
            headers: vec![("Authorization".into(), "synthetic-private-header".into())],
            body: Some(b"synthetic-private-body".to_vec()),
            ..Default::default()
        };

        assert_eq!(
            format!("{request:?}"),
            "FetchRequest { redirect: Follow, timeout: None, .. }"
        );
    }

    #[test]
    fn transport_error_retains_only_host_in_diagnostics() {
        let address =
            Url::parse("https://user:synthetic@example.invalid/private?token=synthetic#fragment")
                .unwrap();

        crate::tls::ensure_crypto_provider();

        let source = reqwest::Client::new()
            .get("invalid URL")
            .build()
            .unwrap_err()
            .with_url(address.clone());
        let error = super::classify(address.as_str(), source);

        assert!(error.to_string().contains("example.invalid"));

        for rendered in [error.to_string(), format!("{error:?}")] {
            for marker in ["synthetic", "private", "fragment", "user:"] {
                assert!(!rendered.contains(marker));
            }
        }

        let FetchError::Transport { source, .. } = error else {
            panic!("expected transport failure")
        };

        assert!(source.url().is_none());
    }

    fn check(url: &str, policy: AddressPolicy) -> Result<(), FetchError> {
        ensure_reachable(&Url::parse(url).expect("valid url"), policy)
    }

    #[test]
    fn literal_private_addresses_are_refused_by_default() {
        assert!(matches!(
            check("http://127.0.0.1:8080/", AddressPolicy::PublicOnly),
            Err(FetchError::BlockedAddress { .. })
        ));
        assert!(matches!(
            check("http://localhost/", AddressPolicy::PublicOnly),
            Err(FetchError::BlockedAddress { .. })
        ));
        assert!(matches!(
            check("http://[::1]/", AddressPolicy::PublicOnly),
            Err(FetchError::BlockedAddress { .. })
        ));
        assert!(check("http://192.168.1.2/", AddressPolicy::AllowPrivate).is_ok());
    }

    #[test]
    fn only_http_schemes_are_allowed() {
        assert!(matches!(
            check("file:///etc/passwd", AddressPolicy::AllowPrivate),
            Err(FetchError::UnsupportedScheme { .. })
        ));
        assert!(check("https://example.org/", AddressPolicy::PublicOnly).is_ok());
    }
}
