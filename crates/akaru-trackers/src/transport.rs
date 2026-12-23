use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};

use akaru_net::{FetchRequest, FetchResponse, RedirectMode, ScopedClient, akaru_user_agent};
use akaru_secrets::{SecretId, SecretStore, SecretValue};
use akaru_types::{ProfileId, Timestamp};
use futures_util::{FutureExt, future::Shared};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{
    sync::Mutex as AsyncMutex,
    time::{Instant, sleep_until},
};
use url::{Host, Url};

use crate::{TrackerError, history::Playback};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrackerService {
    Mal,
    Trakt,
    Simkl,
    Mdblist,
}

impl TrackerService {
    pub const ALL: [Self; 4] = [Self::Mal, Self::Trakt, Self::Simkl, Self::Mdblist];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Mal => "MyAnimeList",
            Self::Trakt => "Trakt",
            Self::Simkl => "SIMKL",
            Self::Mdblist => "MDBList",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mal => "mal",
            Self::Trakt => "trakt",
            Self::Simkl => "simkl",
            Self::Mdblist => "mdblist",
        }
    }
}

impl fmt::Display for TrackerService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub service: TrackerService,
    pub api_base: String,
    pub oauth_base: String,
    pub client_id: String,
    pub simkl_v1_client_id: String,
    pub trakt_relay_url: String,
}

impl ClientConfig {
    pub fn new(service: TrackerService) -> Self {
        let (api, oauth) = match service {
            TrackerService::Mal => (
                "https://api.myanimelist.net/v2/",
                "https://myanimelist.net/v1/oauth2/",
            ),
            TrackerService::Trakt => ("https://api.trakt.tv/", "https://api.trakt.tv/"),
            TrackerService::Simkl => ("https://api.simkl.com/", "https://api.simkl.com/"),
            TrackerService::Mdblist => ("https://api.mdblist.com/", "https://api.mdblist.com/"),
        };

        Self {
            service,
            api_base: api.to_owned(),
            oauth_base: oauth.to_owned(),
            client_id: String::new(),
            simkl_v1_client_id: String::new(),
            trakt_relay_url: String::new(),
        }
    }

    pub(crate) fn client_id(&self, token: Option<&str>) -> Result<&str, TrackerError> {
        let legacy = self.service == TrackerService::Simkl
            && token.is_some_and(|token| !token.starts_with("simkl_at_"));
        let (id, field) = if legacy {
            (&self.simkl_v1_client_id, "simkl_v1_client_id")
        } else {
            (&self.client_id, "client_id")
        };

        if id.trim().is_empty() {
            Err(TrackerError::MissingConfig {
                service: self.service,
                field,
            })
        } else {
            Ok(id)
        }
    }

