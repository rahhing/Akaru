use std::{
    str,
    sync::Arc,
    time::{Duration, SystemTime},
};

use akaru_net::{FetchError, FetchRequest, FetchResponse, RedirectMode, ScopedClient};
use akaru_secrets::{SecretId, SecretStore};
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::{Url, form_urlencoded};

use crate::{DebridError, ProviderKind, ResponseIssue, TorrentId, rate::RateLimit};

pub(crate) struct Http {
    pub(crate) provider: ProviderKind,
    client: ScopedClient,
    secrets: Arc<dyn SecretStore>,
    secret_id: SecretId,
    base: Url,
    limit: RateLimit,
}

impl Http {
    pub(crate) fn new(
        provider: ProviderKind,
        client: ScopedClient,
        secrets: Arc<dyn SecretStore>,
        secret_id: SecretId,
        base: Url,
    ) -> Self {
        Self {
            provider,
            client,
            secrets,
            secret_id,
            base,
            limit: RateLimit::new(provider),
        }
    }

    pub(crate) fn invalid(&self, issue: ResponseIssue) -> DebridError {
        DebridError::InvalidResponse {
            provider: self.provider,
            issue,
        }
    }

    pub(crate) fn torrent_id(&self, value: impl Into<String>) -> Result<TorrentId, DebridError> {
        TorrentId::new(self.provider, value)
            .map_err(|_| self.invalid(ResponseIssue::InvalidTorrentId))
    }

    pub(crate) fn check_id(&self, id: &TorrentId, returned: &str) -> Result<(), DebridError> {
        if id.as_str() != returned {
            return Err(self.invalid(ResponseIssue::MismatchedTorrentId));
        }

        Ok(())
    }

    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, DebridError> {
        self.request("GET", path, query, None).await
    }

    pub(crate) async fn post<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: Body,
    ) -> Result<T, DebridError> {
        self.request("POST", path, &[], Some(body)).await
    }

    pub(crate) async fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<Body>,
    ) -> Result<T, DebridError> {
        let (_, payload) = self.exchange(method, path, query, body).await?;

        serde_json::from_value(payload).map_err(|_| self.invalid(ResponseIssue::UnexpectedData))
    }

    pub(crate) async fn post_status(&self, path: &[&str], body: Body) -> Result<u16, DebridError> {
        let (status, _) = self.exchange("POST", path, &[], Some(body)).await?;

        Ok(status)
    }

    async fn exchange(
        &self,
        method: &str,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<Body>,
    ) -> Result<(u16, Value), DebridError> {
        let provider = self.provider;
        let creating = provider == ProviderKind::TorBox && path == ["torrents", "createtorrent"];

        self.limit.acquire(creating).await;

        let mut url = self.base.clone();

        url.path_segments_mut()
            .expect("HTTP base URL")
            .pop_if_empty()
            .extend(path);

        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }

        let secret = self
            .secrets
            .get(&self.secret_id)
            .map_err(|source| DebridError::SecretStore { provider, source })?
            .ok_or(DebridError::MissingCredential { provider })?;
        let key = str::from_utf8(secret.expose())
            .map_err(|_| DebridError::InvalidCredential { provider })?
            .trim();

        if key.is_empty() {
            return Err(DebridError::MissingCredential { provider });
        }

        if !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(DebridError::InvalidCredential { provider });
        }

        let mut headers = vec![("accept".into(), "application/json".into())];

        if provider == ProviderKind::TorBox && path == ["torrents", "requestdl"] {
            url.query_pairs_mut().append_pair("token", key);
        } else {
            headers.push(("authorization".into(), format!("Bearer {key}")));
        }

        let response = self
            .client
            .fetch(FetchRequest {
                url: url.into(),
                method: method.into(),
                body: body.map(|body| {
                    headers.push(("content-type".into(), body.content_type));
                    body.bytes
                }),
                headers,
                redirect: RedirectMode::Manual,
                timeout: None,
            })
            .await
            .map_err(|error| map_fetch_error(provider, error))?;

        let payload = self.read_response(&response, creating)?;

        Ok((response.status, payload))
    }

    fn read_response(
        &self,
        response: &FetchResponse,
        creating: bool,
    ) -> Result<Value, DebridError> {
        let mut payload = if response.body.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice::<Value>(&response.body)
        };

        let retry_after = retry_after(response);
        let document = payload.as_ref().unwrap_or(&Value::Null);
        let code = match self.provider {
            ProviderKind::TorBox => document["error"].as_str().map(Code::Text),
            ProviderKind::RealDebrid => document["error_code"].as_i64().map(Code::Number),
            ProviderKind::AllDebrid => document["error"]["code"].as_str().map(Code::Text),
            ProviderKind::Premiumize => document["code"].as_str().map(Code::Text),
        };
        let success = match self.provider {
            ProviderKind::TorBox => document["success"].as_bool(),
            ProviderKind::RealDebrid => Some(response.is_success()),
            ProviderKind::AllDebrid | ProviderKind::Premiumize => {
                match document["status"].as_str() {
                    Some("success") => Some(true),
                    Some("error") => Some(false),
                    _ => None,
                }
            }
        };

        if !response.is_success() || success == Some(false) {
            let error = service_error(self.provider, response.status, code, retry_after);

            if let DebridError::RateLimited { retry_after, .. } = error {
                self.limit
                    .defer(retry_after.unwrap_or(Duration::from_secs(1)), creating);
            }

            return Err(error);
        }

        let payload = payload
            .as_mut()
            .map_err(|_| self.invalid(ResponseIssue::InvalidJson))?;

        if success != Some(true) {
            return Err(self.invalid(ResponseIssue::UnexpectedData));
        }

        Ok(match self.provider {
            ProviderKind::TorBox | ProviderKind::AllDebrid => payload["data"].take(),
            ProviderKind::RealDebrid | ProviderKind::Premiumize => payload.take(),
        })
    }

    pub(crate) fn item_error(&self, code: &str) -> DebridError {
        service_error(self.provider, 200, Some(Code::Text(code)), None)
    }
}

