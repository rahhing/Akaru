#[cfg(test)]
mod tests;

use akaru_autodl::{ClientError, ClientKind, ExternalClient};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::{SecretId, SecretValue};
use url::Url;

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

pub(crate) fn client_secret(
    profile: &ProfileId,
    client: TorrentClient,
) -> Result<SecretId, StreamingError> {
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

async fn qbittorrent(
    http: &ScopedClient,
    base: &Url,
    username: &str,
    password: &str,
    magnet: &str,
) -> Result<(), StreamingError> {
    submit(
        ExternalClient::with_http(
            ClientKind::QBittorrent,
            http.clone(),
            base.as_str(),
            username,
            password,
        )
        .await,
        magnet,
    )
    .await
}

async fn transmission(
    http: &ScopedClient,
    base: Url,
    username: &str,
    password: &str,
    magnet: &str,
) -> Result<(), StreamingError> {
    submit(
        ExternalClient::with_http(
            ClientKind::Transmission,
            http.clone(),
            base.as_str(),
            username,
            password,
        )
        .await,
        magnet,
    )
    .await
}

async fn submit(
    client: Result<ExternalClient, ClientError>,
    magnet: &str,
) -> Result<(), StreamingError> {
    async { client?.submit(magnet, None).await }
        .await
        .map_err(|error| match error {
            ClientError::Endpoint => StreamingError::TorrentClientUrl,
            ClientError::Network(error) => StreamingError::Network(error),
            ClientError::Authentication => StreamingError::TorrentClientAuthentication,
            ClientError::Http(status) => StreamingError::TorrentClientHttp(status),
            ClientError::Session => StreamingError::TransmissionSession,
            ClientError::Decode(error) => StreamingError::TorrentClientResponse(error),
            ClientError::Rejected | ClientError::Directory => {
                StreamingError::TorrentClientSubmission
            }
        })
}
