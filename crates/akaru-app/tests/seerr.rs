use std::sync::{Arc, Mutex};

use akaru_app::{
    App, MemorySecretStore, SearchFilters, SearchHit, SearchScope, SearchSource, SecretId,
    SecretStore, StartConfig, TitleKind,
    seerr::{Feed, MediaKind, SeerrAppError, SeerrSignIn, SignInMethod},
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct Mock {
    issued: Arc<Mutex<u32>>,
    valid: Arc<Mutex<Option<String>>>,
}

impl Mock {
    fn accepts(&self, headers: &HeaderMap) -> bool {
        let valid = self.valid.lock().unwrap().clone();

        headers
            .get(header::COOKIE)
            .and_then(|value| value.to_str().ok())
            .zip(valid)
            .is_some_and(|(sent, valid)| sent == format!("connect.sid={valid}"))
    }
}

fn json(status: StatusCode, body: &'static str) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn middleware() -> Response {
    json(
        StatusCode::FORBIDDEN,
        r#"{"status":403,"error":"You do not have permission to access this endpoint"}"#,
    )
}

async fn settings() -> Response {
    json(
        StatusCode::OK,
        r#"{"initialized":true,"applicationTitle":"Overseerr","localLogin":true,"mediaServerLogin":true,"movie4kEnabled":true}"#,
    )
}

async fn local(State(mock): State<Mock>, body: String) -> Response {
    if body != r#"{"email":"ana@example.invalid","password":"right"}"# {
        return json(StatusCode::FORBIDDEN, r#"{"message":"Unauthorized"}"#);
    }

    let cookie = {
        let mut issued = mock.issued.lock().unwrap();

        *issued += 1;
        format!("session-{issued}")
    };

    *mock.valid.lock().unwrap() = Some(cookie.clone());

    (
        StatusCode::OK,
        [(header::SET_COOKIE, format!("connect.sid={cookie}; Path=/"))],
        "{}",
    )
        .into_response()
}

async fn me(State(mock): State<Mock>, headers: HeaderMap) -> Response {
    if mock.accepts(&headers) {
        json(
            StatusCode::OK,
            r#"{"id":4,"displayName":"Ana","permissions":32}"#,
        )
    } else {
        middleware()
    }
}

async fn trending(State(mock): State<Mock>, headers: HeaderMap) -> Response {
    if mock.accepts(&headers) {
        json(
            StatusCode::OK,
            r#"{"page":1,"totalPages":1,"results":[{"id":603,"mediaType":"movie","title":"A Film"}]}"#,
        )
    } else {
        middleware()
    }
}

async fn search(State(mock): State<Mock>, headers: HeaderMap) -> Response {
    if mock.accepts(&headers) {
        json(
            StatusCode::OK,
            r#"{"page":1,"totalPages":1,"results":[{"id":11,"mediaType":"movie","title":"Orbit Line","releaseDate":"2025-03-01"},{"id":22,"mediaType":"tv","name":"Orbit Station","firstAirDate":"2024-01-01"},{"id":33,"mediaType":"person","name":"Orbit Person"}]}"#,
        )
    } else {
        middleware()
    }
}

async fn logout() -> Response {
    json(StatusCode::OK, "{}")
}

async fn serve() -> (String, Mock) {
    let mock = Mock::default();
    let app = Router::new()
        .route("/api/v1/settings/public", get(settings))
        .route("/api/v1/auth/local", post(local))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/discover/trending", get(trending))
        .route("/api/v1/search", get(search))
        .with_state(mock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{address}"), mock)
}

#[tokio::test]
async fn an_expired_session_signs_in_again_and_disconnecting_forgets_the_account() {
    let (address, mock) = serve().await;
    let directory = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::default());

    let app = App::start(
        StartConfig {
            database_path: directory.path().join("seerr.redb"),
            synthetic_catalog: false,
        },
        secrets.clone(),
    )
    .await
    .unwrap();
    let profile = app.active_profile().unwrap().id;
    let secret = SecretId::new(format!("seerr/{profile}")).unwrap();

    let probe = app.seerr_probe(&address).await.unwrap();
    let wrong = app
        .seerr_connect(
            profile.clone(),
            &address,
            SeerrSignIn::Local {
                email: "ana@example.invalid".into(),
                password: "wrong".into(),
            },
        )
        .await;
    let plex = app
        .seerr_connect(profile.clone(), &address, SeerrSignIn::Plex)
        .await;
    let account = app
        .seerr_connect(
            profile.clone(),
            &address,
            SeerrSignIn::Local {
                email: "ana@example.invalid".into(),
                password: "right".into(),
            },
        )
        .await
        .unwrap();

    assert_eq!(probe.methods, [SignInMethod::Plex, SignInMethod::Local]);
    assert!(matches!(wrong, Err(SeerrAppError::Seerr(_))));
    assert!(matches!(plex, Err(SeerrAppError::PlexNotSignedIn)));
    assert_eq!(account.display_name.as_deref(), Some("Ana"));
    assert_eq!(app.seerr_account().unwrap(), Some(account));

    let first = app.seerr_discover(Feed::Trending).await.unwrap();

    *mock.valid.lock().unwrap() = None;

    let renewed = app.seerr_discover(Feed::Trending).await.unwrap();
    let kept = secrets.get(&secret).unwrap().unwrap();

    assert_eq!(first.len(), 1);
    assert_eq!(renewed, first);
    assert_eq!(*mock.issued.lock().unwrap(), 2);
    assert!(String::from_utf8_lossy(kept.expose()).contains("session-2"));

    app.seerr_disconnect(profile.clone()).await.unwrap();

    assert_eq!(app.seerr_account().unwrap(), None);
    assert!(secrets.get(&secret).unwrap().is_none());
    assert!(matches!(
        app.seerr_discover(Feed::Trending).await,
        Err(SeerrAppError::NotConnected)
    ));
}

async fn started(directory: &tempfile::TempDir) -> App {
    App::start(
        StartConfig {
            database_path: directory.path().join("seerr.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .await
    .unwrap()
}

fn requested(response: &akaru_app::SearchResponse) -> Vec<(MediaKind, u32, String)> {
    response
        .groups
        .iter()
        .filter(|group| group.source == SearchSource::Requests)
        .flat_map(|group| &group.hits)
        .filter_map(|hit| match hit {
            SearchHit::Request(summary) => {
                Some((summary.kind, summary.tmdb_id, summary.title.clone()))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn search_offers_seerr_titles_to_request_once_connected() {
    let (address, _mock) = serve().await;
    let directory = tempfile::tempdir().unwrap();
    let app = started(&directory).await;
    let profile = app.active_profile().unwrap().id;
    let query = |kinds: Vec<TitleKind>| SearchFilters {
        query: "orbit".into(),
        kinds,
        ..SearchFilters::default()
    };

    let before = app
        .search(query(Vec::new()), SearchScope::Requests)
        .await
        .unwrap();

    app.seerr_connect(
        profile,
        &address,
        SeerrSignIn::Local {
            email: "ana@example.invalid".into(),
            password: "right".into(),
        },
    )
    .await
    .unwrap();

    let everything = app
        .search(query(Vec::new()), SearchScope::Requests)
        .await
        .unwrap();
    let shows = app
        .search(query(vec![TitleKind::Show]), SearchScope::Requests)
        .await
        .unwrap();

    assert!(before.groups.is_empty());
    assert!(before.failures.is_empty());
    assert_eq!(
        requested(&everything),
        [
            (MediaKind::Movie, 11, "Orbit Line".to_owned()),
            (MediaKind::Show, 22, "Orbit Station".to_owned()),
        ]
    );
    assert!(everything.failures.is_empty());
    assert_eq!(
        requested(&shows),
        [(MediaKind::Show, 22, "Orbit Station".to_owned())]
    );
}
