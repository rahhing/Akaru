use std::{sync::Arc, time::Duration};

use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::MemorySecretStore;
use akaru_testkit::Server;
use akaru_trackers::{ClientConfig, OAuthTokens, TrackerAccount, TrackerClient, TrackerService};
use akaru_types::ProfileId;
use tokio::time::sleep;

const AN_HOUR: Duration = Duration::from_secs(60 * 60);

pub trait TrackerServer {
    fn config(&self, service: TrackerService) -> ClientConfig;
    fn client(&self, service: TrackerService, account: TrackerAccount) -> TrackerClient;
    fn connected(&self, service: TrackerService) -> TrackerClient;
}

impl TrackerServer for Server {
    fn config(&self, service: TrackerService) -> ClientConfig {
        let mut config = ClientConfig::new(service);

        config.api_base = self.endpoint("api/").to_string();
        config.oauth_base = self.endpoint("oauth/").to_string();
        config.client_id = "fixture-v2".to_owned();
        config.simkl_v1_client_id = "fixture-v1".to_owned();
        config.trakt_relay_url = self.endpoint("relay").to_string();

        config
    }

    fn client(&self, service: TrackerService, account: TrackerAccount) -> TrackerClient {
        TrackerClient::new(
            self.config(service),
            account,
            http(),
            Arc::new(MemorySecretStore::default()),
        )
        .unwrap()
    }

    fn connected(&self, service: TrackerService) -> TrackerClient {
        let client = self.client(service, account("primary"));
        let access = if service == TrackerService::Simkl {
            "simkl_at_fixture"
        } else {
            "fixture-access"
        };

        client
            .install_tokens(OAuthTokens::new(access.to_owned(), None, None).unwrap())
            .unwrap();

        client
    }
}

pub fn account(profile: &str) -> TrackerAccount {
    TrackerAccount::new(ProfileId::new(profile), "fixture-account")
}

async fn move_a_stopped_clock_in_small_steps() {
    loop {
        sleep(Duration::from_millis(1)).await;
    }
}

pub fn http() -> ScopedClient {
    tokio::spawn(move_a_stopped_clock_in_small_steps());

    ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        connect_timeout: AN_HOUR,
        request_timeout: AN_HOUR,
        ..ClientProfile::default()
    })
    .unwrap()
}
