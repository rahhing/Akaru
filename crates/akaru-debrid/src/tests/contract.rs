use std::sync::Arc;

use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use akaru_testkit::{
    Response,
    contract::{ApiFailure, check_debrid},
};
use url::Url;

use crate::{DebridError, ProviderKind, ResponseIssue, connect_at};

async fn account(kind: ProviderKind, base: Url, key: Option<&str>) -> Result<(), ApiFailure> {
    let client = ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })
    .unwrap();
    let store = Arc::new(MemorySecretStore::default());
    let secret_id = SecretId::new("debrid/profile-contract").unwrap();

    if let Some(key) = key {
        store
            .set(&secret_id, &SecretValue::new(key.into()))
            .unwrap();
    }

    match connect_at(kind, client, store, secret_id, base)
        .account_status()
        .await
    {
        Ok(_) => Ok(()),
        Err(DebridError::MissingCredential { .. }) => Err(ApiFailure::MissingCredential),
        Err(DebridError::Authentication { .. }) => Err(ApiFailure::Rejected),
        Err(DebridError::RateLimited { retry_after, .. }) => {
            Err(ApiFailure::RateLimited { retry_after })
        }
        Err(DebridError::InvalidResponse {
            issue: ResponseIssue::InvalidJson,
            ..
        }) => Err(ApiFailure::Malformed),
        Err(DebridError::Redirect { .. }) => Err(ApiFailure::Redirected),
        Err(other) => panic!("{kind} returned {other:?}"),
    }
}

async fn check(kind: ProviderKind, rejection: Response) {
    check_debrid(rejection, async |base, key| account(kind, base, key).await).await;
}

#[tokio::test]
async fn torbox_meets_the_debrid_contract() {
    check(
        ProviderKind::TorBox,
        Response::new(200, r#"{"success":false,"error":"BAD_TOKEN","data":null}"#),
    )
    .await;
}

#[tokio::test]
async fn real_debrid_meets_the_debrid_contract() {
    check(
        ProviderKind::RealDebrid,
        Response::new(401, r#"{"error":"bad_token","error_code":8}"#),
    )
    .await;
}

#[tokio::test]
async fn alldebrid_meets_the_debrid_contract() {
    check(
        ProviderKind::AllDebrid,
        Response::new(
            200,
            r#"{"status":"error","error":{"code":"AUTH_BAD_APIKEY","message":""}}"#,
        ),
    )
    .await;
}

#[tokio::test]
async fn premiumize_meets_the_debrid_contract() {
    check(
        ProviderKind::Premiumize,
        Response::new(200, r#"{"status":"error","code":"authentication_failed"}"#),
    )
    .await;
}
