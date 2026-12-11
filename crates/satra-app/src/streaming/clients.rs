#[cfg(test)]
mod tests;

use base64::{Engine, engine::general_purpose::STANDARD};
use satra_net::{
    AddressPolicy, ClientProfile, FetchRequest, FetchResponse, RedirectMode, ScopedClient,
};
use satra_secrets::{SecretId, SecretValue};
use serde::Deserialize;
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

use crate::{
    App, ProfileId,
    streaming::{StreamingError, TorrentClient, TorrentClientEndpoint, TorrentRelease, web_url},
};

impl App {
    pub async fn configure_torrent_client(
        &self,
        client: TorrentClient,
        endpoint: TorrentClientEndpoint,
        password: Option<SecretValue>,
    ) -> Result<(), StreamingError> {
        let url = client_url(&endpoint.url)?;
        let profile = self.streaming_profile()?;
        let secret = client_secret(&profile, client)?;
        let endpoint = TorrentClientEndpoint {
            url: url.to_string(),
            ..endpoint
        };

        if let Some(password) = password {
            self.streaming.secrets.set(&secret, &password)?;
        }

        self.scope
            .update_settings(profile, move |mut settings| {
                match client {
                    TorrentClient::QBittorrent => settings.streaming.qbittorrent = Some(endpoint),
                    TorrentClient::Transmission => settings.streaming.transmission = Some(endpoint),
                    TorrentClient::BuiltIn => {}
                }
                settings.streaming.torrent_client = client;

                settings
            })
            .await?;

        Ok(())
    }

    pub async fn submit_magnet(&self, magnet: &str) -> Result<(), StreamingError> {
        let magnet = super::torrents::valid_magnet(magnet.trim()).ok_or(StreamingError::Magnet)?;
        let client = self.settings()?.streaming.torrent_client;

        if client == TorrentClient::BuiltIn {
            return Err(StreamingError::MagnetRequiresExternalClient);
        }

        self.submit_external_link(client, async { Ok(magnet) })
            .await
    }

    pub(super) async fn submit_external_torrent(
        &self,
        client: TorrentClient,
        release: &TorrentRelease,
    ) -> Result<(), StreamingError> {
        self.submit_external_link(client, self.torrent_magnet(release))
            .await
    }

    async fn submit_external_link(
        &self,
        client: TorrentClient,
        magnet: impl Future<Output = Result<String, StreamingError>>,
    ) -> Result<(), StreamingError> {
        self.ensure_streaming_online()?;

        let profile = self.streaming_profile()?;
        let secret = client_secret(&profile, client)?;
        let settings = self.settings()?.streaming;
        let endpoint = match client {
            TorrentClient::QBittorrent => settings.qbittorrent,
            TorrentClient::Transmission => settings.transmission,
            TorrentClient::BuiltIn => None,
        }
        .ok_or(StreamingError::TorrentClientMissing)?;
        let base = client_url(&endpoint.url)?;
        let password = self.streaming.secrets.get(&secret)?;
        let password = password
            .as_ref()
            .map(|secret| {
                std::str::from_utf8(secret.expose())
                    .map_err(|_| StreamingError::TorrentClientAuthentication)
            })
            .transpose()?
            .unwrap_or_default();
        let http = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..ClientProfile::default()
        })
        .map_err(StreamingError::Network)?;
        let magnet = magnet.await?;

        self.ensure_streaming_profile(&profile)?;

        match client {
            TorrentClient::QBittorrent => {
                qbittorrent(&http, &base, &endpoint.username, password, &magnet).await
            }
            TorrentClient::Transmission => {
                transmission(&http, base, &endpoint.username, password, &magnet).await
            }
            TorrentClient::BuiltIn => Err(StreamingError::TorrentClientMissing),
        }
    }
}

fn client_secret(profile: &ProfileId, client: TorrentClient) -> Result<SecretId, StreamingError> {
    let name = match client {
        TorrentClient::QBittorrent => "qbittorrent",
        TorrentClient::Transmission => "transmission",
        TorrentClient::BuiltIn => return Err(StreamingError::TorrentClientMissing),
    };

    Ok(SecretId::new(format!(
        "streaming/{}/client/{name}",
        profile.as_str()
    ))?)
}

fn client_url(value: &str) -> Result<Url, StreamingError> {
    web_url(value.trim())
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .ok_or(StreamingError::TorrentClientUrl)
}

