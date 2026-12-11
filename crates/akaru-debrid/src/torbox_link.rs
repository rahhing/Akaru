//! Linking an app to a TorBox account without the user copying their API key.
//!
//! TorBox's device flow (<https://api-docs.torbox.app/docs/authentication>):
//! the app asks for a short code, the user approves it on torbox.app while
//! signed in, and the app polls until TorBox hands back the account's API
//! token. Neither call needs a credential or an app registration.

use std::time::Duration;

use akaru_net::{FetchRequest, RedirectMode, ScopedClient};
use akaru_secrets::SecretValue;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{DebridError, ProviderKind, ResponseIssue, http::map_fetch_error};

pub const TORBOX_API: &str = "https://api.torbox.app/v1/api";

const PROVIDER: ProviderKind = ProviderKind::TorBox;
/// Never poll faster than this, whatever TorBox suggests.
const MIN_INTERVAL: Duration = Duration::from_secs(2);

/// A pending link: show `code` and send the user to `url` to approve it.
#[derive(Clone, Debug)]
pub struct TorBoxLink {
    device_code: String,
    /// The code the user confirms on TorBox's site.
    pub code: String,
    /// Opens the approval page with the code already filled in.
    pub url: String,
    /// A short address to type by hand, such as `tor.box/link`.
    pub short_url: String,
    /// How long to wait between polls.
    pub interval: Duration,
    /// How long the code stays valid from when it was issued.
    pub expires_in: Duration,
}

/// Where a pending link stands.
#[derive(Debug)]
pub enum LinkPoll {
    /// The user has not approved the code yet.
    Pending,
    /// Approved: the account's API token, used like an API key.
    Linked(SecretValue),
    /// The code expired or was already used; start over.
    Expired,
}

/// Asks TorBox for a new link code, labelled with `app` on the approval page.
pub async fn start_torbox_link(
    client: &ScopedClient,
    base: &Url,
    app: &str,
) -> Result<TorBoxLink, DebridError> {
    // TorBox only accepts alphanumeric app names.
    let app: String = app.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut url = endpoint(base, &["user", "auth", "device", "start"]);

    url.query_pairs_mut().append_pair("app", &app);

    let (status, document) = send(client, FetchRequest::get(url.as_str())).await?;

    if !(200..300).contains(&status) || document["success"].as_bool() != Some(true) {
        return Err(rejected(status, &document));
    }

    let start: Start = serde_json::from_value(document["data"].clone()).map_err(|_| invalid())?;

    Ok(TorBoxLink {
        device_code: start.device_code,
        code: start.code,
        url: start.verification_url_complete,
        short_url: start
            .friendly_verification_url
            .trim_start_matches("https://")
            .to_owned(),
        interval: Duration::from_secs(start.interval).max(MIN_INTERVAL),
        expires_in: Duration::from_secs(start.expires_in),
    })
}

/// Checks once whether the user approved `link`.
pub async fn poll_torbox_link(
    client: &ScopedClient,
    base: &Url,
    link: &TorBoxLink,
) -> Result<LinkPoll, DebridError> {
    let url = endpoint(base, &["user", "auth", "device", "token"]);
    let body = json!({ "device_code": link.device_code }).to_string();
    let request = FetchRequest {
        url: url.into(),
        method: "POST".into(),
        headers: vec![
            ("accept".into(), "application/json".into()),
            ("content-type".into(), "application/json".into()),
        ],
        body: Some(body.into_bytes()),
        timeout: None,
        redirect: RedirectMode::Manual,
    };
    let (status, document) = send(client, request).await?;

    if (200..300).contains(&status) && document["success"].as_bool() == Some(true) {
        let token: Token =
            serde_json::from_value(document["data"].clone()).map_err(|_| invalid())?;
        let token = token.access_token.trim();

        if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(invalid());
        }

        return Ok(LinkPoll::Linked(SecretValue::new(
            token.as_bytes().to_vec(),
        )));
    }

    match (status, document["error"].as_str()) {
        (_, Some("DEVICE_CODE_NOT_USED")) => Ok(LinkPoll::Pending),
        (_, Some("DEVICE_CODE_USED" | "ITEM_NOT_FOUND")) | (404, _) => Ok(LinkPoll::Expired),
        (429, _) => Err(DebridError::RateLimited {
            provider: PROVIDER,
            retry_after: Some(link.interval),
        }),
        _ => Err(rejected(status, &document)),
    }
}

