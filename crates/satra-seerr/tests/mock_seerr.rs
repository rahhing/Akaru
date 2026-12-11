use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use satra_net::{ClientProfile, server::ServerWire};
use satra_seerr::{
    Availability, Badge, Coverage, Credentials, Destination, Feed, MediaKind, MediaServerKind,
    NewRequest, Product, RequestStatus, SeasonSelection, SeerrClient, SeerrError, SessionCookie,
    badge, season_choices,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const COOKIE: &str = "s%3Afresh";

#[derive(Clone, Default)]
struct Mock {
    posted: Arc<Mutex<Option<Value>>>,
    cancelled: Arc<Mutex<Vec<u32>>>,
    queries: Arc<Mutex<Vec<String>>>,
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == format!("connect.sid={COOKIE}"))
}

fn middleware() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(
            json!({ "status": 403, "error": "You do not have permission to access this endpoint" }),
        ),
    )
        .into_response()
}

fn session() -> Response {
    (
        StatusCode::OK,
        [(
            header::SET_COOKIE,
            format!("connect.sid={COOKIE}; Path=/; HttpOnly"),
        )],
        Json(json!({ "id": 1 })),
    )
        .into_response()
}

async fn public_settings() -> Json<Value> {
    Json(json!({
        "initialized": true,
        "applicationTitle": "Requests",
        "localLogin": true,
        "mediaServerLogin": true,
        "mediaServerType": 2,
        "movie4kEnabled": false,
        "series4kEnabled": true,
        "partialRequestsEnabled": true
    }))
}

async fn local(Json(body): Json<Value>) -> Response {
    if body == json!({ "email": "ana@example.invalid", "password": "right" }) {
        session()
    } else {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Unauthorized" })),
        )
            .into_response()
    }
}

async fn plex(Json(body): Json<Value>) -> Response {
    if body["authToken"] == "plex-token" {
        session()
    } else {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Unauthorized" })),
        )
            .into_response()
    }
}

async fn jellyfin(Json(body): Json<Value>) -> Response {
    if body == json!({ "username": "ana", "password": "right", "serverType": 2 }) {
        session()
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "INVALID_CREDENTIALS" })),
        )
            .into_response()
    }
}

async fn me(headers: HeaderMap) -> Response {
    if signed_in(&headers) {
        Json(json!({ "id": 1, "displayName": "Ana", "permissions": 32 + 4096 })).into_response()
    } else {
        middleware()
    }
}

async fn trending(
    State(mock): State<Mock>,
    headers: HeaderMap,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    mock.queries.lock().unwrap().push(format!("{query:?}"));

    Json(json!({
        "page": 1,
        "totalPages": 3,
        "totalResults": 50,
        "results": [
            {
                "id": 1399,
                "mediaType": "tv",
                "name": "A Show",
                "firstAirDate": "2011-04-17",
                "posterPath": "/show.jpg",
                "voteAverage": 8.4,
                "mediaInfo": {
                    "tmdbId": 1399,
                    "status": 4,
                    "status4k": 1,
                    "seasons": [{ "seasonNumber": 1, "status": 5, "status4k": 1 }],
                    "requests": []
                }
            },
            { "id": 603, "mediaType": "movie", "title": "A Film", "releaseDate": "1999-03-31" },
            { "id": 7, "mediaType": "person", "name": "Someone" }
        ]
    }))
    .into_response()
}

async fn show(headers: HeaderMap, Path(id): Path<u32>) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    Json(json!({
        "id": id,
        "name": "A Show",
        "firstAirDate": "2011-04-17",
        "overview": "Houses at war.",
        "keywords": [{ "id": 210024, "name": "anime" }],
        "genres": [{ "id": 1, "name": "Drama" }],
        "seasons": [
            { "seasonNumber": 0, "name": "Specials", "episodeCount": 3 },
            { "seasonNumber": 1, "name": "Season 1", "episodeCount": 10 },
            { "seasonNumber": 2, "name": "Season 2", "episodeCount": 10 },
            { "seasonNumber": 3, "name": "Season 3", "episodeCount": 0 }
        ],
        "mediaInfo": {
            "tmdbId": id,
            "status": 4,
            "status4k": 1,
            "seasons": [{ "seasonNumber": 1, "status": 5, "status4k": 1 }],
            "requests": []
        }
    }))
    .into_response()
}

async fn sonarr(headers: HeaderMap) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    Json(json!([
        { "id": 0, "name": "Sonarr", "is4k": false, "isDefault": true, "activeDirectory": "/tv", "activeProfileId": 4, "activeAnimeDirectory": "/anime", "activeAnimeProfileId": 6 },
        { "id": 1, "name": "Sonarr 4K", "is4k": true, "isDefault": true }
    ]))
    .into_response()
}

