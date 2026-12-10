use std::time::Duration;

use satra_net::{FetchResponse, ScopedClient};
use satra_types::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;
use url::Url;

use crate::{
    ClientConfig, OAuthTokens, TrackerClient, TrackerError, TrackerService,
    transport::{RequestBody, check_status, decode, endpoint, limit_checked, send},
};

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

pub struct MalAuthorization {
    pub url: Url,
    redirect: Url,
    verifier: String,
    state: String,
    epoch: u64,
    client: TrackerClient,
}

pub struct DeviceAuthorization {
    pub user_code: String,
    pub verification_url: Url,
    pub verification_url_complete: Option<Url>,
    pub expires_at: Timestamp,
    pub interval: Duration,
    device_code: String,
    next_poll: Instant,
    expires: Instant,
    terminal: Option<DeviceTerminal>,
    epoch: u64,
    client: TrackerClient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceTerminal {
    Connected,
    Denied,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePoll {
    Pending { poll_after: Duration },
    SlowDown { poll_after: Duration },
    Connected,
    Denied,
    Expired,
}

impl TrackerClient {
    pub fn begin_mal_authorization(&self, redirect: Url) -> Result<MalAuthorization, TrackerError> {
        if self.service() != TrackerService::Mal {
            return Err(TrackerError::Unsupported(self.service()));
        }

        let state = random_hex::<32>()?;
        let verifier = random_hex::<48>()?;
        let mut url = oauth_path(self.config(), "authorize")?;

        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", self.config().client_id(None)?),
            ("redirect_uri", redirect.as_str()),
            ("code_challenge", &verifier),
            ("code_challenge_method", "plain"),
            ("state", &state),
        ]);

        Ok(MalAuthorization {
            url,
            redirect,
            verifier,
            state,
            epoch: self.auth_epoch(),
            client: self.clone(),
        })
    }

