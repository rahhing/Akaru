use std::{
    str,
    sync::Arc,
    time::{Duration, SystemTime},
};

use akaru_net::{FetchError, FetchRequest, FetchResponse, RedirectMode, RetryAfter, ScopedClient};
use akaru_secrets::{SecretId, SecretStore};
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::{Url, form_urlencoded};

use crate::{
    DebridError, ProviderKind, ResponseIssue, TorrentId,
    rate::RateLimit,
    rules::{Code, Refusal, Reply, Rules},
};

pub(crate) struct Http {
    pub(crate) provider: ProviderKind,
    rules: &'static Rules,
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
        let rules = Rules::of(provider);

        Self {
            provider,
            rules,
            client,
            secrets,
            secret_id,
            base,
            limit: RateLimit::new(rules.windows),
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
        self.request(Request {
            query,
            ..Request::new("GET", path)
        })
        .await
    }

    pub(crate) async fn post<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: Body,
    ) -> Result<T, DebridError> {
        self.request(Request {
            body: Some(body),
            ..Request::new("POST", path)
        })
        .await
    }

    pub(crate) async fn request<T: DeserializeOwned>(
        &self,
        request: Request<'_>,
    ) -> Result<T, DebridError> {
        let (_, payload) = self.exchange(request).await?;

        serde_json::from_value(payload).map_err(|_| self.invalid(ResponseIssue::UnexpectedData))
    }

    pub(crate) async fn post_status(&self, path: &[&str], body: Body) -> Result<u16, DebridError> {
        let request = Request {
            body: Some(body),
            ..Request::new("POST", path)
        };
        let (status, _) = self.exchange(request).await?;

        Ok(status)
    }

    async fn exchange(&self, request: Request<'_>) -> Result<(u16, Value), DebridError> {
        let provider = self.provider;
        let Request {
            method,
            path,
            query,
            body,
            key: placement,
            creating,
        } = request;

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

        match placement {
            KeyPlacement::Header => {
                headers.push(("authorization".into(), format!("Bearer {key}")));
            }
            KeyPlacement::Query(name) => {
                url.query_pairs_mut().append_pair(name, key);
            }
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
        let payload = if response.body.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice::<Value>(&response.body)
        };

        let retry_after = retry_after(response);
        let document = payload.as_ref().unwrap_or(&Value::Null);
        let Reply { success, code } = (self.rules.read)(response, document);

        if !response.is_success() || success == Some(false) {
            let refusal = Refusal {
                status: response.status,
                code,
                retry_after,
            };
            let error = refusal.error(self.provider);

            if let DebridError::RateLimited { retry_after, .. } = error {
                self.limit
                    .defer(retry_after.unwrap_or(Duration::from_secs(1)), creating);
            }

            return Err(error);
        }

        let payload = payload.map_err(|_| self.invalid(ResponseIssue::InvalidJson))?;

        if success != Some(true) {
            return Err(self.invalid(ResponseIssue::UnexpectedData));
        }

        Ok((self.rules.data)(payload))
    }

    pub(crate) fn item_error(&self, code: &str) -> DebridError {
        let refusal = Refusal {
            status: 200,
            code: Some(Code::Text(code)),
            retry_after: None,
        };

        refusal.error(self.provider)
    }
}

pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    pub(crate) path: &'a [&'a str],
    pub(crate) query: &'a [(&'a str, &'a str)],
    pub(crate) body: Option<Body>,
    pub(crate) key: KeyPlacement,
    pub(crate) creating: bool,
}

impl<'a> Request<'a> {
    pub(crate) fn new(method: &'a str, path: &'a [&'a str]) -> Self {
        Self {
            method,
            path,
            query: &[],
            body: None,
            key: KeyPlacement::Header,
            creating: false,
        }
    }
}

pub(crate) enum KeyPlacement {
    Header,
    Query(&'static str),
}

fn retry_after(response: &FetchResponse) -> Option<Duration> {
    let retry_after = RetryAfter::parse(response.header("retry-after")?)?;

    Some(retry_after.delay_from(SystemTime::now()))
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
