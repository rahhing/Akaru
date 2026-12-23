use akaru_net::FetchError;
use akaru_testkit::{
    Server,
    contract::{ApiFailure, TrackerSample, TrackerSession, check_tracker},
};
use akaru_trackers::{MalTracker, OAuthTokens, TrackerClient, TrackerError, TrackerService};
use akaru_types::MalId;

use crate::support::{TrackerServer, account};

struct Session(TrackerClient);

impl TrackerSession for Session {
    async fn read(&self) -> Result<(), ApiFailure> {
        let service = self.0.service();
        let result = if service == TrackerService::Mal {
            MalTracker::new(self.0.clone())
                .unwrap()
                .list_entry(MalId::new(9))
                .await
                .map(drop)
        } else {
            self.0.account_history_totals().await.map(drop)
        };

        result.map_err(|error| match error {
            TrackerError::Unauthorized => ApiFailure::Rejected,
            TrackerError::RateLimited { retry_after } => ApiFailure::RateLimited { retry_after },
            TrackerError::Fetch(FetchError::RedirectRejected { .. }) => ApiFailure::Redirected,
            other => panic!("{service} returned {other:?}"),
        })
    }

    fn disconnect(&self) {
        self.0.disconnect().unwrap();
    }
}

async fn check(service: TrackerService, sample: TrackerSample) {
    check_tracker(&sample, |server: &Server| {
        let client = server.client(service, account("contract"));
        let tokens =
            OAuthTokens::new(sample.access.to_owned(), Some("refresh".to_owned()), None).unwrap();

        client.install_tokens(tokens).unwrap();

        Session(client)
    })
    .await;
}

#[tokio::test]
async fn mal_meets_the_tracker_contract() {
    check(
        TrackerService::Mal,
        TrackerSample {
            access: "contract-access",
            token_path: "/oauth/token",
        },
    )
    .await;
}

#[tokio::test]
async fn trakt_meets_the_tracker_contract() {
    check(
        TrackerService::Trakt,
        TrackerSample {
            access: "contract-access",
            token_path: "/relay",
        },
    )
    .await;
}

#[tokio::test]
async fn simkl_meets_the_tracker_contract() {
    check(
        TrackerService::Simkl,
        TrackerSample {
            access: "simkl_at_contract",
            token_path: "/oauth/oauth2/token",
        },
    )
    .await;
}

#[tokio::test]
async fn mdblist_meets_the_tracker_contract() {
    check(
        TrackerService::Mdblist,
        TrackerSample {
            access: "contract-access",
            token_path: "/oauth/oauth/token/",
        },
    )
    .await;
}
