use std::time::Duration;

use akaru_mediabrowser::{
    Dialect, MediaBrowserAuth, MediaBrowserClient, QuickConnectStatus, discover, expand_endpoints,
};
use akaru_servers::{
    Browse, ClientIdentity, Endpoint, EndpointError, ExternalIds, ExternalLookup, ExternalSeason,
    HubKind, Hubs, IdLinks, IdentityProtocol, LibraryEvents, MediaKind, MediaRequest, PageRequest,
    PlayMethod, PlaybackInit, PlaybackReport, PlaybackRequest, PlaybackState, PlaybackUpdate,
    Search, SearchQuery, ServerConnection, ServerError, ServerHttp, ServerIdentity, ServerResult,
    Token, WatchState,
};
use akaru_testkit::{
    Replay,
    contract::{SourceSample, check_source},
};
use akaru_types::{ImdbId, LibraryId, ServerId, ServerItemId, TvdbId, VersionId};
use serde_json::json;

#[tokio::test]
async fn item_absence_and_playback_failure_are_distinct() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/errors.json"
    ));
    let mut base = replay.base.clone();

    base.set_path("/jellyfin");

    let client = MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        Dialect::Jellyfin,
        ServerId::new("jellyfin-server"),
        "viewer",
        vec![Endpoint::lan_http(base)],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    for id in ["absent", "malformed", "empty"] {
        if id == "malformed" {
            assert!(matches!(
                client.item(&ServerItemId::new("forbidden")).await,
                Err(ServerError::Status { code: 403 })
            ));
        }

        assert!(client.item(&ServerItemId::new(id)).await.unwrap().is_none());
    }

    assert!(matches!(
        client
            .initialize(&PlaybackRequest::new(ServerItemId::new("malformed")))
            .await,
        Err(ServerError::InvalidPayload { .. })
    ));
    assert!(
        client
            .initialize(&PlaybackRequest::new(ServerItemId::new("empty")))
            .await
            .unwrap()
            .versions
            .is_empty()
    );

    replay.finish();
}

#[tokio::test]
async fn emby_splits_resume_rows_and_reports_with_a_synthetic_session() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/emby/resume.json"));
    let client = MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        Dialect::Emby,
        ServerId::new("emby-server"),
        "viewer",
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap();
    let hubs = client.hubs(None, 10).await.unwrap();

    assert!(hubs.iter().any(|hub| hub.kind == HubKind::ContinueWatching
        && hub.items.len() == 1
        && hub.items[0].id.as_str() == "resume"));
    assert!(hubs.iter().any(|hub| hub.kind == HubKind::NextUp
        && hub.items.len() == 1
        && hub.items[0].id.as_str() == "next"));

    let item = ServerItemId::new("next");
    let mut update = PlaybackUpdate::new(item.clone(), PlaybackState::Playing);

    update.position = Duration::from_secs(7);
    client.remove_from_continue_watching(&item).await.unwrap();
    client.report(&update).await.unwrap();
    replay.finish();
}

#[tokio::test]
async fn jellyfin_can_authenticate_by_name_and_quick_connect() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/sign-in.json"
    ));
    let http = ServerHttp::new().unwrap();

    let server = discover(
        &http,
        Dialect::Jellyfin,
        &[Endpoint::lan_http(replay.base.clone())],
        None,
    )
    .await
    .unwrap();
    let auth = MediaBrowserAuth::new(http, ClientIdentity::generate());

    let credentials = auth
        .sign_in(&server, "test-user", "test-password")
        .await
        .unwrap();

    assert_eq!(credentials.user_id, "viewer");
    assert!(credentials.is_administrator);
    assert!(auth.quick_connect_enabled(&server).await);

    let challenge = auth.initiate_quick_connect(&server).await.unwrap();

    assert_eq!(challenge.code, "123456");
    assert!(matches!(
        auth.check_quick_connect(&challenge).await.unwrap(),
        QuickConnectStatus::Pending
    ));
    assert!(matches!(
        auth.check_quick_connect(&challenge).await.unwrap(),
        QuickConnectStatus::Approved(_)
    ));

    replay.finish();
}

