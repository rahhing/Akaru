use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use akaru_mediabrowser::{
    Credentials, Dialect, DiscoveredServer, MediaBrowserClient, QuickConnect, QuickConnectStatus,
    discover_inputs,
};
use akaru_plex::{PlexPin, PlexPinStatus, PlexResource};
use akaru_servers::Token;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{
    Media, Services,
    model::{MediaBrowserKind, MediaError, ServerResource, ServerSummary, SignInId, SignInState},
    plex_discover::plex_discover_secret,
    profile::MediaProfile,
    vault::saved_server,
};
use crate::{SecretValue, ServerId};

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_SIGN_INS: usize = 8;

enum Flow {
    Plex(PlexPin),
    PlexClaimed(Token),
    Resources(Vec<PlexResource>, Token),
    QuickConnect(Box<(DiscoveredServer, QuickConnect)>),
    QuickConnectApproved(Box<(DiscoveredServer, Credentials)>),
}

struct Challenge {
    expires: Instant,
    flow: Flow,
}

#[derive(Default)]
pub(super) struct SignIns(HashMap<SignInId, Challenge>);

impl SignIns {
    fn prune(&mut self) {
        let now = Instant::now();

        self.0.retain(|_, entry| entry.expires > now);
    }

    fn check_capacity(&mut self) -> Result<(), MediaError> {
        self.prune();

        if self.0.len() >= MAX_SIGN_INS {
            return Err(MediaError::TooManySignIns);
        }

        Ok(())
    }

    fn add(&mut self, flow: Flow) -> SignInId {
        let id = SignInId(Uuid::new_v4().to_string());
        let expires = Instant::now() + SIGN_IN_TIMEOUT;

        self.0.insert(id.clone(), Challenge { expires, flow });

        id
    }
}

impl MediaProfile {
    pub(crate) async fn start_plex(&self, media: &Media) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.check_capacity()?;

        let services = media.services(&self.scope).await?;
        let pin = services.plex.create_pin().await?;
        let code = pin.code.clone();

        let url = services.plex.sign_in_url(&pin).into();
        let id = flows.add(Flow::Plex(pin));