    pub async fn complete_mal_authorization(
        &self,
        authorization: MalAuthorization,
        callback: &Url,
    ) -> Result<(), TrackerError> {
        if self.service() != TrackerService::Mal {
            return Err(TrackerError::Unsupported(self.service()));
        }
        if !self.same_binding(&authorization.client) {
            return Err(TrackerError::AccountMismatch);
        }

        self.ensure_epoch(authorization.epoch)?;

        let code = authorization.validate(callback)?;
        let client_id = self.config().client_id(None)?;

        let body = form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", &code),
            ("code_verifier", &authorization.verifier),
            ("redirect_uri", authorization.redirect.as_str()),
        ]);
        let response = oauth_post(self.http(), oauth_path(self.config(), "token")?, body).await?;
        let tokens = tokens_from(token_reply(response)?, None)?;

        self.finish_authorization(authorization.epoch, tokens)
    }

    pub async fn begin_device_authorization(&self) -> Result<DeviceAuthorization, TrackerError> {
        let config = self.config();

        if self.service() == TrackerService::Trakt {
            config.relay()?;
        }

        let client_id = config.client_id(None)?;
        let (route, body) = match self.service() {
            TrackerService::Trakt => (
                "oauth/device/code",
                RequestBody::Json(json!({ "client_id": client_id })),
            ),
            TrackerService::Simkl => (
                "oauth2/device",
                form(&[
                    ("client_id", client_id),
                    ("scope", "media:read media:write"),
                ]),
            ),
            TrackerService::Mdblist => (
                "oauth/device-authorization/",
                form(&[("client_id", client_id), ("scope", "write")]),
            ),
            TrackerService::Mal => return Err(TrackerError::Unsupported(self.service())),
        };

        let epoch = self.auth_epoch();
        let response = oauth_post(self.http(), oauth_path(config, route)?, body).await?;
        let wire: DeviceWire = decode(&check_status(response)?)?;

        self.device_authorization(wire, epoch)
    }

    fn device_authorization(
        &self,
        wire: DeviceWire,
        epoch: u64,
    ) -> Result<DeviceAuthorization, TrackerError> {
        let verification_url = wire
            .verification_url
            .as_deref()
            .or_else(|| {
                (self.service() == TrackerService::Mdblist)
                    .then_some("https://mdblist.com/oauth/device/")
            })
            .ok_or(TrackerError::MissingVerificationUrl)?;
        let verification_url = endpoint(verification_url)?;
        let verification_url_complete = match wire.verification_uri_complete {
            Some(url) => Some(endpoint(&url)?),
            None if self.service() == TrackerService::Trakt => {
                let mut url = verification_url.clone();

                url.path_segments_mut()
                    .map_err(|_| TrackerError::EndpointBase)?
                    .pop_if_empty()
                    .push(&wire.user_code);
                Some(url)
            }
            None if self.service() == TrackerService::Mdblist => {
                let mut url = verification_url.clone();

                url.query_pairs_mut()
                    .append_pair("user_code", &wire.user_code);
                Some(url)
            }
            None => None,
        };
        let interval = Duration::from_secs(wire.interval.unwrap_or(5).clamp(1, 600));
        let expires = Duration::from_secs(wire.expires_in.min(86_400));
        let now = Instant::now();

        Ok(DeviceAuthorization {
            client: self.clone(),
            epoch,
            verification_url,
            verification_url_complete,
            interval,
            expires_at: after_now(expires.as_secs()),
            expires: now + expires,
            next_poll: now + interval,
            terminal: None,
            device_code: wire.device_code,
            user_code: wire.user_code,
        })
    }

    pub async fn poll_device_authorization(
        &self,
        authorization: &mut DeviceAuthorization,
    ) -> Result<DevicePoll, TrackerError> {
        if !self.same_binding(&authorization.client) {
            return Err(TrackerError::AccountMismatch);
        }
        if let Some(terminal) = authorization.terminal {
            return Ok(terminal.poll());
        }

        let now = Instant::now();

        if now >= authorization.expires {
            return Ok(authorization.finish(DeviceTerminal::Expired));
        }
        if now < authorization.next_poll {
            return Ok(DevicePoll::Pending {
                poll_after: authorization.next_poll - now,
            });
        }

        self.ensure_epoch(authorization.epoch)?;
        authorization.next_poll = now + authorization.interval;

        let (url, body) = token_request(
            self.config(),
            TokenOperation::Device(&authorization.device_code),
        )?;

        let response = match oauth_post(self.http(), url, body).await {
            Err(TrackerError::RateLimited { retry_after }) => {
                let delay = retry_after.unwrap_or_else(|| authorization.slow_down());

                authorization.next_poll = deadline(delay);

                return Err(TrackerError::RateLimited {
                    retry_after: Some(delay),
                });
            }
            result => result?,
        };

        let result = if response.is_success() {
            let reply: TokenReply = decode(&response)?;

            if self.service() == TrackerService::Simkl
                && !reply.scope.as_deref().is_some_and(|scope| {
                    scope.split_whitespace().any(|scope| scope == "media:write")
                })
            {
                authorization.finish(DeviceTerminal::Denied);
                return Err(TrackerError::MissingSimklWriteScope);
            }

            self.finish_authorization(authorization.epoch, tokens_from(reply, None)?)?;
            authorization.finish(DeviceTerminal::Connected)
        } else {
            device_status(self.service(), authorization, &response)?
        };

        Ok(result)
    }

    pub async fn revoke(&self) -> Result<(), TrackerError> {
        let (tokens, epoch) = self.current_tokens()?;
        let access_token = tokens.access_token;
        let config = self.config();

        if self.service() == TrackerService::Mal
            || (self.service() == TrackerService::Simkl && !access_token.starts_with("simkl_at_"))
        {
            return self.disconnect_at_epoch(epoch);
        }

        let client_id = config.client_id(Some(&access_token))?;
        let (url, body) = match self.service() {
            TrackerService::Mal => unreachable!(),
            TrackerService::Trakt => (
                config.relay()?,
                RequestBody::Json(json!({
                    "grant_type": "revoke",
                    "client_id": client_id,
                    "token": access_token,
                })),
            ),
            TrackerService::Simkl => (
                oauth_path(config, "oauth2/revoke")?,
                form(&[
                    ("client_id", client_id),
                    (
                        "token",
                        tokens.refresh_token.as_deref().unwrap_or(&access_token),
                    ),
                ]),
            ),
            TrackerService::Mdblist => (
                oauth_path(config, "oauth/revoke_token/")?,
                form(&[("client_id", client_id), ("token", &access_token)]),
            ),
        };

        let response = oauth_post(self.http(), url, body).await?;

        check_status(response)?;

        self.disconnect_at_epoch(epoch)
    }
}