enum Code<'a> {
    Number(i64),
    Text(&'a str),
}

fn service_error(
    provider: ProviderKind,
    status: u16,
    code: Option<Code<'_>>,
    retry_after: Option<Duration>,
) -> DebridError {
    use Code::{Number, Text};
    use DebridError::{
        Authentication, DuplicateTransfer, NotCached, NotFound, PermissionDenied, ProviderOutage,
        Quota, RateLimited, Redirect, Rejected, UnsupportedFile,
    };

    match (provider, code) {
        (ProviderKind::TorBox, Some(Text("NO_AUTH" | "BAD_TOKEN" | "AUTH_ERROR")))
        | (ProviderKind::RealDebrid, Some(Number(8 | 10..=13)))
        | (ProviderKind::AllDebrid, Some(Text("AUTH_MISSING_APIKEY" | "AUTH_BAD_APIKEY")))
        | (ProviderKind::Premiumize, Some(Text("authentication_failed"))) => {
            Authentication { provider }
        }

        (ProviderKind::RealDebrid, Some(Number(9 | 14 | 15 | 20 | 22)))
        | (
            ProviderKind::AllDebrid,
            Some(Text("AUTH_BLOCKED" | "AUTH_USER_BANNED" | "MAGNET_MUST_BE_PREMIUM")),
        )
        | (ProviderKind::Premiumize, Some(Text("permission_denied"))) => {
            PermissionDenied { provider }
        }

        (
            ProviderKind::TorBox,
            Some(Text(
                "MONTHLY_LIMIT"
                | "COOLDOWN_LIMIT"
                | "ACTIVE_LIMIT"
                | "DOWNLOAD_TOO_LARGE"
                | "DOWNLOAD_LIMIT_REACHED"
                | "DAILY_BANDWIDTH_LIMIT_EXCEEDED"
                | "AIRLOCK_LIMIT_REACHED",
            )),
        )
        | (ProviderKind::RealDebrid, Some(Number(18 | 21 | 23 | 29 | 36)))
        | (
            ProviderKind::AllDebrid,
            Some(Text(
                "LINK_TOO_MANY_DOWNLOADS"
                | "LINK_HOST_LIMIT_REACHED"
                | "FREE_TRIAL_LIMIT_REACHED"
                | "MAGNET_TOO_MANY_ACTIVE"
                | "MAGNET_TOO_MANY"
                | "MAGNET_TOO_LARGE",
            )),
        )
        | (
            ProviderKind::Premiumize,
            Some(Text("service_limit_reached" | "account_limit_reached")),
        ) => Quota { provider },

        (ProviderKind::TorBox, Some(Text("DOWNLOAD_NOT_CACHED"))) => NotCached { provider },

        (ProviderKind::TorBox, Some(Text("BOZO_TORRENT" | "BOZO_FILE" | "UNSUPPORTED_SITE")))
        | (ProviderKind::RealDebrid, Some(Number(16 | 26 | 28 | 30 | 35)))
        | (
            ProviderKind::AllDebrid,
            Some(Text("MAGNET_INVALID_FILE" | "LINK_NOT_SUPPORTED" | "LINK_HOST_NOT_SUPPORTED")),
        )
        | (ProviderKind::Premiumize, Some(Text("service_unsupported"))) => {
            UnsupportedFile { provider }
        }

        (ProviderKind::TorBox, Some(Text("ITEM_NOT_FOUND")))
        | (ProviderKind::RealDebrid, Some(Number(7 | 24)))
        | (ProviderKind::AllDebrid, Some(Text("MAGNET_INVALID_ID" | "LINK_DOWN")))
        | (ProviderKind::Premiumize, Some(Text("not_found"))) => NotFound { provider },

        (ProviderKind::TorBox, Some(Text("DUPLICATE_ITEM")))
        | (ProviderKind::RealDebrid, Some(Number(33))) => DuplicateTransfer { provider },

        (ProviderKind::TorBox, Some(Text("RATE_LIMIT_EXCEEDED")))
        | (ProviderKind::RealDebrid, Some(Number(5 | 34)))
        | (ProviderKind::Premiumize, Some(Text("rate_limit_reached"))) => RateLimited {
            provider,
            retry_after,
        },

        (ProviderKind::RealDebrid, Some(Number(-1 | 6 | 17 | 19 | 25)))
        | (
            ProviderKind::AllDebrid,
            Some(Text(
                "MAGNET_NO_SERVER"
                | "LINK_HOST_UNAVAILABLE"
                | "LINK_TEMPORARY_UNAVAILABLE"
                | "LINK_HOST_FULL",
            )),
        )
        | (
            ProviderKind::Premiumize,
            Some(Text("service_down" | "transient_error" | "link_generation_failed")),
        ) => ProviderOutage {
            provider,
            retry_after,
        },

        _ => match status {
            301 | 302 | 303 | 307 | 308 => Redirect { provider },
            401 => Authentication { provider },
            402 => Quota { provider },
            403 => PermissionDenied { provider },
            404 => NotFound { provider },
            429 => RateLimited {
                provider,
                retry_after,
            },
            503 if provider == ProviderKind::AllDebrid && retry_after.is_some() => RateLimited {
                provider,
                retry_after,
            },
            500..=599 => ProviderOutage {
                provider,
                retry_after,
            },
            _ => Rejected { provider, status },
        },
    }
}