        Ok(SignInState::PlexPin { id, code, url })
    }

    pub(crate) async fn start_quick_connect(
        &self,
        media: &Media,
        addresses: Vec<String>,
        allow_lan_http: bool,
    ) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.check_capacity()?;

        let services = media.services(&self.scope).await?;
        let discovery =
            discover_browser(services, Dialect::Jellyfin, &addresses, allow_lan_http).await?;

        let challenge = services
            .media_browser
            .initiate_quick_connect(&discovery)
            .await?;
        let code = challenge.code.clone();
        let id = flows.add(Flow::QuickConnect(Box::new((discovery, challenge))));

        Ok(SignInState::QuickConnectCode { id, code })
    }

    pub(crate) async fn poll(
        &self,
        media: &Media,
        id: SignInId,
    ) -> Result<SignInState, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.prune();

        let Some(challenge) = flows.0.get_mut(&id) else {
            return Ok(SignInState::Expired { id });
        };
        let services = media.services(&self.scope).await?;

        match &challenge.flow {
            Flow::Plex(pin) => match services.plex.check_pin(pin).await? {
                PlexPinStatus::Pending => return Ok(SignInState::Pending { id }),
                PlexPinStatus::Expired => {
                    flows.0.remove(&id);

                    return Ok(SignInState::Expired { id });
                }
                PlexPinStatus::Claimed(token) => challenge.flow = Flow::PlexClaimed(token),
            },
            Flow::QuickConnect(flow) => {
                match services.media_browser.check_quick_connect(&flow.1).await? {
                    QuickConnectStatus::Pending => return Ok(SignInState::Pending { id }),
                    QuickConnectStatus::Expired => {
                        flows.0.remove(&id);

                        return Ok(SignInState::Expired { id });
                    }
                    QuickConnectStatus::Approved(credentials) => {
                        challenge.flow =
                            Flow::QuickConnectApproved(Box::new((flow.0.clone(), credentials)));
                    }
                }
            }
            _ => {}
        }

        if let Flow::PlexClaimed(token) = &challenge.flow {
            let resources = services.plex.resources(token).await?;

            challenge.flow = Flow::Resources(resources, token.clone());
        }

        match &challenge.flow {
            Flow::Resources(resources, _) => Ok(SignInState::ChoosePlexServer {
                id,
                resources: resource_summaries(resources),
            }),
            Flow::QuickConnectApproved(flow) => {
                let server = self
                    .connect_browser(media, services, flow.0.clone(), flow.1.clone())
                    .await?;

                flows.0.remove(&id);

                Ok(SignInState::Connected { server })
            }
            _ => Ok(SignInState::Pending { id }),
        }
    }

    pub(crate) async fn cancel(&self, id: SignInId) -> bool {
        self.flows.lock().await.0.remove(&id).is_some()
    }

    pub(crate) async fn select_plex(
        &self,
        media: &Media,
        id: SignInId,
        server: ServerId,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let mut flows = self.flows.lock().await;

        flows.prune();

        let challenge = flows
            .0
            .get(&id)
            .ok_or_else(|| MediaError::SignInExpired(id.clone()))?;
        let Flow::Resources(resources, account_token) = &challenge.flow else {
            return Err(MediaError::AuthorizationRequired(id));
        };
        let resource = resources
            .iter()
            .find(|resource| resource.id == server)
            .ok_or_else(|| MediaError::ResourceUnavailable(server.clone()))?;
        let services = media.services(&self.scope).await?;

        let client = services.plex.connect(resource, allow_lan_http).await?;
        let row = saved_server(
            server,
            resource.name.clone(),
            &client,
            None,
            client.candidates(),
        );

        let summary = self
            .persist(media, row, Arc::new(client), resource.token.clone())
            .await?;
        let reference = plex_discover_secret(&self.profile.profile().id)?;
        let value = SecretValue::new(account_token.reveal().as_bytes().to_vec());

        let _ = media.vault.secrets.set(&reference, &value);

        flows.0.remove(&id);

        Ok(summary)
    }

    pub(crate) async fn password(
        &self,
        media: &Media,
        kind: MediaBrowserKind,
        addresses: Vec<String>,
        username: String,
        password: Zeroizing<String>,
        allow_lan_http: bool,
    ) -> Result<ServerSummary, MediaError> {
        let services = media.services(&self.scope).await?;
        let discovery = discover_browser(services, kind.into(), &addresses, allow_lan_http).await?;

        let credentials = services
            .media_browser
            .sign_in(&discovery, &username, &password)
            .await?;

        self.connect_browser(media, services, discovery, credentials)
            .await
    }

    async fn connect_browser(
        &self,
        media: &Media,
        services: &Services,
        discovery: DiscoveredServer,
        credentials: Credentials,
    ) -> Result<ServerSummary, MediaError> {
        let id = discovery.identity().id.clone();
        let name = discovery
            .identity()
            .name
            .clone()
            .unwrap_or_else(|| id.to_string());
        let user = credentials.user_id.clone();
        let token = credentials.token.clone();
        let client = MediaBrowserClient::from_discovery(
            services.http.clone(),
            services.identity.clone(),
            discovery,
            credentials,
        )?;

        let row = saved_server(id, name, &client, Some(user), client.candidates());

        self.persist(media, row, Arc::new(client), token).await
    }
}

async fn discover_browser(
    services: &Services,
    dialect: Dialect,
    addresses: &[String],
    allow_lan_http: bool,
) -> Result<DiscoveredServer, MediaError> {
    let addresses = addresses.iter().map(String::as_str).collect::<Vec<_>>();

    Ok(discover_inputs(&services.http, dialect, &addresses, allow_lan_http, None).await?)
}

fn resource_summaries(resources: &[PlexResource]) -> Vec<ServerResource> {
    resources
        .iter()
        .map(|resource| ServerResource {
            id: resource.id.clone(),
            name: resource.name.clone(),
            owned: resource.owned,
        })
        .collect()
}