impl MalAuthorization {
    fn validate(&self, callback: &Url) -> Result<String, TrackerError> {
        if self.redirect.scheme() != callback.scheme()
            || self.redirect.host() != callback.host()
            || self.redirect.port_or_known_default() != callback.port_or_known_default()
            || self.redirect.path() != callback.path()
            || self.redirect.username() != callback.username()
            || self.redirect.password() != callback.password()
            || self.redirect.fragment() != callback.fragment()
            || !self
                .redirect
                .query_pairs()
                .all(|pair| callback.query_pairs().any(|value| value == pair))
        {
            return Err(TrackerError::CallbackRedirect);
        }

        let pairs = callback.query_pairs().collect::<Vec<_>>();
        let mut states = pairs.iter().filter(|(key, _)| key == "state");

        if !states.next().is_some_and(|(_, state)| state == &self.state) || states.next().is_some()
        {
            return Err(TrackerError::CallbackState);
        }
        if pairs.iter().any(|(key, _)| key == "error") {
            return Err(TrackerError::AuthorizationDenied);
        }

        let mut codes = pairs.into_iter().filter(|(key, _)| key == "code");

        let (_, code) = codes.next().ok_or(TrackerError::CallbackCode)?;

        if code.is_empty() || codes.next().is_some() {
            return Err(TrackerError::CallbackCode);
        }

        Ok(code.into_owned())
    }
}

impl DeviceAuthorization {
    fn finish(&mut self, terminal: DeviceTerminal) -> DevicePoll {
        self.terminal = Some(terminal);

        terminal.poll()
    }

    fn slow_down(&mut self) -> Duration {
        self.interval = (self.interval + Duration::from_secs(5)).min(Duration::from_secs(600));
        self.next_poll = deadline(self.interval);

        self.interval
    }
}

impl DeviceTerminal {
    fn poll(self) -> DevicePoll {
        match self {
            Self::Connected => DevicePoll::Connected,
            Self::Denied => DevicePoll::Denied,
            Self::Expired => DevicePoll::Expired,
        }
    }
}

fn deadline(delay: Duration) -> Instant {
    let now = Instant::now();

    now.checked_add(delay)
        .unwrap_or(now + Duration::from_secs(86_400))
}

fn device_status(
    service: TrackerService,
    authorization: &mut DeviceAuthorization,
    response: &FetchResponse,
) -> Result<DevicePoll, TrackerError> {
    let error = decode::<Value>(response)
        .ok()
        .and_then(|body| body.get("error").and_then(Value::as_str).map(str::to_owned));
    let poll = match (service, error.as_deref(), response.status) {
        (_, Some("authorization_pending"), _) | (TrackerService::Trakt, None, 400) => {
            DevicePoll::Pending {
                poll_after: authorization
                    .next_poll
                    .saturating_duration_since(Instant::now()),
            }
        }
        (_, Some("slow_down"), _) => DevicePoll::SlowDown {
            poll_after: authorization.slow_down(),
        },
        (_, Some("access_denied"), _) | (TrackerService::Trakt, None, 409 | 418) => {
            authorization.finish(DeviceTerminal::Denied)
        }
        (_, Some("expired_token" | "device_not_found"), _)
        | (TrackerService::Trakt, None, 404 | 410) => authorization.finish(DeviceTerminal::Expired),
        (_, Some("invalid_client" | "invalid_grant"), _) => return Err(TrackerError::InvalidGrant),
        (_, _, 401) => return Err(TrackerError::Unauthorized),
        (_, _, status) => return Err(TrackerError::Status(status)),
    };

    Ok(poll)
}

