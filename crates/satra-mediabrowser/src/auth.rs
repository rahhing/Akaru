use std::time::Duration;

use satra_servers::{
    ClientIdentity, MediaRequest, ServerError, ServerFeature, ServerHttp, ServerResult, Token,
    decode_json, scalar,
};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use crate::{DiscoveredServer, headers};

pub struct MediaBrowserAuth {
    http: ServerHttp,
    client: ClientIdentity,
}

#[derive(Clone, Debug)]
pub struct Credentials {
    pub user_id: String,
    pub token: Token,
    pub is_administrator: bool,
}

#[derive(Clone)]
pub struct QuickConnect {
    pub code: String,
    secret: Token,
    server: DiscoveredServer,
}

#[derive(Clone, Debug)]
pub enum QuickConnectStatus {
    Pending,
    Approved(Credentials),
    Expired,
}

impl MediaBrowserAuth {
    pub fn new(http: ServerHttp, client: ClientIdentity) -> Self {
        Self { http, client }
    }

    pub async fn sign_in(
        &self,
        server: &DiscoveredServer,
        username: &str,
        password: &str,
    ) -> ServerResult<Credentials> {
        let request = MediaRequest::write("POST", "/Users/AuthenticateByName")
            .body(json!({ "Username": username, "Pw": password }));
        let response = self
            .http
            .authenticated(&server.active, &request, headers(&self.client, None))
            .await?;

        credentials(&decode_json(&response, "MediaBrowser credentials")?)
    }

    pub async fn quick_connect_enabled(&self, server: &DiscoveredServer) -> bool {
        if require_quick_connect(server).is_err() {
            return false;
        }

        self.http
            .authenticated(
                &server.active,
                &MediaRequest::get("/QuickConnect/Enabled"),
                headers(&self.client, None),
            )
            .await
            .is_ok_and(|response| {
                decode_json(&response, "Quick Connect setting").is_ok_and(|value| value == true)
            })
    }

    pub async fn initiate_quick_connect(
        &self,
        server: &DiscoveredServer,
    ) -> ServerResult<QuickConnect> {
        require_quick_connect(server)?;

        let path = "/QuickConnect/Initiate";
        let headers = headers(&self.client, None);

        let response = match self
            .http
            .authenticated(&server.active, &MediaRequest::get(path), headers.clone())
            .await
        {
            Err(ServerError::Status { code: 405 }) => {
                self.http
                    .authenticated(&server.active, &MediaRequest::write("POST", path), headers)
                    .await?
            }
            result => result?,
        };
        let body = decode_json(&response, "Quick Connect initiation")?;
        let invalid = || ServerError::InvalidPayload {
            resource: "Quick Connect initiation",
        };

        Ok(QuickConnect {
            code: scalar(&body["Code"]).ok_or_else(invalid)?,
            secret: Token::new(scalar(&body["Secret"]).ok_or_else(invalid)?),
            server: server.clone(),
        })
    }

    pub async fn check_quick_connect(
        &self,
        challenge: &QuickConnect,
    ) -> ServerResult<QuickConnectStatus> {
        let server = &challenge.server;
        let headers = headers(&self.client, None);
        let request =
            MediaRequest::get("/QuickConnect/Connect").param("secret", challenge.secret.reveal());

        let response = match self
            .http
            .authenticated(&server.active, &request, headers.clone())
            .await
        {
            Err(ServerError::Status { code: 404 }) => return Ok(QuickConnectStatus::Expired),
            result => result?,
        };
        let status = decode_json(&response, "Quick Connect status")?;

        if status["Authenticated"] != true {
            return Ok(QuickConnectStatus::Pending);
        }

        let request = MediaRequest::write("POST", "/Users/AuthenticateWithQuickConnect")
            .body(json!({ "Secret": challenge.secret.reveal() }));
        let response = self
            .http
            .authenticated(&server.active, &request, headers)
            .await?;
        let credentials = credentials(&decode_json(&response, "Quick Connect credentials")?)?;

        Ok(QuickConnectStatus::Approved(credentials))
    }

    pub async fn poll_quick_connect(
        &self,
        challenge: &QuickConnect,
        deadline: Duration,
    ) -> ServerResult<QuickConnectStatus> {
        let poll = async {
            let mut delay = Duration::from_secs(1);

            loop {
                match self.check_quick_connect(challenge).await {
                    Ok(QuickConnectStatus::Pending) => {}
                    Err(error) if error.is_transient_transport() => {}
                    result => return result,
                }

                sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
            }
        };

        timeout(deadline, poll)
            .await
            .unwrap_or(Ok(QuickConnectStatus::Expired))
    }
}

fn require_quick_connect(server: &DiscoveredServer) -> ServerResult<()> {
    let profile = server.dialect.profile(server.identity.version.clone());

    if !profile.supports(ServerFeature::QuickConnect) {
        return Err(ServerError::Unsupported {
            feature: "Quick Connect",
        });
    }

    Ok(())
}

fn credentials(body: &Value) -> ServerResult<Credentials> {
    let invalid = || ServerError::InvalidPayload {
        resource: "MediaBrowser credentials",
    };

    Ok(Credentials {
        user_id: scalar(&body["User"]["Id"]).ok_or_else(invalid)?,
        token: Token::new(scalar(&body["AccessToken"]).ok_or_else(invalid)?),
        is_administrator: body["User"]["Policy"]["IsAdministrator"] == true,
    })
}