#[tokio::test]
async fn emby_registers_its_socket_and_library_changes_invalidate_cached_views() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/emby/sign-in-events.json"
    ));
    let mut base = replay.base.clone();

    base.set_path("/emby");

    let http = ServerHttp::new().unwrap();
    let identity = ClientIdentity::generate();
    let found = discover(&http, Dialect::Emby, &[Endpoint::lan_http(base)], None)
        .await
        .unwrap();

    let auth = MediaBrowserAuth::new(http.clone(), identity.clone());
    let credentials = auth
        .sign_in(&found, "test-user", "test-password")
        .await
        .unwrap();

    assert!(!auth.quick_connect_enabled(&found).await);
    assert!(matches!(
        auth.initiate_quick_connect(&found).await,
        Err(ServerError::Unsupported { .. })
    ));

    let client = MediaBrowserClient::from_discovery(http, identity, found, credentials).unwrap();
    let mut changes = client.subscribe();

    assert_eq!(client.libraries().await.unwrap()[0].name, "Before scan");
    assert_eq!(client.libraries().await.unwrap()[0].name, "Before scan");

    client.listen().await.unwrap();

    let event = changes.recv().await.unwrap();

    assert_eq!(event.libraries[0].as_str(), "library");
    assert_eq!(event.removed[0].as_str(), "42");
    assert_eq!(client.libraries().await.unwrap()[0].name, "After scan");

    replay.finish();
}

#[tokio::test]
async fn seasons_fall_back_to_items_and_mark_played_clears_a_stale_resume_position() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/browse-watch.json"
    ));
    let client = media_browser(&replay, Dialect::Jellyfin).await;
    let children = client
        .children(&ServerItemId::new("42"), PageRequest::default())
        .await
        .unwrap();

    assert_eq!(children.items[0].id.as_str(), "43");
    assert!(matches!(
        client
            .children(&ServerItemId::new("99"), PageRequest::default())
            .await,
        Err(ServerError::Status { code: 500 })
    ));

    let episode = ServerItemId::new("43");

    client.set_watched(&episode, true).await.unwrap();
    client.set_watched(&episode, false).await.unwrap();
    replay.finish();
}

#[tokio::test]
async fn emby_search_verifies_external_ids_and_playback_closes_live_stream_on_report_failure() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/emby/playback-lookup.json"
    ));
    let client = media_browser(&replay, Dialect::Emby).await;
    let mut query = SearchQuery {
        term: "Sample".to_owned(),
        limit: 50,
        library: None,
        kind: None,
    };

    assert_eq!(
        client.search_people(&query).await.unwrap()[0].id.as_str(),
        "actor"
    );

    query.library = Some(LibraryId::new("movies"));
    query.kind = Some(MediaKind::Movie);

    let movies = client.search_items(&query).await.unwrap();

    assert_eq!(movies.len(), 1);
    assert_eq!(movies[0].id.as_str(), "movie");

    let ids = IdLinks {
        imdb: Some(ImdbId::new("tt0000042")),
        ..IdLinks::default()
    };
    let matches = client
        .find_by_ids(&ids, MediaKind::Movie, Some("Sample"))
        .await
        .unwrap();

    assert_eq!(matches.len(), 2);

    let mut request = PlaybackRequest::new(ServerItemId::new("movie"));

    request.version = Some(VersionId::new("version-hd"));
    request.subtitle_stream = Some(2);
    request.burn_subtitles = true;

    let playback = client.initialize(&request).await.unwrap();

    assert_eq!(playback.method, PlayMethod::Transcode);
    assert_eq!(playback.markers[0].kind, "Intro");
    assert!(
        playback.versions[0].parts[0]
            .stream
            .query_pairs()
            .all(|(key, _)| key != "api_key")
    );
    assert!(playback.versions[0].subtitles[0].external_url.is_some());
    assert!(playback.versions[0].subtitles[1].external_url.is_none());

    let mut stopped = PlaybackUpdate::new(request.item, PlaybackState::Stopped);

    stopped.live_stream = playback.live_stream;
    stopped.play_session = playback.play_session;

    assert!(matches!(
        client.report(&stopped).await,
        Err(ServerError::Status { code: 500 })
    ));

    replay.finish();
}

#[test]
fn discovery_expands_only_shorthand_and_prefers_https_guesses() {
    let candidate = expand_endpoints("emby.example.com", Dialect::Emby, false).unwrap();
    let urls: Vec<_> = candidate.iter().map(|item| item.url().as_str()).collect();

    assert_eq!(
        urls,
        [
            "https://emby.example.com/",
            "https://emby.example.com:8920/",
            "https://emby.example.com:8096/",
            "http://emby.example.com:8096/",
            "http://emby.example.com/"
        ]
    );
    assert_eq!(
        expand_endpoints("https://emby.example.com/emby", Dialect::Emby, false)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        expand_endpoints("jellyfin.example.com:8443", Dialect::Jellyfin, false).unwrap()[0]
            .url()
            .port(),
        Some(8443)
    );
}

