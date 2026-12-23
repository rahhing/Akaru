use akaru_net::{
    AddressPolicy, ClientProfile, FetchError, FetchRequest, FetchResponse, RedirectMode,
    ScopedClient,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientKind {
    QBittorrent,
    Transmission,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientStatus {
    Missing,
    Transferring,
    Failed,
    Finished(Vec<String>),
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error(
        "enter the torrent app’s address, starting with http:// or https://, without a username or password in it"
    )]
    Endpoint,
    #[error("couldn’t reach the torrent app. Check that it is running")]
    Network(#[source] FetchError),
    #[error("the torrent app didn’t accept the username or password")]
    Authentication,
    #[error("the torrent app answered with an error. Try again")]
    Http(u16),
    #[error("the torrent app didn’t accept the torrent")]
    Rejected,
    #[error("Transmission didn’t answer as expected. Check its address")]
    Session,
    #[error("couldn’t read the torrent app’s answer. Check its address")]
    Decode(#[from] serde_json::Error),
    #[error("this torrent is already saved in another folder")]
    Directory,
}

pub struct ExternalClient {
    kind: ClientKind,
    base: Url,
    http: ScopedClient,
    headers: Vec<(String, String)>,
}

impl ExternalClient {
    pub async fn connect(
        kind: ClientKind,
        endpoint: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, ClientError> {
        let http = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..ClientProfile::default()
        })
        .map_err(ClientError::Network)?;
        Self::with_http(kind, http, endpoint, username, password).await
    }

    pub async fn with_http(
        kind: ClientKind,
        http: ScopedClient,
        endpoint: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, ClientError> {
        let base = Url::parse(endpoint).map_err(|_| ClientError::Endpoint)?;

        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(ClientError::Endpoint);
        }

        let mut client = Self {
            kind,
            base,
            http,
            headers: Vec::new(),
        };

        match kind {
            ClientKind::QBittorrent => {
                client
                    .headers
                    .push(("Referer".into(), client.base.to_string()));
                if !username.is_empty() || !password.is_empty() {
                    let result = client
                        .form(
                            &["api", "v2", "auth", "login"],
                            &[("username", username), ("password", password)],
                        )
                        .await?;

                    if result.text_lossy().trim() != "Ok." {
                        return Err(ClientError::Authentication);
                    }

                    let cookie = result
                        .headers
                        .iter()
                        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
                        .find_map(|(_, value)| {
                            value
                                .split(';')
                                .next()
                                .filter(|value| value.starts_with("SID="))
                        })
                        .ok_or(ClientError::Authentication)?;

                    client.headers.push(("Cookie".into(), cookie.to_owned()));
                }
            }
            ClientKind::Transmission if !username.is_empty() || !password.is_empty() => {
                let plain = Zeroizing::new(format!("{username}:{password}"));

                client.headers.push((
                    "Authorization".into(),
                    format!("Basic {}", STANDARD.encode(plain.as_bytes())),
                ));
            }
            ClientKind::Transmission => {}
        }

        Ok(client)
    }

    pub async fn submit(
        &mut self,
        magnet: &str,
        directory: Option<&str>,
    ) -> Result<(), ClientError> {
        match self.kind {
            ClientKind::QBittorrent => {
                let mut form = vec![("urls", magnet)];

                if let Some(directory) = directory {
                    form.extend([("savepath", directory), ("autoTMM", "false")]);
                }

                let result = self.form(&["api", "v2", "torrents", "add"], &form).await?;

                if result.text_lossy().trim() == "Fails." {
                    return Err(ClientError::Rejected);
                }
            }
            ClientKind::Transmission => {
                let mut args = json!({ "filename": magnet });

                if let Some(directory) = directory {
                    args["download-dir"] = json!(directory);
                }

                self.rpc("torrent-add", args).await?;
            }
        }

        Ok(())
    }

    pub async fn status(
        &mut self,
        hash: &str,
        directory: &str,
    ) -> Result<ClientStatus, ClientError> {
        match self.kind {
            ClientKind::QBittorrent => {
                let list = self
                    .get(&["api", "v2", "torrents", "info"], "hashes", hash)
                    .await?;
                let torrents: Vec<QBitTorrent> = serde_json::from_slice(&list.body)?;
                let Some(torrent) = torrents.into_iter().next() else {
                    return Ok(ClientStatus::Missing);
                };

                check_directory(directory, &torrent.save_path)?;

                if matches!(torrent.state.as_str(), "error" | "missingFiles") {
                    return Ok(ClientStatus::Failed);
                }
                if torrent.progress < 1.0 {
                    return Ok(ClientStatus::Transferring);
                }

                let list = self
                    .get(&["api", "v2", "torrents", "files"], "hash", hash)
                    .await?;
                let files: Vec<QBitFile> = serde_json::from_slice(&list.body)?;

                Ok(ClientStatus::Finished(
                    files
                        .into_iter()
                        .filter(|f| f.priority > 0 && f.progress >= 1.0)
                        .map(|file| file.name)
                        .collect(),
                ))
            }
            ClientKind::Transmission => {
                let result: TransmissionList = serde_json::from_value(self.rpc("torrent-get", json!({
                    "ids": [hash],
                    "fields": ["downloadDir", "error", "metadataPercentComplete", "percentDone", "files"]
                })).await?)?;
                let Some(torrent) = result.torrents.into_iter().next() else {
                    return Ok(ClientStatus::Missing);
                };

                check_directory(directory, &torrent.download_dir)?;

                if torrent.error == 3 {
                    return Ok(ClientStatus::Failed);
                }
                if torrent.metadata_percent_complete < 1.0 || torrent.percent_done < 1.0 {
                    return Ok(ClientStatus::Transferring);
                }

                Ok(ClientStatus::Finished(
                    torrent
                        .files
                        .into_iter()
                        .filter(|f| f.bytes_completed == f.length)
                        .map(|file| file.name)
                        .collect(),
                ))
            }
        }
    }

    async fn get(
        &self,
        path: &[&str],
        key: &str,
        value: &str,
    ) -> Result<FetchResponse, ClientError> {
        let mut url = self.api_url(path)?;

        url.query_pairs_mut().append_pair(key, value);

        self.send(url, "GET", None).await
    }

    async fn rpc(&mut self, method: &str, arguments: Value) -> Result<Value, ClientError> {
        let url = if self.base.path() == "/" {
            self.api_url(&["transmission", "rpc"])?
        } else {
            self.base.clone()
        };
        let body = serde_json::to_vec(&json!({ "method": method, "arguments": arguments }))?;

        let mut response = self
            .send(
                url.clone(),
                "POST",
                Some(("application/json", body.clone())),
            )
            .await?;

        if response.status == 409 {
            let session = response
                .header("x-transmission-session-id")
                .ok_or(ClientError::Session)?;

            self.headers
                .retain(|(name, _)| name != "X-Transmission-Session-Id");
            self.headers
                .push(("X-Transmission-Session-Id".into(), session.into()));

            response = self
                .send(url, "POST", Some(("application/json", body)))
                .await?;
        }

        check_status(&response)?;

        let response: TransmissionResponse = serde_json::from_slice(&response.body)?;

        if response.result != "success" {
            return Err(ClientError::Rejected);
        }

        Ok(response.arguments)
    }

    async fn form(
        &self,
        path: &[&str],
        values: &[(&str, &str)],
    ) -> Result<FetchResponse, ClientError> {
        let url = self.api_url(path)?;
        let body = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(values.iter().copied())
            .finish()
            .into_bytes();

        self.send(
            url,
            "POST",
            Some(("application/x-www-form-urlencoded", body)),
        )
        .await
    }

    fn api_url(&self, path: &[&str]) -> Result<Url, ClientError> {
        let mut url = self.base.clone();

        url.path_segments_mut()
            .map_err(|()| ClientError::Endpoint)?
            .pop_if_empty()
            .extend(path.iter().copied());

        Ok(url)
    }

    async fn send(
        &self,
        url: Url,
        method: &str,
        body: Option<(&str, Vec<u8>)>,
    ) -> Result<FetchResponse, ClientError> {
        let mut headers = self.headers.clone();

        let body = body.map(|(kind, bytes)| {
            headers.push(("Content-Type".into(), kind.into()));

            bytes
        });
        let response = self
            .http
            .fetch(FetchRequest {
                url: url.into(),
                method: method.into(),
                headers,
                body,
                redirect: RedirectMode::Error,
                timeout: None,
            })
            .await
            .map_err(ClientError::Network)?;

        if self.kind != ClientKind::Transmission || response.status != 409 {
            check_status(&response)?;
        }

        Ok(response)
    }
}

fn check_status(response: &FetchResponse) -> Result<(), ClientError> {
    match response.status {
        200..=299 => Ok(()),
        401 | 403 => Err(ClientError::Authentication),
        status => Err(ClientError::Http(status)),
    }
}

fn check_directory(expected: &str, actual: &str) -> Result<(), ClientError> {
    let clean = |path: &str| path.replace('\\', "/").trim_end_matches('/').to_owned();

    if clean(expected) != clean(actual) {
        return Err(ClientError::Directory);
    }

    Ok(())
}

#[derive(Deserialize)]
struct QBitTorrent {
    state: String,
    progress: f64,
    save_path: String,
}

#[derive(Deserialize)]
struct QBitFile {
    name: String,
    priority: u32,
    progress: f64,
}

#[derive(Deserialize)]
struct TransmissionResponse {
    result: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Deserialize)]
struct TransmissionList {
    torrents: Vec<TransmissionTorrent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransmissionTorrent {
    download_dir: String,
    error: u32,
    metadata_percent_complete: f64,
    percent_done: f64,
    files: Vec<TransmissionFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransmissionFile {
    name: String,
    length: u64,
    bytes_completed: u64,
}