async fn sonarr_details(headers: HeaderMap, Path(id): Path<u32>) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    Json(json!({
        "server": { "id": id, "name": "Sonarr", "isDefault": true, "activeTags": [2] },
        "profiles": [{ "id": 4, "name": "HD-1080p" }, { "id": 6, "name": "Anime" }],
        "rootFolders": [{ "id": 1, "path": "/tv" }, { "id": 2, "path": "/anime" }],
        "tags": [{ "id": 2, "label": "satra" }]
    }))
    .into_response()
}

async fn radarr(headers: HeaderMap) -> Response {
    if signed_in(&headers) {
        middleware()
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

async fn create(State(mock): State<Mock>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    if body["mediaId"] == 603 {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Movie Quota exceeded." })),
        )
            .into_response();
    }

    *mock.posted.lock().unwrap() = Some(body);

    (
        StatusCode::CREATED,
        Json(json!({ "id": 9, "status": 1, "is4k": false, "seasons": [{ "seasonNumber": 2 }] })),
    )
        .into_response()
}

async fn own_requests(headers: HeaderMap, Path(user): Path<u32>) -> Response {
    if !signed_in(&headers) || user != 1 {
        return middleware();
    }

    Json(json!({
        "pageInfo": { "page": 1, "pages": 1, "results": 2 },
        "results": [
            {
                "id": 9,
                "status": 1,
                "type": "tv",
                "is4k": false,
                "createdAt": "2026-12-11T03:00:00.000Z",
                "seasons": [{ "seasonNumber": 2 }],
                "media": { "tmdbId": 1399, "mediaType": "tv", "status": 2, "status4k": 1 }
            },
            {
                "id": 4,
                "status": 2,
                "is4k": false,
                "media": { "tmdbId": 603, "mediaType": "movie", "status": 5 }
            }
        ]
    }))
    .into_response()
}

async fn cancel(State(mock): State<Mock>, headers: HeaderMap, Path(id): Path<u32>) -> Response {
    if !signed_in(&headers) {
        return middleware();
    }

    mock.cancelled.lock().unwrap().push(id);
    StatusCode::NO_CONTENT.into_response()
}

async fn serve() -> (String, Mock) {
    let mock = Mock::default();
    let app = Router::new()
        .route("/api/v1/settings/public", get(public_settings))
        .route("/api/v1/auth/local", post(local))
        .route("/api/v1/auth/plex", post(plex))
        .route("/api/v1/auth/jellyfin", post(jellyfin))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/discover/trending", get(trending))
        .route("/api/v1/tv/{id}", get(show))
        .route("/api/v1/service/sonarr", get(sonarr))
        .route("/api/v1/service/sonarr/{id}", get(sonarr_details))
        .route("/api/v1/service/radarr", get(radarr))
        .route("/api/v1/request", post(create))
        .route("/api/v1/request/{id}", delete(cancel))
        .route("/api/v1/user/{id}/requests", get(own_requests))
        .with_state(mock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{address}"), mock)
}

fn wire() -> ServerWire {
    ServerWire::new(ClientProfile::default()).unwrap()
}

async fn connected() -> (SeerrClient, Mock) {
    let (address, mock) = serve().await;
    let instance = SeerrClient::probe(&wire(), &address).await.unwrap();
    let client = SeerrClient::new(wire(), instance.base, Some(instance.settings.product));
    let session = client
        .sign_in(&Credentials::Local {
            email: "ana@example.invalid".into(),
            password: "right".into(),
        })
        .await
        .unwrap();

    (client.with_session(session.cookie), mock)
}

#[tokio::test]
async fn probing_reads_the_public_settings() {
    let (address, _mock) = serve().await;

    let instance = SeerrClient::probe(&wire(), &format!("{address}/"))
        .await
        .unwrap();

    assert_eq!(instance.base.as_str(), format!("{address}/"));
    assert_eq!(instance.settings.product, Product::Jellyseerr);
    assert_eq!(
        instance.settings.media_server,
        Some(MediaServerKind::Jellyfin)
    );
    assert!(instance.settings.series_4k);
    assert!(!instance.settings.movie_4k);
}

#[tokio::test]
async fn every_sign_in_method_starts_a_session_and_bad_credentials_are_rejected() {
    let (address, _mock) = serve().await;
    let instance = SeerrClient::probe(&wire(), &address).await.unwrap();
    let client = SeerrClient::new(wire(), instance.base, Some(instance.settings.product));

    let local = client
        .sign_in(&Credentials::Local {
            email: "ana@example.invalid".into(),
            password: "right".into(),
        })
        .await
        .unwrap();
    let plex = client
        .sign_in(&Credentials::Plex {
            token: "plex-token".into(),
        })
        .await
        .unwrap();
    let jellyfin = client
        .sign_in(&Credentials::MediaServer {
            kind: MediaServerKind::Jellyfin,
            username: "ana".into(),
            password: "right".into(),
        })
        .await
        .unwrap();
    let wrong_local = client
        .sign_in(&Credentials::Local {
            email: "ana@example.invalid".into(),
            password: "wrong".into(),
        })
        .await;
    let wrong_jellyfin = client
        .sign_in(&Credentials::MediaServer {
            kind: MediaServerKind::Jellyfin,
            username: "ana".into(),
            password: "wrong".into(),
        })
        .await;

    assert_eq!(local.cookie.reveal(), COOKIE);
    assert_eq!(local.user.display_name.as_deref(), Some("Ana"));
    assert!(local.user.permissions.can_request(MediaKind::Show));
    assert_eq!(plex.user, local.user);
    assert_eq!(jellyfin.user, local.user);
    assert!(matches!(wrong_local, Err(SeerrError::CredentialsRejected)));
    assert!(matches!(
        wrong_jellyfin,
        Err(SeerrError::CredentialsRejected)
    ));
}

#[tokio::test]
async fn discovery_keeps_films_and_shows_and_reads_availability() {
    let (client, mock) = connected().await;

    let page = client.discover(Feed::Trending, 1).await.unwrap();
    let show = &page.results[0];

    assert!(page.has_more());
    assert_eq!(page.results.len(), 2);
    assert_eq!(show.kind, MediaKind::Show);
    assert_eq!(show.year, Some(2011));
    assert_eq!(
        show.media.as_ref().map(|media| media.status),
        Some(Availability::Partial)
    );
    assert_eq!(page.results[1].kind, MediaKind::Movie);
    assert_eq!(
        badge(MediaKind::Show, show.media.as_ref(), Some(2)),
        Some(Badge::Seasons {
            available: 1,
            total: 2
        })
    );
    assert!(mock.queries.lock().unwrap()[0].contains("\"language\", \"en\""));
}

#[tokio::test]
async fn a_show_request_sends_only_the_chosen_seasons_and_destination() {
    let (client, mock) = connected().await;

    let details = client.details(MediaKind::Show, 1399).await.unwrap();
    let choices = season_choices(&details, false);
    let services = client.services(MediaKind::Show).await.unwrap();
    let service = client.service(MediaKind::Show, 0).await.unwrap();
    let requestable = choices
        .iter()
        .filter(|choice| choice.coverage.is_requestable())
        .map(|choice| choice.number)
        .collect::<Vec<_>>();

    let created = client
        .request(&NewRequest {
            kind: MediaKind::Show,
            tmdb_id: 1399,
            seasons: SeasonSelection::Only(requestable.clone()),
            is_4k: false,
            destination: Some(Destination {
                server_id: services[0].id,
                profile_id: services[0].active_anime_profile_id,
                root_folder: services[0].active_anime_directory.clone(),
                tags: Some(service.server.active_tags.clone()),
            }),
        })
        .await
        .unwrap();

    assert!(details.anime);
    assert_eq!(details.seasons.len(), 2);
    assert_eq!(choices[0].coverage, Coverage::Available);
    assert_eq!(requestable, [2]);
    assert_eq!(services.len(), 2);
    assert_eq!(service.profiles.len(), 2);
    assert_eq!(created.id, 9);
    assert_eq!(created.status, RequestStatus::Pending);
    assert_eq!(
        mock.posted.lock().unwrap().clone().unwrap(),
        json!({
            "mediaType": "tv",
            "mediaId": 1399,
            "is4k": false,
            "seasons": [2],
            "serverId": 0,
            "profileId": 6,
            "rootFolder": "/anime",
            "tags": [2]
        })
    );
}

#[tokio::test]
async fn quota_refusals_carry_the_server_message() {
    let (client, _mock) = connected().await;

    let refused = client
        .request(&NewRequest {
            kind: MediaKind::Movie,
            tmdb_id: 603,
            seasons: SeasonSelection::All,
            is_4k: false,
            destination: None,
        })
        .await;

    assert!(matches!(
        refused,
        Err(SeerrError::Refused { message }) if message == "Movie Quota exceeded."
    ));
}

#[tokio::test]
async fn a_missing_permission_is_told_apart_from_an_expired_session() {
    let (client, _mock) = connected().await;
    let stale = client.clone().with_session(SessionCookie::new("s%3Astale"));

    let denied = client.services(MediaKind::Movie).await;
    let expired = stale.discover(Feed::Trending, 1).await;
    let expired_me = stale.me().await;

    assert!(matches!(denied, Err(SeerrError::PermissionDenied)));
    assert!(matches!(expired, Err(SeerrError::SessionExpired)));
    assert!(matches!(expired_me, Err(SeerrError::SessionExpired)));
}

#[tokio::test]
async fn own_requests_are_listed_and_a_pending_one_can_be_cancelled() {
    let (client, mock) = connected().await;

    let requests = client.user_requests(1).await.unwrap();

    client.cancel(requests[0].id).await.unwrap();

    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].kind, MediaKind::Show);
    assert_eq!(requests[0].seasons, [2]);
    assert_eq!(requests[0].status, RequestStatus::Pending);
    assert_eq!(requests[1].kind, MediaKind::Movie);
    assert_eq!(requests[1].media_status, Availability::Available);
    assert_eq!(*mock.cancelled.lock().unwrap(), [9]);
}
