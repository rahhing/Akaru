use std::{fmt, time::Duration};

use futures_util::future::join_all;
use satra_net::{FetchError, FetchRequest, FetchResponse, server::ServerWire};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use url::Url;

use crate::{
    SeerrError,
    address::{api, candidates},
    model::{
        MediaDetails, MediaKind, MediaServerKind, MediaSummary, NewRequest, Page, Product,
        PublicSettings, RequestSummary, SeasonSelection, SeerrUser, Service, ServiceDetails,
        UserRequest, wire,
    },
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
const AUTH_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const SESSION_COOKIE: &str = "connect.sid";
const OWN_REQUESTS: u32 = 30;

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SessionCookie(String);

impl SessionCookie {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionCookie {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionCookie(..)")
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub enum Credentials {
    Plex {
        token: String,
    },
    MediaServer {
        kind: MediaServerKind,
        username: String,
        password: String,
    },
    Local {
        email: String,
        password: String,
    },
}

impl fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plex { .. } => formatter.write_str("Credentials::Plex"),
            Self::MediaServer { kind, username, .. } => formatter
                .debug_struct("Credentials::MediaServer")
                .field("kind", kind)
                .field("username", username)
                .finish_non_exhaustive(),
            Self::Local { email, .. } => formatter
                .debug_struct("Credentials::Local")
                .field("email", email)
                .finish_non_exhaustive(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Trending,
    PopularMovies,
    PopularShows,
    UpcomingMovies,
    UpcomingShows,
}

impl Feed {
    fn path(self) -> (&'static str, Option<MediaKind>, bool) {
        match self {
            Self::Trending => ("discover/trending", None, true),
            Self::PopularMovies => ("discover/movies", Some(MediaKind::Movie), false),
            Self::PopularShows => ("discover/tv", Some(MediaKind::Show), false),
            Self::UpcomingMovies => ("discover/movies/upcoming", Some(MediaKind::Movie), true),
            Self::UpcomingShows => ("discover/tv/upcoming", Some(MediaKind::Show), true),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub base: Url,
    pub settings: PublicSettings,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub cookie: SessionCookie,
    pub user: SeerrUser,
}

enum Call<'a> {
    Get(&'a str),
    Post(&'a str, Value),
    Delete(&'a str),
}

impl Call<'_> {
    fn path(&self) -> &str {
        match self {
            Self::Get(path) | Self::Post(path, _) | Self::Delete(path) => path,
        }
    }
}

#[derive(Clone)]
pub struct SeerrClient {
    wire: ServerWire,
    base: Url,
    product: Option<Product>,
    language: String,
    session: Option<SessionCookie>,
}

impl SeerrClient {
    pub fn new(wire: ServerWire, base: Url, product: Option<Product>) -> Self {
        Self {
            wire,
            base,
            product,
            language: "en".to_owned(),
            session: None,
        }
    }

    pub fn with_session(mut self, cookie: SessionCookie) -> Self {
        self.session = Some(cookie);
        self
    }

    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    pub fn base(&self) -> &Url {
        &self.base
    }

    pub async fn probe(wire: &ServerWire, input: &str) -> Result<Instance, SeerrError> {
        let urls = candidates(input)?;
        let attempts = join_all(urls.iter().map(|base| async move {
            let client = Self::new(wire.clone(), base.clone(), None);

            client
                .public_settings_within(PROBE_TIMEOUT)
                .await
                .map(|settings| Instance {
                    base: base.clone(),
                    settings,
                })
        }))
        .await;
        let mut failures = Vec::new();

        for attempt in attempts {
            match attempt {
                Ok(instance) => return Ok(instance),
                Err(error) => failures.push(error),
            }
        }

        Err(failures
            .into_iter()
            .min_by_key(SeerrError::probe_rank)
            .unwrap_or(SeerrError::InvalidAddress {
                input: input.to_owned(),
            }))
    }

    pub async fn public_settings(&self) -> Result<PublicSettings, SeerrError> {
        self.public_settings_within(CALL_TIMEOUT).await
    }

    async fn public_settings_within(
        &self,
        timeout: Duration,
    ) -> Result<PublicSettings, SeerrError> {
        let response = self
            .send(&Call::Get("settings/public"), &[], timeout, false)
            .await?;

        if (300..400).contains(&response.status) {
            return Err(SeerrError::AuthProxy {
                status: response.status,
            });
        }

        if !response.is_success() {
            return Err(SeerrError::NotSeerr {
                status: Some(response.status),
            });
        }

        let settings: wire::Settings =
            serde_json::from_slice(&response.body).map_err(|_| SeerrError::NotSeerr {
                status: Some(response.status),
            })?;

        settings.into_domain().ok_or(SeerrError::NotInitialized)
    }

    pub async fn sign_in(&self, credentials: &Credentials) -> Result<Session, SeerrError> {
        let call = match credentials {
            Credentials::Plex { token } => Call::Post("auth/plex", json!({ "authToken": token })),
            Credentials::MediaServer {
                kind,
                username,
                password,
            } => Call::Post(
                "auth/jellyfin",
                json!({
                    "username": username,
                    "password": password,
                    "serverType": kind.code(),
                }),
            ),
            Credentials::Local { email, password } => Call::Post(
                "auth/local",
                json!({ "email": email, "password": password }),
            ),
        };
        let response = self.send(&call, &[], AUTH_TIMEOUT, false).await?;

        if !response.is_success() {
            return Err(sign_in_failure(&response));
        }

        let cookie = session_cookie(&response).ok_or(SeerrError::NoSessionCookie)?;
        let user = self.clone().with_session(cookie.clone()).me().await?;

        Ok(Session { cookie, user })
    }

    pub async fn me(&self) -> Result<SeerrUser, SeerrError> {
        let user: wire::User = self.call(&Call::Get("auth/me"), &[]).await?;

        Ok(user.into_domain())
    }

    pub async fn sign_out(&self) -> Result<(), SeerrError> {
        self.call::<Value>(&Call::Post("auth/logout", json!({})), &[])
            .await
            .map(drop)
    }

    pub async fn discover(&self, feed: Feed, page: u32) -> Result<Page<MediaSummary>, SeerrError> {
        let (path, route, localized) = feed.path();
        let page_text = page.max(1).to_string();
        let mut query = vec![("page", page_text.as_str())];

        if localized {
            query.push(("language", self.language.as_str()));
        }

        let page: wire::ItemPage<wire::Item> = self.call(&Call::Get(path), &query).await?;

        Ok(page.map(|item| item.into_domain(route, self.product)))
    }

    pub async fn search(&self, text: &str, page: u32) -> Result<Page<MediaSummary>, SeerrError> {
        let page_text = page.max(1).to_string();
        let query = [
            ("query", text.trim()),
            ("page", page_text.as_str()),
            ("language", self.language.as_str()),
        ];
        let page: wire::ItemPage<wire::Item> = self.call(&Call::Get("search"), &query).await?;

        Ok(page.map(|item| item.into_domain(None, self.product)))
    }

    pub async fn details(&self, kind: MediaKind, tmdb_id: u32) -> Result<MediaDetails, SeerrError> {
        let path = format!("{}/{tmdb_id}", kind.path());
        let details: wire::Details = self
            .call(&Call::Get(&path), &[("language", self.language.as_str())])
            .await?;

        details
            .into_domain(kind, self.product)
            .ok_or(SeerrError::MissingTitle { kind, tmdb_id })
    }

    pub async fn services(&self, kind: MediaKind) -> Result<Vec<Service>, SeerrError> {
        self.call(&Call::Get(service_path(kind)), &[]).await
    }

    pub async fn service(&self, kind: MediaKind, id: u32) -> Result<ServiceDetails, SeerrError> {
        let path = format!("{}/{id}", service_path(kind));

        self.call(&Call::Get(&path), &[]).await
    }

    pub async fn request(&self, request: &NewRequest) -> Result<RequestSummary, SeerrError> {
        let mut body = json!({
            "mediaType": request.kind.path(),
            "mediaId": request.tmdb_id,
            "is4k": request.is_4k,
        });

        if request.kind == MediaKind::Show {
            body["seasons"] = match &request.seasons {
                SeasonSelection::All => json!("all"),
                SeasonSelection::Only(seasons) => json!(seasons),
            };
        }

        if let Some(destination) = &request.destination {
            body["serverId"] = json!(destination.server_id);

            if let Some(profile) = destination.profile_id {
                body["profileId"] = json!(profile);
            }

            if let Some(folder) = &destination.root_folder {
                body["rootFolder"] = json!(folder);
            }

            if let Some(tags) = &destination.tags {
                body["tags"] = json!(tags);
            }
        }

        let created: wire::Request = self.call(&Call::Post("request", body), &[]).await?;

        Ok(RequestSummary {
            id: created.id(),
            status: created.status(),
            is_4k: request.is_4k,
            seasons: match &request.seasons {
                SeasonSelection::All => Vec::new(),
                SeasonSelection::Only(seasons) => seasons.clone(),
            },
        })
    }

    pub async fn user_requests(&self, user: u32) -> Result<Vec<UserRequest>, SeerrError> {
        let path = format!("user/{user}/requests");
        let take = OWN_REQUESTS.to_string();

        let page: wire::ItemPage<wire::Request> = self
            .call(&Call::Get(&path), &[("take", take.as_str()), ("skip", "0")])
            .await?;
        let product = self.product;

        Ok(page
            .map(|request| request.into_user_request(product))
            .results)
    }

    pub async fn cancel(&self, request: u32) -> Result<(), SeerrError> {
        let path = format!("request/{request}");

        self.send_checked(&Call::Delete(&path), &[]).await.map(drop)
    }

    async fn call<T: DeserializeOwned>(
        &self,
        call: &Call<'_>,
        query: &[(&str, &str)],
    ) -> Result<T, SeerrError> {
        let response = self.send_checked(call, query).await?;
        let body: &[u8] = if response.body.is_empty() {
            b"null"
        } else {
            &response.body
        };

        serde_json::from_slice(body).map_err(|source| SeerrError::Json {
            path: call.path().to_owned(),
            source,
        })
    }

    async fn send_checked(
        &self,
        call: &Call<'_>,
        query: &[(&str, &str)],
    ) -> Result<FetchResponse, SeerrError> {
        let response = self.send(call, query, CALL_TIMEOUT, true).await?;

        match classify(&response) {
            Outcome::Success => Ok(response),
            Outcome::Middleware if call.path() == "auth/me" => Err(SeerrError::SessionExpired),
            Outcome::Middleware => Err(self.explain_middleware().await),
            Outcome::Failure(error) => Err(error),
        }
    }

    async fn explain_middleware(&self) -> SeerrError {
        let response = match self
            .send(&Call::Get("auth/me"), &[], CALL_TIMEOUT, true)
            .await
        {
            Ok(response) => response,
            Err(error) => return error,
        };

        match classify(&response) {
            Outcome::Success => SeerrError::PermissionDenied,
            Outcome::Middleware => SeerrError::SessionExpired,
            Outcome::Failure(error) => error,
        }
    }

    async fn send(
        &self,
        call: &Call<'_>,
        query: &[(&str, &str)],
        timeout: Duration,
        authenticated: bool,
    ) -> Result<FetchResponse, SeerrError> {
        let mut url = api(&self.base, call.path());

        if !query.is_empty() {
            url.set_query(Some(&encode_query(query)));
        }

        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];

        let (method, body) = match call {
            Call::Get(_) => ("GET", None),
            Call::Delete(_) => ("DELETE", None),
            Call::Post(_, body) => {
                headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
                ("POST", Some(body.to_string().into_bytes()))
            }
        };

        if authenticated && let Some(cookie) = &self.session {
            headers.push((
                "Cookie".to_owned(),
                format!("{SESSION_COOKIE}={}", cookie.reveal()),
            ));
        }

        self.wire
            .send(FetchRequest {
                url: url.to_string(),
                method: method.to_owned(),
                headers,
                body,
                timeout: Some(timeout),
                ..FetchRequest::default()
            })
            .await
            .map_err(|source| match source {
                FetchError::Timeout { .. } => SeerrError::TimedOut {
                    path: call.path().to_owned(),
                },
                source => SeerrError::Unreachable {
                    url: url.origin().ascii_serialization(),
                    source,
                },
            })
    }
}

enum Outcome {
    Success,
    Middleware,
    Failure(SeerrError),
}

fn classify(response: &FetchResponse) -> Outcome {
    let status = response.status;

    if response.is_success() {
        return Outcome::Success;
    }

    if (300..400).contains(&status) {
        return Outcome::Failure(SeerrError::AuthProxy { status });
    }

    let message = serde_json::from_slice::<wire::Message>(&response.body).ok();

    match (status, message) {
        (403, Some(body)) if body.status == Some(403) && body.error.is_some() => {
            Outcome::Middleware
        }
        (
            403,
            Some(wire::Message {
                message: Some(message),
                error: None,
                status: None,
                ..
            }),
        ) => Outcome::Failure(SeerrError::Refused { message }),
        (401 | 403, _) => Outcome::Failure(SeerrError::AuthProxy { status }),
        (_, body) => Outcome::Failure(SeerrError::Status {
            status,
            message: body.and_then(|body| body.message.or(body.error)),
        }),
    }
}

fn sign_in_failure(response: &FetchResponse) -> SeerrError {
    let status = response.status;

    if (300..400).contains(&status) {
        return SeerrError::AuthProxy { status };
    }

    match serde_json::from_slice::<wire::Message>(&response.body) {
        Ok(body) if matches!(status, 401 | 403) && body.message.is_some() => {
            SeerrError::CredentialsRejected
        }
        Ok(body) if (500..600).contains(&status) => SeerrError::Status {
            status,
            message: body.message.or(body.error),
        },
        Ok(body) if status == 400 => SeerrError::Status {
            status,
            message: body.message.or(body.error),
        },
        _ => SeerrError::AuthProxy { status },
    }
}

fn session_cookie(response: &FetchResponse) -> Option<SessionCookie> {
    response
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .find_map(|(_, value)| {
            let pair = value.split(';').next()?.trim();
            let (name, cookie) = pair.split_once('=')?;

            (name == SESSION_COOKIE && !cookie.is_empty()).then(|| SessionCookie::new(cookie))
        })
}

fn service_path(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Movie => "service/radarr",
        MediaKind::Show => "service/sonarr",
    }
}

fn encode_query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }

    encoded
}

#[cfg(test)]
mod tests {
    use super::encode_query;

    #[test]
    fn spaces_are_percent_encoded() {
        assert_eq!(
            encode_query(&[("query", "spy x family"), ("page", "1")]),
            "query=spy%20x%20family&page=1"
        );
        assert_eq!(encode_query(&[("query", "a&b=c")]), "query=a%26b%3Dc");
    }
}