    pub(crate) fn relay(&self) -> Result<Url, TrackerError> {
        if self.trakt_relay_url.trim().is_empty() {
            return Err(TrackerError::MissingConfig {
                service: self.service,
                field: "trakt_relay_url",
            });
        }
        endpoint(&self.trakt_relay_url)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackerAccount {
    pub profile: ProfileId,
    pub account_id: String,
}

impl TrackerAccount {
    pub fn new(profile: ProfileId, account_id: impl Into<String>) -> Self {
        Self {
            profile,
            account_id: account_id.into(),
        }
    }

    pub(crate) fn storage_key(&self, service: TrackerService) -> String {
        format!(
            "{service}/{}:{}/{}",
            self.profile.as_str().len(),
            self.profile.as_str(),
            self.account_id
        )
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct OAuthTokens {
    pub(crate) access_token: String,
    pub(crate) refresh_token: Option<String>,
    expires_at: Option<Timestamp>,
}

impl OAuthTokens {
    pub fn new(
        access_token: String,
        refresh_token: Option<String>,
        expires_at: Option<Timestamp>,
    ) -> Result<Self, TrackerError> {
        if access_token.trim().is_empty() {
            return Err(TrackerError::EmptyAccessToken);
        }

        Ok(Self {
            access_token,
            refresh_token: refresh_token.filter(|token| !token.trim().is_empty()),
            expires_at,
        })
    }

    pub fn expires_at(&self) -> Option<Timestamp> {
        self.expires_at
    }
}

impl fmt::Debug for OAuthTokens {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OAuthTokens")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct TrackerClient(Arc<ClientInner>);

struct ClientInner {
    config: Arc<ClientConfig>,
    http: ScopedClient,
    secrets: Arc<dyn SecretStore>,
    secret_id: SecretId,
    account: TrackerAccount,
    auth: Mutex<AuthState>,
    write_at: AsyncMutex<Instant>,
    playback: AsyncMutex<Playback>,
    mal_writes: AsyncMutex<()>,
}

type RefreshFuture =
    Shared<Pin<Box<dyn Future<Output = Result<OAuthTokens, Arc<TrackerError>>> + Send>>>;

#[derive(Default)]
struct AuthState {
    tokens: Option<OAuthTokens>,
    generation: u64,
    epoch: u64,
    flight: Option<(Arc<()>, RefreshFuture)>,
}

impl TrackerClient {
    pub fn new(
        config: ClientConfig,
        account: TrackerAccount,
        http: ScopedClient,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, TrackerError> {
        let secret_id = SecretId::new(format!("tracker/{}", account.storage_key(config.service)))?;
        let tokens = secrets
            .get(&secret_id)?
            .map(|value| {
                serde_json::from_slice(value.expose()).map_err(TrackerError::DecodeCredentials)
            })
            .transpose()?;

        Ok(Self(Arc::new(ClientInner {
            auth: Mutex::new(AuthState {
                tokens,
                ..AuthState::default()
            }),
            config: Arc::new(config),
            http,
            secrets,
            secret_id,
            account,
            write_at: AsyncMutex::new(Instant::now()),
            playback: AsyncMutex::default(),
            mal_writes: AsyncMutex::default(),
        })))
    }

    pub fn service(&self) -> TrackerService {
        self.0.config.service
    }

    pub fn account(&self) -> &TrackerAccount {
        &self.0.account
    }

    pub fn is_connected(&self) -> bool {
        self.0.auth.lock().tokens.is_some()
    }

    pub fn install_tokens(&self, tokens: OAuthTokens) -> Result<(), TrackerError> {
        let mut auth = self.0.auth.lock();

        self.install(&mut auth, tokens)
    }

    pub fn disconnect(&self) -> Result<(), TrackerError> {
        let mut auth = self.0.auth.lock();

        self.clear(&mut auth)
    }

    pub(crate) fn playback(&self) -> &AsyncMutex<Playback> {
        &self.0.playback
    }

    pub(crate) fn mal_writes(&self) -> &AsyncMutex<()> {
        &self.0.mal_writes
    }

    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn auth_epoch(&self) -> u64 {
        self.0.auth.lock().epoch
    }

    pub(crate) fn ensure_epoch(&self, expected: u64) -> Result<(), TrackerError> {
        if self.auth_epoch() != expected {
            return Err(TrackerError::AccountMismatch);
        }

        Ok(())
    }

    pub(crate) fn current_tokens(&self) -> Result<(OAuthTokens, u64), TrackerError> {
        let auth = self.0.auth.lock();
        let tokens = auth.tokens.as_ref().ok_or(TrackerError::Unauthorized)?;

        Ok((tokens.clone(), auth.epoch))
    }

    pub(crate) fn finish_authorization(
        &self,
        epoch: u64,
        tokens: OAuthTokens,
    ) -> Result<(), TrackerError> {
        let mut auth = self.0.auth.lock();

        if auth.epoch != epoch {
            return Err(TrackerError::AccountMismatch);
        }

        self.install(&mut auth, tokens)
    }

    pub(crate) fn disconnect_at_epoch(&self, epoch: u64) -> Result<(), TrackerError> {
        let mut auth = self.0.auth.lock();

        if auth.epoch != epoch {
            return Err(TrackerError::AccountMismatch);
        }

        self.clear(&mut auth)
    }

    fn install(&self, auth: &mut AuthState, tokens: OAuthTokens) -> Result<(), TrackerError> {
        self.persist(&tokens)?;
        auth.tokens = Some(tokens);
        auth.epoch = auth.epoch.wrapping_add(1);
        auth.generation = auth.generation.wrapping_add(1);
        auth.flight = None;

        Ok(())
    }

    fn clear(&self, auth: &mut AuthState) -> Result<(), TrackerError> {
        self.0.secrets.delete(&self.0.secret_id)?;
        auth.tokens = None;
        auth.epoch = auth.epoch.wrapping_add(1);
        auth.generation = auth.generation.wrapping_add(1);
        auth.flight = None;

        Ok(())
    }

    pub(crate) fn config(&self) -> &ClientConfig {
        &self.0.config
    }

    pub(crate) fn http(&self) -> &ScopedClient {
        &self.0.http
    }

    fn persist(&self, tokens: &OAuthTokens) -> Result<(), TrackerError> {
        let value = serde_json::to_vec(tokens).map_err(TrackerError::EncodeCredentials)?;

        Ok(self
            .0
            .secrets
            .set(&self.0.secret_id, &SecretValue::new(value))?)
    }

    pub(crate) async fn request(
        &self,
        method: &str,
        route: &str,
        query: &[(&str, &str)],
        body: RequestBody,
    ) -> Result<FetchResponse, TrackerError> {
        let epoch = self.auth_epoch();

        if matches!(
            self.service(),
            TrackerService::Trakt | TrackerService::Simkl
        ) && method == "POST"
        {
            let mut next = self.0.write_at.lock().await;

            sleep_until(*next).await;

            let result = self.authenticated(method, route, query, &body, epoch).await;

            *next = Instant::now() + Duration::from_secs(1);

            return result;
        }

        self.authenticated(method, route, query, &body, epoch).await
    }

    async fn authenticated(
        &self,
        method: &str,
        route: &str,
        query: &[(&str, &str)],
        body: &RequestBody,
        epoch: u64,
    ) -> Result<FetchResponse, TrackerError> {
        let (mut tokens, mut generation) = {
            let auth = self.0.auth.lock();

            if auth.epoch != epoch {
                return Err(TrackerError::AccountMismatch);
            }

            (
                auth.tokens.clone().ok_or(TrackerError::Unauthorized)?,
                auth.generation,
            )
        };
        let within_refresh_window = tokens.expires_at.is_some_and(|expires_at| {
            expires_at
                .unix_millis()
                .saturating_sub(Timestamp::now().unix_millis())
                <= 300_000
        });

        if within_refresh_window && tokens.refresh_token.is_some() {
            (tokens, generation) = self.refresh(generation, epoch).await?;
        }

        self.ensure_epoch(epoch)?;

        let response = self.send(method, route, query, body, &tokens).await?;

        if response.status != 401 {
            return limit_checked(response);
        }

        let (tokens, _) = self.refresh(generation, epoch).await?;

        self.ensure_epoch(epoch)?;

        limit_checked(self.send(method, route, query, body, &tokens).await?)
    }

    async fn send(
        &self,
        method: &str,
        route: &str,
        query: &[(&str, &str)],
        body: &RequestBody,
        tokens: &OAuthTokens,
    ) -> Result<FetchResponse, TrackerError> {
        let config = self.config();
        let route = if config.service == TrackerService::Mdblist {
            format!("{}/", route.trim_end_matches('/'))
        } else {
            route.to_owned()
        };
        let mut url = endpoint(&config.api_base)?;

        url.path_segments_mut()
            .map_err(|_| TrackerError::EndpointBase)?
            .pop_if_empty()
            .extend(route.trim_start_matches('/').split('/'));

        let mut headers = vec![(
            "authorization".to_owned(),
            format!("Bearer {}", tokens.access_token),
        )];

        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }

        match config.service {
            TrackerService::Trakt => {
                headers.push(("trakt-api-version".to_owned(), "2".to_owned()));
                headers.push((
                    "trakt-api-key".to_owned(),
                    config.client_id(None)?.to_owned(),
                ));
            }
            TrackerService::Simkl => {
                let id = config.client_id(Some(&tokens.access_token))?;

                url.query_pairs_mut().extend_pairs([
                    ("client_id", id),
                    ("app-name", "Akaru"),
                    ("app-version", env!("CARGO_PKG_VERSION")),
                ]);
                headers.push(("simkl-api-key".to_owned(), id.to_owned()));
            }
            TrackerService::Mal | TrackerService::Mdblist => {}
        }

        send(self.http(), url, method, headers, body).await
    }

    async fn refresh(&self, observed: u64, epoch: u64) -> Result<(OAuthTokens, u64), TrackerError> {
        let (id, flight) = {
            let mut auth = self.0.auth.lock();

            let tokens = auth.tokens.clone().ok_or(TrackerError::Unauthorized)?;

            if auth.epoch != epoch {
                return Err(TrackerError::AccountMismatch);
            }
            if observed != auth.generation {
                return Ok((tokens, auth.generation));
            }
            if let Some((id, flight)) = &auth.flight {
                (Arc::clone(id), flight.clone())
            } else {
                let refresh_token = tokens.refresh_token.ok_or(TrackerError::Unauthorized)?;
                let http = self.0.http.clone();
                let config = Arc::clone(&self.0.config);

                let future: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(async move {
                    crate::auth::refresh_token(&http, &config, refresh_token)
                        .await
                        .map_err(Arc::new)
                });
                let id = Arc::new(());
                let flight = future.shared();

                auth.flight = Some((Arc::clone(&id), flight.clone()));

                (id, flight)
            }
        };

        let result = flight.await;
        let mut auth = self.0.auth.lock();

        if auth.epoch != epoch {
            return Err(TrackerError::AccountMismatch);
        }
        if observed != auth.generation {
            return Ok((
                auth.tokens.clone().ok_or(TrackerError::Unauthorized)?,
                auth.generation,
            ));
        }
        if auth
            .flight
            .as_ref()
            .is_some_and(|(active, _)| Arc::ptr_eq(active, &id))
        {
            auth.flight = None;
        }

        match result {
            Ok(tokens) => {
                self.persist(&tokens)?;
                auth.tokens = Some(tokens.clone());
                auth.generation = auth.generation.wrapping_add(1);

                Ok((tokens, auth.generation))
            }
            Err(error) if error.needs_auth() => {
                self.clear(&mut auth)?;

                Err(TrackerError::InvalidGrant)
            }
            Err(error) => match error.as_ref() {
                TrackerError::RateLimited { retry_after } => Err(TrackerError::RateLimited {
                    retry_after: *retry_after,
                }),
                _ => Err(TrackerError::RefreshFailed(error)),
            },
        }
    }
}

pub(crate) enum RequestBody {
    Empty,
    Json(Value),
    Form(Vec<(String, String)>),
}

pub(crate) async fn send(
    http: &ScopedClient,
    url: Url,
    method: &str,
    mut headers: Vec<(String, String)>,
    body: &RequestBody,
) -> Result<FetchResponse, TrackerError> {
    headers.push(("accept".to_owned(), "application/json".to_owned()));
    headers.push(("user-agent".to_owned(), akaru_user_agent()));

    let body = match body {
        RequestBody::Empty => None,
        RequestBody::Json(value) => {
            headers.push(("content-type".to_owned(), "application/json".to_owned()));

            Some(serde_json::to_vec(value).map_err(TrackerError::Encode)?)
        }
        RequestBody::Form(fields) => {
            headers.push((
                "content-type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            ));

            let form = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(fields)
                .finish();

            Some(form.into_bytes())
        }
    };

    let response = http
        .fetch(FetchRequest {
            url: url.to_string(),
            method: method.to_owned(),
            headers,
            body,
            timeout: None,
            redirect: RedirectMode::Error,
        })
        .await?;

    Ok(response)
}

pub(crate) fn endpoint(value: &str) -> Result<Url, TrackerError> {
    let url = Url::parse(value)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        None => false,
    };

    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err(TrackerError::EndpointScheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(TrackerError::EndpointCredentials);
    }

    Ok(url)
}

pub(crate) fn limit_checked(response: FetchResponse) -> Result<FetchResponse, TrackerError> {
    if response.status != 429 {
        return Ok(response);
    }

    let retry_after = response.header("retry-after").and_then(|value| {
        let value = value.trim();

        value
            .parse::<u64>()
            .ok()
            .map(Duration::from_secs)
            .or_else(|| {
                httpdate::parse_http_date(value)
                    .ok()
                    .map(|date| date.duration_since(SystemTime::now()).unwrap_or_default())
            })
    });

    Err(TrackerError::RateLimited { retry_after })
}

pub(crate) fn check_status(response: FetchResponse) -> Result<FetchResponse, TrackerError> {
    if response.is_success() {
        return Ok(response);
    }

    match response.status {
        401 => Err(TrackerError::Unauthorized),
        status => Err(TrackerError::Status(status)),
    }
}

pub(crate) fn decode<T: DeserializeOwned>(response: &FetchResponse) -> Result<T, TrackerError> {
    serde_json::from_slice(&response.body).map_err(TrackerError::Response)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use akaru_net::FetchResponse;

    use super::limit_checked;
    use crate::TrackerError;

    fn limit(retry_after: Option<String>) -> Option<Duration> {
        let response = FetchResponse {
            status: 429,
            status_text: String::new(),
            url: String::new(),
            redirected: false,
            headers: retry_after
                .map(|value| ("Retry-After".to_owned(), value))
                .into_iter()
                .collect(),
            body: Default::default(),
        };

        match limit_checked(response) {
            Err(TrackerError::RateLimited { retry_after }) => retry_after,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rate_limits_read_seconds_and_dates_against_the_local_clock() {
        let ahead = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(60));
        let ahead = limit(Some(ahead)).unwrap();

        assert_eq!(limit(Some(" 17 ".into())), Some(Duration::from_secs(17)));
        assert_eq!(limit(Some("0".into())), Some(Duration::ZERO));
        assert_eq!(
            limit(Some("Tue, 14 Nov 2023 22:13:27 GMT".into())),
            Some(Duration::ZERO)
        );
        assert!(ahead > Duration::from_secs(50) && ahead <= Duration::from_secs(60));
        assert_eq!(limit(Some("soon".into())), None);
        assert_eq!(limit(None), None);
    }
}