#[derive(Deserialize)]
struct DeviceWire {
    device_code: String,
    user_code: String,
    #[serde(alias = "verification_uri")]
    verification_url: Option<String>,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    scope: Option<String>,
}

enum TokenOperation<'a> {
    Device(&'a str),
    Refresh(&'a str),
}

pub(crate) async fn refresh_token(
    http: &ScopedClient,
    config: &ClientConfig,
    refresh_token: String,
) -> Result<OAuthTokens, TrackerError> {
    let (url, body) = token_request(config, TokenOperation::Refresh(&refresh_token))?;

    let response = oauth_post(http, url, body).await?;

    tokens_from(token_reply(response)?, Some(refresh_token))
}

fn token_reply(response: FetchResponse) -> Result<TokenReply, TrackerError> {
    if matches!(response.status, 400 | 401 | 403 | 404) {
        let body = decode::<Value>(&response).ok();

        if matches!(response.status, 401 | 403)
            || body
                .as_ref()
                .and_then(|body| body.get("error"))
                .and_then(Value::as_str)
                .is_some_and(|error| {
                    matches!(error, "invalid_grant" | "invalid_token" | "expired_token")
                })
        {
            return Err(TrackerError::InvalidGrant);
        }
    }

    decode(&check_status(response)?)
}

fn token_request(
    config: &ClientConfig,
    operation: TokenOperation<'_>,
) -> Result<(Url, RequestBody), TrackerError> {
    let client_id = config.client_id(None)?;
    let (grant, key, value) = match operation {
        TokenOperation::Device(code) => (DEVICE_GRANT, "device_code", code),
        TokenOperation::Refresh(token) => ("refresh_token", "refresh_token", token),
    };

    if config.service == TrackerService::Trakt {
        let (grant, key) = if grant == DEVICE_GRANT {
            ("device_code", "code")
        } else {
            (grant, key)
        };
        let mut body = json!({ "grant_type": grant, "client_id": client_id });

        body[key] = json!(value);

        return Ok((config.relay()?, RequestBody::Json(body)));
    }

    let route = match config.service {
        TrackerService::Mal => "token",
        TrackerService::Simkl => "oauth2/token",
        TrackerService::Mdblist => "oauth/token/",
        TrackerService::Trakt => unreachable!(),
    };
    let body = form(&[
        ("grant_type", grant),
        ("client_id", client_id),
        (key, value),
    ]);

    Ok((oauth_path(config, route)?, body))
}

fn oauth_path(config: &ClientConfig, route: &str) -> Result<Url, TrackerError> {
    let mut url = endpoint(&config.oauth_base)?;

    url.path_segments_mut()
        .map_err(|_| TrackerError::EndpointBase)?
        .pop_if_empty()
        .extend(route.split('/'));

    Ok(url)
}

async fn oauth_post(
    http: &ScopedClient,
    url: Url,
    body: RequestBody,
) -> Result<FetchResponse, TrackerError> {
    limit_checked(send(http, url, "POST", Vec::new(), &body).await?)
}

fn tokens_from(
    reply: TokenReply,
    previous_refresh: Option<String>,
) -> Result<OAuthTokens, TrackerError> {
    OAuthTokens::new(
        reply.access_token,
        reply
            .refresh_token
            .filter(|token| !token.trim().is_empty())
            .or(previous_refresh),
        reply.expires_in.map(after_now),
    )
}

fn after_now(seconds: u64) -> Timestamp {
    let millis = seconds.saturating_mul(1000).min(i64::MAX as u64) as i64;

    Timestamp::from_unix_millis(Timestamp::now().unix_millis().saturating_add(millis))
}

fn form(fields: &[(&str, &str)]) -> RequestBody {
    RequestBody::Form(
        fields
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

fn random_hex<const N: usize>() -> Result<String, TrackerError> {
    use std::fmt::Write;

    let mut bytes = [0; N];

    getrandom::fill(&mut bytes).map_err(TrackerError::Entropy)?;

    let mut value = String::with_capacity(N * 2);

    for byte in bytes {
        write!(value, "{byte:02x}").expect("writing to a string cannot fail");
    }

    Ok(value)
}