fn api_url(base: &Url, path: &[&str]) -> Result<Url, StreamingError> {
    let mut url = base.clone();

    url.path_segments_mut()
        .map_err(|()| StreamingError::TorrentClientUrl)?
        .pop_if_empty()
        .extend(path.iter().copied());

    Ok(url)
}

async fn qbittorrent(
    http: &ScopedClient,
    base: &Url,
    username: &str,
    password: &str,
    magnet: &str,
) -> Result<(), StreamingError> {
    let mut headers = vec![("Referer".to_owned(), base.to_string())];

    if !username.is_empty() || !password.is_empty() {
        let login = api_url(base, &["api", "v2", "auth", "login"])?;
        let result = post(
            http,
            &login,
            headers.clone(),
            "application/x-www-form-urlencoded",
            form(&[("username", username), ("password", password)]),
        )
        .await?;

        if !result.is_success() || result.text_lossy().trim() != "Ok." {
            return Err(StreamingError::TorrentClientAuthentication);
        }

        let cookie = result
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            .find_map(|(_, value)| {
                value
                    .split(';')
                    .next()
                    .filter(|item| item.starts_with("SID="))
            })
            .ok_or(StreamingError::TorrentClientAuthentication)?;

        headers.push(("Cookie".to_owned(), cookie.to_owned()));
    }

    let add = api_url(base, &["api", "v2", "torrents", "add"])?;
    let result = post(
        http,
        &add,
        headers,
        "application/x-www-form-urlencoded",
        form(&[("urls", magnet)]),
    )
    .await?;

    check_status(&result)?;

    if result.text_lossy().trim() == "Fails." {
        return Err(StreamingError::TorrentClientSubmission);
    }

    Ok(())
}

#[derive(Deserialize)]
struct TransmissionResponse {
    result: String,
}

async fn transmission(
    http: &ScopedClient,
    base: Url,
    username: &str,
    password: &str,
    magnet: &str,
) -> Result<(), StreamingError> {
    let endpoint = if base.path() == "/" {
        api_url(&base, &["transmission", "rpc"])?
    } else {
        base
    };
    let mut headers = Vec::new();

    if !username.is_empty() || !password.is_empty() {
        let credentials = Zeroizing::new(format!("{username}:{password}"));

        headers.push((
            "Authorization".to_owned(),
            format!("Basic {}", STANDARD.encode(credentials.as_bytes())),
        ));
    }

    let body = serde_json::json!({
        "method": "torrent-add",
        "arguments": { "filename": magnet },
    })
    .to_string()
    .into_bytes();
    let mut result = post(
        http,
        &endpoint,
        headers.clone(),
        "application/json",
        body.clone(),
    )
    .await?;

    if result.status == 409 {
        let session = result
            .header("x-transmission-session-id")
            .ok_or(StreamingError::TransmissionSession)?;

        headers.push(("X-Transmission-Session-Id".to_owned(), session.to_owned()));
        result = post(http, &endpoint, headers, "application/json", body).await?;
    }

    check_status(&result)?;

    let reply: TransmissionResponse =
        serde_json::from_slice(&result.body).map_err(StreamingError::TorrentClientResponse)?;

    if reply.result == "success" {
        Ok(())
    } else {
        Err(StreamingError::TorrentClientSubmission)
    }
}

async fn post(
    http: &ScopedClient,
    url: &Url,
    mut headers: Vec<(String, String)>,
    content_type: &str,
    body: Vec<u8>,
) -> Result<FetchResponse, StreamingError> {
    headers.push(("Content-Type".to_owned(), content_type.to_owned()));

    http.fetch(FetchRequest {
        url: url.to_string(),
        method: "POST".to_owned(),
        headers,
        body: Some(body),
        redirect: RedirectMode::Error,
        timeout: None,
    })
    .await
    .map_err(StreamingError::Network)
}

fn form(values: &[(&str, &str)]) -> Vec<u8> {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(values.iter().copied())
        .finish()
        .into_bytes()
}

fn check_status(response: &FetchResponse) -> Result<(), StreamingError> {
    match response.status {
        200..=299 => Ok(()),
        401 | 403 => Err(StreamingError::TorrentClientAuthentication),
        status => Err(StreamingError::TorrentClientHttp(status)),
    }
}