async fn media_browser(replay: &Replay, dialect: Dialect) -> MediaBrowserClient {
    MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        dialect,
        ServerId::new(format!("{}-server", dialect.backend())),
        "viewer",
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_cross_host_identity_redirect_is_refused_before_sign_in() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/redirect.json"
    ));
    let result = discover(
        &ServerHttp::new().unwrap(),
        Dialect::Jellyfin,
        &[Endpoint::lan_http(replay.base.clone())],
        None,
    )
    .await;

    assert!(matches!(
        result,
        Err(ServerError::Endpoint(EndpointError::UnsafeRedirect))
    ));

    replay.finish();
}

#[expect(deprecated)]
fn secure_replay(recording: &str) -> (Replay, Vec<u8>) {
    let certificate = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let der = certificate.cert.der().clone();
    let root = der.as_ref().to_vec();
    let key =
        rustls::pki_types::PrivatePkcs8KeyDer::from(certificate.signing_key.serialize_der()).into();

    let config = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![der], key)
    .unwrap();
    let config = std::sync::Arc::new(config);

    let replay = Replay::listen(recording, "https", move |socket| {
        rustls::StreamOwned::new(
            rustls::ServerConnection::new(config.clone()).unwrap(),
            socket,
        )
    });

    (replay, root)
}

fn fixture_identity(value: &serde_json::Value) -> ServerResult<ServerIdentity> {
    Ok(ServerIdentity {
        id: ServerId::new(value["Id"].as_str().ok_or(ServerError::MissingIdentity)?),
        name: None,
        version: None,
        backend: value["Backend"].as_str().and_then(|name| name.parse().ok()),
    })
}

#[tokio::test]
async fn failover_tries_https_first_except_on_plex() {
    for (backend, secure_first) in [("jellyfin", true), ("emby", true), ("plex", false)] {
        let identity = json!({
            "method": "GET", "path": "/identity",
            "response": { "Id": "fixture", "Backend": backend }
        });
        let answer = |status: u16| json!({ "method": "GET", "path": "/data", "status": status, "response": {} });

        let used = json!([identity, answer(200)]).to_string();
        let unused = json!([]).to_string();

        let (secure_steps, plain_steps) = if secure_first {
            (&used, &unused)
        } else {
            (&unused, &used)
        };

        let active = Replay::start(&json!([identity, answer(503)]).to_string());
        let plain = Replay::start(plain_steps);
        let (secure, root) = secure_replay(secure_steps);

        let candidates = vec![
            Endpoint::lan_http(active.base.clone()),
            Endpoint::lan_http(plain.base.clone()),
            Endpoint::new(secure.base.clone()),
        ];

        let http = ServerHttp::with_tls_root(&root).unwrap();
        let (verified, found) = http
            .verify(&candidates[0], "/identity", fixture_identity, |_| true)
            .await
            .unwrap();

        let connection = ServerConnection::new(
            http,
            verified,
            candidates,
            found,
            IdentityProtocol {
                path: "/identity",
                decode: fixture_identity,
            },
            Vec::new(),
        );

        connection
            .request(MediaRequest::get("/data"))
            .await
            .unwrap();

        let expected = if secure_first {
            &secure.base
        } else {
            &plain.base
        };

        assert_eq!(&connection.endpoint(), expected, "{backend}");

        active.finish();
        plain.finish();
        secure.finish();
    }
}

#[tokio::test]
async fn a_slower_trusted_https_endpoint_wins_over_http() {
    let (secure, root) = secure_replay(include_str!(
        "../../../fixtures/servers/jellyfin/race-https.json"
    ));
    let insecure = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/race-http.json"
    ));

    let client = MediaBrowserClient::connect(
        ServerHttp::with_tls_root(&root).unwrap(),
        ClientIdentity::generate(),
        Dialect::Jellyfin,
        ServerId::new("jellyfin-server"),
        "viewer",
        vec![
            Endpoint::lan_http(insecure.base.clone()),
            Endpoint::new(secure.base.clone()),
        ],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    assert_eq!(client.endpoint(), secure.base);
    assert!(client.libraries().await.unwrap().is_empty());

    secure.finish();
    insecure.finish();
}

