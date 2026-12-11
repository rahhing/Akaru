use akaru_net::{AddressPolicy, ClientProfile, ScopedClient, akaru_user_agent};
use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

use super::{qbittorrent, transmission};

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

#[tokio::test]
async fn torrent_clients_submit_the_provider_magnet() {
    let app = Router::new()
        .route(
            "/api/v2/auth/login",
            post(|headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers["user-agent"], akaru_user_agent());
                assert_eq!(body, "username=fixture&password=example");

                ([("Set-Cookie", "SID=fixture-cookie; HttpOnly")], "Ok.")
            }),
        )
        .route(
            "/api/v2/torrents/add",
            post(|headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers["cookie"], "SID=fixture-cookie");
                assert_eq!(url::form_urlencoded::parse(&body).next().unwrap().1, MAGNET);

                "Ok."
            }),
        )
        .route(
            "/transmission/rpc",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Basic Zml4dHVyZTpleGFtcGxl");
                assert_eq!(body["method"], "torrent-add");
                assert_eq!(body["arguments"]["filename"], MAGNET);

                if headers
                    .get("x-transmission-session-id")
                    .is_some_and(|session| session == "fixture-session")
                {
                    Json(json!({"result": "success"})).into_response()
                } else {
                    (
                        StatusCode::CONFLICT,
                        [("X-Transmission-Session-Id", "fixture-session")],
                    )
                        .into_response()
                }
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();

    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..Default::default()
    })
    .unwrap();

    qbittorrent(&client, &url, "fixture", "example", MAGNET)
        .await
        .unwrap();
    transmission(&client, url, "fixture", "example", MAGNET)
        .await
        .unwrap();

    server.abort();
}
