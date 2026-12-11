use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, StatusCode, Uri},
    routing::{get, post},
};
use satra_autodl::{ClientKind, ClientStatus, ExternalClient};
use serde_json::{Value, json};

const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
const DIRECTORY: &str = "/shared/Auto Downloader/42";

async fn mock(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    format!("http://{address}")
}

#[tokio::test]
async fn qbittorrent_authenticates_submits_and_reports_completed_files() {
    let router = Router::new()
        .route(
            "/prefix/api/v2/auth/login",
            post(|headers: HeaderMap, body: String| async move {
                assert_eq!(
                    headers["user-agent"],
                    format!("Satra/{}", env!("CARGO_PKG_VERSION"))
                );
                assert!(headers.contains_key("referer"));
                assert_eq!(body, "username=fixture&password=sample");

                ([("set-cookie", "SID=mock-session; HttpOnly")], "Ok.")
            }),
        )
        .route(
            "/prefix/api/v2/torrents/add",
            post(|headers: HeaderMap, body: String| async move {
                let form: std::collections::BTreeMap<_, _> =
                    url::form_urlencoded::parse(body.as_bytes())
                        .into_owned()
                        .collect();

                assert_eq!(headers["cookie"], "SID=mock-session");
                assert_eq!(form["savepath"], DIRECTORY);
                assert!(form["urls"].ends_with(HASH));

                "Ok."
            }),
        )
        .route(
            "/prefix/api/v2/torrents/info",
            get(|uri: Uri| async move {
                assert_eq!(uri.query().unwrap(), format!("hashes={HASH}"));

                Json(json!([{ "state": "uploading", "progress": 1.0, "save_path": DIRECTORY }]))
            }),
        )
        .route(
            "/prefix/api/v2/torrents/files",
            get(|request: Request| async move {
                assert_eq!(request.uri().query().unwrap(), format!("hash={HASH}"));

                Json(json!([
                    { "name": "Glass Harbor/03.mkv", "priority": 1, "progress": 1.0 },
                    { "name": "Glass Harbor/sample.mkv", "priority": 0, "progress": 0.0 }
                ]))
            }),
        );
    let endpoint = format!("{}/prefix", mock(router).await);
    let mut client =
        ExternalClient::connect(ClientKind::QBittorrent, &endpoint, "fixture", "sample")
            .await
            .unwrap();

    client
        .submit(&format!("magnet:?xt=urn:btih:{HASH}"), Some(DIRECTORY))
        .await
        .unwrap();

    assert_eq!(
        client.status(HASH, DIRECTORY).await.unwrap(),
        ClientStatus::Finished(vec!["Glass Harbor/03.mkv".into()])
    );
}

#[tokio::test]
async fn transmission_retries_with_session_and_reports_completed_files() {
    let router = Router::new().route("/transmission/rpc", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
        assert_eq!(headers["authorization"], "Basic Zml4dHVyZTpzYW1wbGU=");

        let status = "x-transmission-session-id";

        if headers.get(status).is_none() {
            return (StatusCode::CONFLICT, [(status, "mock-session")], Json(json!({})));
        }

        assert_eq!(headers[status], "mock-session");

        let args = match body["method"].as_str().unwrap() {
            "torrent-add" => {
                assert_eq!(body["arguments"]["download-dir"], DIRECTORY);
                assert!(body["arguments"]["filename"].as_str().unwrap().ends_with(HASH));

                json!({ "torrent-added": { "hashString": HASH } })
            }
            "torrent-get" => {
                assert_eq!(body["arguments"]["ids"][0], HASH);

                json!({ "torrents": [{ "downloadDir": DIRECTORY, "error": 0, "metadataPercentComplete": 1.0, "percentDone": 1.0, "files": [
                    { "name": "Glass Harbor/03.mkv", "length": 100, "bytesCompleted": 100 },
                    { "name": "Glass Harbor/sample.mkv", "length": 50, "bytesCompleted": 0 }
                ] }] })
            }
            method => panic!("unexpected method {method}"),
        };

        (StatusCode::OK, [(status, "mock-session")], Json(json!({ "result": "success", "arguments": args })))
    }));
    let endpoint = mock(router).await;
    let mut client =
        ExternalClient::connect(ClientKind::Transmission, &endpoint, "fixture", "sample")
            .await
            .unwrap();

    client
        .submit(&format!("magnet:?xt=urn:btih:{HASH}"), Some(DIRECTORY))
        .await
        .unwrap();

    assert_eq!(
        client.status(HASH, DIRECTORY).await.unwrap(),
        ClientStatus::Finished(vec!["Glass Harbor/03.mkv".into()])
    );
}