#[tokio::test]
async fn discovery_keeps_an_unreachable_explicit_endpoint_but_rejects_a_foreign_machine() {
    let primary = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/race-http.json"
    ));
    let foreign = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/race-foreign.json"
    ));
    let offline = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/race-offline.json"
    ));
    let http = ServerHttp::new().unwrap();
    let expected = ServerId::new("jellyfin-server");

    let endpoints =
        [&primary, &foreign, &offline].map(|server| Endpoint::lan_http(server.base.clone()));
    let found = discover(&http, Dialect::Jellyfin, &endpoints, Some(&expected))
        .await
        .unwrap();
    let retained = found
        .candidates()
        .iter()
        .map(Endpoint::url)
        .collect::<Vec<_>>();

    assert_eq!(retained, [&primary.base, &offline.base]);

    primary.finish();
    foreign.finish();
    offline.finish();
}

#[tokio::test]
async fn jellyfin_searches_title_aliases_and_checks_agreed_seasons_in_a_batch() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/season-lookup.json"
    ));
    let client = media_browser(&replay, Dialect::Jellyfin).await;
    let lookup = ExternalLookup {
        ids: &IdLinks {
            tvdb: Some(TvdbId::new(42)),
            ..IdLinks::default()
        },
        kind: MediaKind::Series,
        titles: &["Fixture Sequel", "Fixture Alias"],
        year: Some(2020),
        plex_guid: None,
        season: Some(ExternalSeason {
            tvdb: Some(2),
            tmdb: Some(2),
        }),
    };

    let matches = client.find_matches(&lookup).await.unwrap();

    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id.as_str(), "alias");

    replay.finish();
}

#[tokio::test]
async fn download_resolve_returns_static_original_stream_with_auth_headers_for_mediabrowser() {
    let recording = r#"[
      {"method":"GET","path":"/System/Info/Public","headers":{"x-emby-token":null},"response":{"Id":"jellyfin-server","Version":"10.10.0","ProductName":"Jellyfin Server"}},
      {"method":"POST","path":"/Items/movie/PlaybackInfo","query":{"MediaSourceId":"version-hd"},"response":{"PlaySessionId":"playback-session","MediaSources":[{"Id":"version-hd","Container":"mkv","RunTimeTicks":600000000,"SupportsDirectPlay":false,"TranscodingUrl":"/Videos/movie/master.m3u8"}]}}
    ]"#;
    let replay = Replay::start(recording);
    let client = media_browser(&replay, Dialect::Jellyfin).await;
    let resolver =
        akaru_servers::Source::download_resolve(&client).expect("mediabrowser download_resolve");
    let parts = resolver
        .resolve(
            &ServerItemId::new("movie"),
            Some(&VersionId::new("version-hd")),
        )
        .await
        .unwrap();

    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].stream.path(), "/Videos/movie/stream");
    assert!(
        parts[0]
            .stream
            .query_pairs()
            .any(|(key, value)| key == "Static" && value == "true")
    );
    assert!(
        parts[0]
            .stream
            .query_pairs()
            .any(|(key, value)| key == "MediaSourceId" && value == "version-hd")
    );
    assert!(
        parts[0]
            .stream
            .query_pairs()
            .any(|(key, value)| key == "Container" && value == "mkv")
    );

    let headers = client.stream_headers(&parts[0].stream).unwrap();

    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "X-Emby-Token" && value == "test-token")
    );

    replay.finish();
}

#[tokio::test]
async fn jellyfin_meets_the_media_server_contract() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/contract.json"
    ));
    let client = media_browser(&replay, Dialect::Jellyfin).await;
    let sample = SourceSample {
        libraries: 2,
        missing: ServerItemId::new("absent"),
        refused: ServerItemId::new("forbidden"),
    };

    check_source(&client, &sample).await;

    replay.finish();
}

#[tokio::test]
async fn emby_meets_the_media_server_contract() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/emby/contract.json"));
    let client = media_browser(&replay, Dialect::Emby).await;
    let sample = SourceSample {
        libraries: 2,
        missing: ServerItemId::new("absent"),
        refused: ServerItemId::new("forbidden"),
    };

    check_source(&client, &sample).await;

    replay.finish();
}