fn retry_after(response: &FetchResponse) -> Option<Duration> {
    let value = response.header("retry-after")?.trim();

    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }

    let date = httpdate::parse_http_date(value).ok()?;

    Some(date.duration_since(SystemTime::now()).unwrap_or_default())
}

pub(crate) fn map_fetch_error(provider: ProviderKind, error: FetchError) -> DebridError {
    match error {
        FetchError::Timeout { .. } => DebridError::RequestTimeout { provider },
        FetchError::Transport { .. } => DebridError::Network { provider },
        FetchError::RedirectRejected { .. } => DebridError::Redirect { provider },
        FetchError::InvalidHeader { .. } => DebridError::InvalidCredential { provider },
        FetchError::BodyTooLarge { limit } => DebridError::ResponseTooLarge { provider, limit },
        _ => DebridError::RequestRejected { provider },
    }
}

pub(crate) struct Body {
    content_type: String,
    bytes: Vec<u8>,
}

impl Body {
    pub(crate) fn form(
        fields: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
    ) -> Self {
        let value = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();

        Self::raw("application/x-www-form-urlencoded", value.into_bytes())
    }

    pub(crate) fn raw(content_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            content_type: content_type.into(),
            bytes,
        }
    }

    pub(crate) fn multipart(fields: &[Part<'_>]) -> Self {
        let boundary = format!("akaru-{:032x}", fastrand::u128(..));
        let mut bytes = Vec::new();

        for field in fields {
            let (name, filename, content) = match *field {
                Part::Field(name, value) => (name, "", value.as_bytes()),
                Part::File(name, bytes) => (
                    name,
                    "; filename=\"upload.torrent\"\r\nContent-Type: application/x-bittorrent",
                    bytes,
                ),
            };

            bytes.extend_from_slice(format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"{filename}\r\n\r\n"
            ).as_bytes());
            bytes.extend_from_slice(content);
            bytes.extend_from_slice(b"\r\n");
        }

        bytes.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

        Self {
            content_type: format!("multipart/form-data; boundary={boundary}"),
            bytes,
        }
    }
}

pub(crate) enum Part<'a> {
    Field(&'static str, &'a str),
    File(&'static str, &'a [u8]),
}

#[cfg(test)]
mod tests;