#[derive(Deserialize)]
struct Start {
    device_code: String,
    code: String,
    verification_url_complete: String,
    friendly_verification_url: String,
    interval: u64,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

fn endpoint(base: &Url, path: &[&str]) -> Url {
    let mut url = base.clone();

    url.path_segments_mut()
        .expect("TorBox base URL")
        .pop_if_empty()
        .extend(path);
    url
}

async fn send(client: &ScopedClient, request: FetchRequest) -> Result<(u16, Value), DebridError> {
    let response = client
        .fetch(request)
        .await
        .map_err(|error| map_fetch_error(PROVIDER, error))?;
    let document = if response.body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&response.body).map_err(|_| DebridError::InvalidResponse {
            provider: PROVIDER,
            issue: ResponseIssue::InvalidJson,
        })?
    };

    Ok((response.status, document))
}

fn invalid() -> DebridError {
    DebridError::InvalidResponse {
        provider: PROVIDER,
        issue: ResponseIssue::UnexpectedData,
    }
}

fn rejected(status: u16, document: &Value) -> DebridError {
    match status {
        429 => DebridError::RateLimited {
            provider: PROVIDER,
            retry_after: None,
        },
        500.. => DebridError::ProviderOutage {
            provider: PROVIDER,
            retry_after: None,
        },
        _ if document["error"].is_string() => DebridError::Rejected {
            provider: PROVIDER,
            status,
        },
        _ => invalid(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use url::Url;

    use super::{LinkPoll, poll_torbox_link, start_torbox_link};

    /// Serves each `(status, body)` in turn and returns the request lines it saw.
    async fn serve(
        replies: Vec<(u16, &'static str)>,
    ) -> (Url, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base =
            Url::parse(&format!("http://{}/v1/api", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let mut seen = Vec::new();

            for (status, body) in replies {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 4096];

                loop {
                    let read = socket.read(&mut chunk).await.unwrap();

                    request.extend_from_slice(&chunk[..read]);

                    let text = String::from_utf8_lossy(&request);

                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|value| value.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);

                        if request.len() >= end + 4 + length || read == 0 {
                            break;
                        }
                    }
                }

                let text = String::from_utf8_lossy(&request).into_owned();

                seen.push(text);
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }

            seen
        });

        (base, server)
    }

    fn client() -> ScopedClient {
        ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            request_timeout: Duration::from_secs(3),
            ..ClientProfile::default()
        })
        .unwrap()
    }

    const START: &str = r#"{"success":true,"data":{"device_code":"dev-123","code":"231307","interval":5,"expires_in":600,"verification_url":"https://torbox.app/oauth/device?app=Akaru","verification_url_complete":"https://torbox.app/oauth/device?app=Akaru&code=231307","friendly_verification_url":"https://tor.box/link"}}"#;

    #[tokio::test]
    async fn a_link_waits_for_approval_then_returns_the_token() {
        let (base, server) = serve(vec![
            (200, START),
            (
                400,
                r#"{"success":false,"error":"DEVICE_CODE_NOT_USED","detail":"Waiting."}"#,
            ),
            (
                200,
                r#"{"success":true,"data":{"access_token":"tb-token-1","token_type":"Bearer"}}"#,
            ),
        ])
        .await;
        let client = client();
        let link = start_torbox_link(&client, &base, "Akaru!").await.unwrap();

        assert_eq!(link.code, "231307");
        assert_eq!(link.short_url, "tor.box/link");
        assert!(link.url.ends_with("code=231307"));
        assert_eq!(link.interval, Duration::from_secs(5));
        assert_eq!(link.expires_in, Duration::from_secs(600));

        assert!(matches!(
            poll_torbox_link(&client, &base, &link).await.unwrap(),
            LinkPoll::Pending
        ));

        let LinkPoll::Linked(token) = poll_torbox_link(&client, &base, &link).await.unwrap() else {
            panic!("the approved link should return a token");
        };

        assert_eq!(token.expose(), b"tb-token-1");

        let seen = server.await.unwrap();

        assert!(seen[0].starts_with("GET /v1/api/user/auth/device/start?app=Akaru "));
        assert!(seen[1].starts_with("POST /v1/api/user/auth/device/token "));
        assert!(seen[1].ends_with(r#"{"device_code":"dev-123"}"#));
        assert!(
            !seen
                .iter()
                .any(|request| request.to_ascii_lowercase().contains("authorization:"))
        );
    }

    #[tokio::test]
    async fn an_expired_code_reports_expired() {
        let (base, server) = serve(vec![
            (200, START),
            (404, r#"{"success":false,"error":"ITEM_NOT_FOUND"}"#),
        ])
        .await;
        let client = client();
        let link = start_torbox_link(&client, &base, "Akaru").await.unwrap();

        assert!(matches!(
            poll_torbox_link(&client, &base, &link).await.unwrap(),
            LinkPoll::Expired
        ));
        server.await.unwrap();
    }
}
