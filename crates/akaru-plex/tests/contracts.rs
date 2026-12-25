use std::time::Duration;

use akaru_plex::{PlexAuth, PlexClient, PlexEndpoint, PlexPinStatus, connection_candidates};
use akaru_servers::{
    Browse, BrowseQuery, ClientIdentity, Endpoint, ExternalIds, ExternalLookup, ExternalSeason,
    Health, HubKind, Hubs, IdLinks, LibraryEvents, MatchQuery, MediaKind, MetadataEdit,
    PageRequest, PlayMethod, PlaybackInit, PlaybackReport, PlaybackRequest, PlaybackState,
    PlaybackUpdate, Search, SearchQuery, ServerError, ServerHttp, Source, Token, WatchState,
};
use akaru_testkit::{
    Replay,
    contract::{SourceSample, check_source},
};
use akaru_types::{ServerId, ServerItemId};
use serde_json::json;
use url::Url;

#[tokio::test]
async fn timeline_stops_cleanly_and_scrobble_is_explicit() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/timeline.json"));
    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap();
    let item = ServerItemId::new("42");
    let mut update = PlaybackUpdate::new(item.clone(), PlaybackState::Paused);

    update.position = Duration::from_secs(180);
    update.duration = Some(Duration::from_secs(120));

    assert!(matches!(
        client.report(&update).await,
        Err(ServerError::PlaybackTerminated { code: 2006 })
    ));

    update.state = PlaybackState::Stopped;
    client.report(&update).await.unwrap();
    client.set_watched(&item, true).await.unwrap();
    replay.finish();
}

#[tokio::test]
async fn failover_checks_identity_before_tokens_and_only_promotes_success() {
    let active = Replay::start(include_str!("../../../fixtures/servers/plex/primary.json"));
    let foreign = Replay::start(include_str!("../../../fixtures/servers/plex/foreign.json"));
    let valid = Replay::start(include_str!("../../../fixtures/servers/plex/failover.json"));

    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![
            Endpoint::lan_http(active.base.clone()),
            Endpoint::lan_http(foreign.base.clone()),
            Endpoint::lan_http(valid.base.clone()),
        ],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    let item = client
        .item(&ServerItemId::new("42"))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(item.title, "Fixture Movie");
    assert_eq!(client.endpoint(), valid.base);

    active.finish();
    foreign.finish();
    valid.finish();
}

#[tokio::test]
async fn failover_keeps_the_published_order_even_when_https_comes_later() {
    let active = Replay::start(include_str!("../../../fixtures/servers/plex/primary.json"));
    let plain = Replay::start(include_str!("../../../fixtures/servers/plex/failover.json"));
    let unused = Replay::start("[]");
    let secure = Url::parse(&unused.base.as_str().replacen("http", "https", 1)).unwrap();

    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![
            Endpoint::lan_http(active.base.clone()),
            Endpoint::lan_http(plain.base.clone()),
            Endpoint::new(secure),
        ],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    assert!(
        client
            .item(&ServerItemId::new("42"))
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(client.endpoint(), plain.base);

    active.finish();
    plain.finish();
    unused.finish();
}

#[tokio::test]
async fn pin_flow_uses_software_identity_and_discovers_server_resources() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/sign-in.json"));
    let mut api = replay.base.clone();

    api.set_path("/api/v2");

    let endpoint = Endpoint::lan_http(api);
    let auth = PlexAuth::at(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        endpoint.clone(),
        endpoint,
        replay.base.clone(),
    );
    let pin = auth.create_pin().await.unwrap();

    assert_eq!(pin.code, "ABCD");
    assert!(
        auth.sign_in_url(&pin)
            .fragment()
            .unwrap()
            .contains("code=ABCD")
    );
    assert!(matches!(
        auth.check_pin(&pin).await.unwrap(),
        PlexPinStatus::Pending
    ));

    let PlexPinStatus::Claimed(token) = auth.check_pin(&pin).await.unwrap() else {
        panic!("PIN was not claimed");
    };

    let servers = auth.resources(&token).await.unwrap();

    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].id.as_str(), "plex-server");
    assert!(servers[0].owned);

    replay.finish();
}

#[tokio::test]
async fn guid_prefixes_are_verified_and_distinct_copies_survive() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/lookup.json"));
    let client = plex(&replay).await;
    let links = client
        .ids_for(&ServerItemId::new("42"))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(links.tvdb.unwrap().get(), 567);
    assert_eq!(links.imdb.as_ref().unwrap().as_str(), "tt0000042");

    let ids = IdLinks {
        imdb: links.imdb,
        ..IdLinks::default()
    };
    let copies = client
        .find_by_ids(&ids, MediaKind::Movie, Some("Fixture Movie"))
        .await
        .unwrap();
    let ids: Vec<_> = copies.iter().map(|item| item.id.as_str()).collect();

    assert_eq!(ids, ["43", "42"]);

    replay.finish();
}

#[tokio::test]
async fn hevc_uses_fmp4_embedded_subtitles_never_get_a_url_and_images_never_upscale() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/playback.json"));
    let client = plex(&replay).await;
    let mut request = PlaybackRequest::new(ServerItemId::new("42"));

    request.max_bitrate = Some(2_000_000);

    let playback = client.initialize(&request).await.unwrap();
    let version = &playback.versions[0];

    assert_eq!(playback.method, PlayMethod::Transcode);
    assert_eq!(version.parts[1].offset, Duration::from_secs(25));
    assert!(version.subtitles[0].external_url.is_none());
    assert_eq!(
        version.subtitles[1].external_url.as_ref().unwrap().path(),
        "/library/streams/81.srt"
    );
    assert_eq!(playback.markers[0].start, Duration::from_secs(2));
    assert!(
        version.parts[0]
            .stream
            .query_pairs()
            .all(|(key, _)| !key.eq_ignore_ascii_case("x-plex-token"))
    );

    let image = client
        .thumbnail_url("/library/metadata/42/thumb", Some(500), None, true)
        .unwrap();

    assert!(
        image
            .query_pairs()
            .any(|(key, value)| key == "upscale" && value == "0")
    );

    replay.finish();
}

async fn plex(replay: &Replay) -> PlexClient {
    PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap()
}

#[test]
fn candidate_expansion_keeps_published_connections_without_remote_downgrades() {
    let remote = PlexEndpoint {
        url: Url::parse("https://proxy.example.com:32400").unwrap(),
        local: false,
        relay: false,
        ipv6: false,
    };
    let relay = PlexEndpoint {
        url: Url::parse("https://relay.example.com:32400").unwrap(),
        local: false,
        relay: true,
        ipv6: false,
    };
    let local = PlexEndpoint {
        url: Url::parse("https://127.0.0.1:32400").unwrap(),
        local: true,
        relay: false,
        ipv6: false,
    };
    let stale = PlexEndpoint {
        url: Url::parse("http://proxy.example.com:32400").unwrap(),
        ..remote.clone()
    };
    let published = PlexEndpoint {
        url: Url::parse("http://published.example.com:32400").unwrap(),
        ..remote.clone()
    };

    let candidates = connection_candidates(&[remote, stale, relay, local, published.clone()]);

    assert_eq!(candidates.len(), 5);
    assert!(
        candidates
            .iter()
            .any(|endpoint| endpoint.url.as_str() == "http://127.0.0.1:32400/")
    );
    assert!(candidates.contains(&published));
    assert_eq!(connection_candidates(&candidates), candidates);
}

#[tokio::test]
async fn refused_reads_and_get_shaped_writes_never_fail_over() {
    let active = Replay::start(include_str!(
        "../../../fixtures/servers/plex/authorization.json"
    ));
    let alternate = Replay::start("[]");

    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![
            Endpoint::lan_http(active.base.clone()),
            Endpoint::lan_http(alternate.base.clone()),
        ],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    assert_eq!(client.check_health().await, Some(Health::Unauthorized));
    assert!(matches!(
        client.item(&ServerItemId::new("forbidden")).await,
        Err(ServerError::Status { code: 403 })
    ));
    assert!(matches!(
        client.set_watched(&ServerItemId::new("42"), true).await,
        Err(ServerError::Status { code: 503 })
    ));
    assert_eq!(client.endpoint(), active.base);

    active.finish();
    alternate.finish();
}

#[tokio::test]
async fn searches_plex_library_titles_and_preserves_artwork() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/search.json"));
    let client = plex(&replay).await;
    let mut titles = SearchQuery {
        term: "Sample & Co".to_owned(),
        library: None,
        kind: None,
        limit: 3,
    };

    let mixed = client.search_items(&titles).await.unwrap();

    assert_eq!(mixed.len(), 2);
    assert_eq!(mixed[0].id.as_str(), "42");
    assert_eq!(
        mixed[0].artwork.poster.as_deref(),
        Some("/library/metadata/42/thumb")
    );
    assert_eq!(mixed[1].kind, MediaKind::Series);

    titles.kind = Some(MediaKind::Movie);

    let movie = client.search_items(&titles).await.unwrap();

    assert_eq!(movie.len(), 1);
    assert_eq!(movie[0].kind, MediaKind::Movie);

    replay.finish();
}

#[tokio::test]
async fn title_search_widens_until_episodes_no_longer_crowd_out_shows() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/plex/search-episodes.json"
    ));
    let client = plex(&replay).await;
    let query = SearchQuery {
        term: "the".to_owned(),
        library: None,
        kind: None,
        limit: 4,
    };

    let titles = client.search_items(&query).await.unwrap();
    let names = titles
        .iter()
        .map(|item| item.title.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        names,
        ["The Orbit", "The Return", "The Signal", "The Harbour"]
    );

    replay.finish();
}

#[tokio::test]
async fn malformed_library_pages_are_retried_and_only_valid_json_is_cached() {
    let replay = Replay::start(
        r#"[
        {"method":"GET","path":"/identity","response":{"MediaContainer":{"machineIdentifier":"plex-server"}}},
        {"method":"GET","path":"/library/sections","raw":"not JSON"},
        {"method":"GET","path":"/library/sections","response":{"MediaContainer":{"Directory":[{"key":"1","title":"Movies","type":"movie"}]}}}
    ]"#,
    );
    let client = plex(&replay).await;

    assert!(matches!(
        client.libraries().await,
        Err(ServerError::InvalidPayload {
            resource: "Plex libraries"
        })
    ));

    let libraries = client.libraries().await.unwrap();

    assert_eq!(libraries[0].name, "Movies");
    assert_eq!(client.libraries().await.unwrap(), libraries);

    replay.finish();
}

#[tokio::test]
async fn paging_queries_keep_separate_cache_entries_and_item_fallback_preserves_failures() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/plex/browse-cache.json"
    ));
    let client = plex(&replay).await;
    let libraries = client.libraries().await.unwrap();
    let library = &libraries[0].id;

    let filters = client.filters(library, MediaKind::Movie).await.unwrap();
    let mut query = BrowseQuery {
        genre: Some(filters.genres[0].value.clone()),
        ..BrowseQuery::default()
    };

    let (first, simultaneous) = tokio::join!(
        client.library_items(library, &query),
        client.library_items(library, &query),
    );
    let first = first.unwrap();

    assert_eq!(simultaneous.unwrap(), first);

    assert_eq!(first.total, Some(70));
    assert_eq!(first.items[0].id.as_str(), "42");

    query.page.offset = 50;

    let second = client.library_items(library, &query).await.unwrap();

    assert_eq!(second.items[0].id.as_str(), "43");
    assert_eq!(client.library_items(library, &query).await.unwrap(), second);

    let folders = client
        .folders(library, PageRequest::default())
        .await
        .unwrap();

    assert!(matches!(
        client
            .children(&folders.items[0].id, PageRequest::default())
            .await,
        Err(ServerError::Status { code: 500 })
    ));

    let search = SearchQuery {
        term: "Sample".to_owned(),
        library: None,
        kind: None,
        limit: 3,
    };

    assert_eq!(client.search_people(&search).await.unwrap().len(), 1);
    assert_eq!(
        Hubs::hubs(&client, Some(library), 3).await.unwrap()[0].kind,
        HubKind::Latest
    );

    let item = ServerItemId::new("42");
    let cached = client.item(&item).await.unwrap().unwrap();

    assert_eq!(client.item(&item).await.unwrap().unwrap(), cached);
    assert!(client.item(&item).await.unwrap().is_none());
    assert!(matches!(
        client.item(&item).await,
        Err(ServerError::InvalidPayload { .. })
    ));

    replay.finish();
}

#[tokio::test]
async fn settled_plex_notifications_invalidate_the_library_cache() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/events.json"));
    let client = plex(&replay).await;
    let mut changes = client.subscribe();

    assert_eq!(client.libraries().await.unwrap()[0].name, "Before scan");
    assert_eq!(client.libraries().await.unwrap()[0].name, "Before scan");

    client.listen().await.unwrap();

    let event = changes.recv().await.unwrap();

    assert_eq!(event.libraries[0].as_str(), "1");
    assert_eq!(event.removed[0].as_str(), "42");
    assert!(matches!(
        changes.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(client.libraries().await.unwrap()[0].name, "After scan");

    replay.finish();
}

#[tokio::test]
async fn plex_checks_an_agreed_season_for_all_editions_in_one_query() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/plex/season-lookup.json"
    ));
    let client = plex(&replay).await;
    let lookup = ExternalLookup {
        ids: &IdLinks::default(),
        kind: MediaKind::Series,
        titles: &[],
        year: None,
        plex_guid: Some("plex://show/test-edition"),
        season: Some(ExternalSeason {
            tvdb: Some(2),
            tmdb: Some(2),
        }),
    };

    let matches = client.find_matches(&lookup).await.unwrap();

    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id.as_str(), "43");

    replay.finish();
}

#[tokio::test]
async fn download_resolve_returns_direct_parts_and_auth_headers_for_plex() {
    let recording = r#"[
      {"method":"GET","path":"/identity","headers":{"x-plex-token":null},"response":{"MediaContainer":{"machineIdentifier":"plex-server","version":"1.43.0"}}},
      {"method":"GET","path":"/library/metadata/42","query":{"includeStreams":"1","includeMarkers":"1"},"response":{"MediaContainer":{"Metadata":[{"ratingKey":"42","type":"movie","title":"Fixture Movie","Media":[{"id":11,"Part":[{"key":"/library/parts/55/file.mkv","id":55,"duration":25000},{"key":"/library/parts/56/file.mkv","id":56,"duration":35000}]}]}]}}}
    ]"#;
    let replay = Replay::start(recording);
    let client = plex(&replay).await;
    let resolver = client.download_resolve().expect("plex download_resolve");
    let parts = resolver
        .resolve(&ServerItemId::new("42"), None)
        .await
        .unwrap();

    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].stream.path(), "/library/parts/55/file.mkv");
    assert_eq!(parts[1].stream.path(), "/library/parts/56/file.mkv");
    assert!(
        parts[0]
            .stream
            .query_pairs()
            .any(|(key, value)| key == "download" && value == "1")
    );
    assert!(
        parts[0]
            .stream
            .query_pairs()
            .all(|(key, _)| !key.eq_ignore_ascii_case("x-plex-token"))
    );

    let headers = client.stream_headers(&parts[0].stream).unwrap();

    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "X-Plex-Token" && value == "test-token")
    );

    let session = ("X-Plex-Session-Identifier".to_owned(), "play".to_owned());
    let plain = client.playback_headers(&parts[0].stream, None).unwrap();
    let playing = client
        .playback_headers(&parts[0].stream, Some("play"))
        .unwrap();

    assert_eq!(plain, headers);
    assert_eq!(playing, [headers, vec![session]].concat());

    replay.finish();
}

#[tokio::test]
async fn metadata_edits_lock_changed_fields_and_matches_follow_the_plex_agent() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/plex/metadata-edit.json"
    ));
    let client = plex(&replay).await;
    let item = ServerItemId::new("42");

    let before = client.editable(&item).await.unwrap().unwrap();

    assert_eq!(before.title, "Cowboy Bebop");
    assert_eq!(before.year, Some(1998));
    assert_eq!(before.studio, "Sunrise");
    assert_eq!(before.genres, ["Action", "Drama", "Sci-Fi, Space"]);
    assert_eq!(
        before.poster.as_deref(),
        Some("/library/metadata/42/thumb/1")
    );

    let mut after = before.clone();

    after.title = "Cowboy Bebop (TV)".to_owned();
    after.year = Some(1999);
    after.genres = vec!["Action".to_owned(), "Space Western".to_owned()];
    after.poster = Some("https://images.example.com/bebop.jpg".to_owned());

    client.save_metadata(&item, &before, &after).await.unwrap();

    let matches = client
        .matches(
            &item,
            &MatchQuery {
                title: "Cowboy Bebop".to_owned(),
                year: Some(1998),
            },
        )
        .await
        .unwrap();

    assert_eq!(matches.len(), 2);
    assert!(matches[0].matched);
    assert_eq!(matches[0].score, Some(100));
    assert_eq!(
        matches[0].thumb.as_deref(),
        Some("https://metadata-static.plex.tv/bebop.jpg")
    );
    assert_eq!(matches[1].year, Some(2021));

    client.apply_match(&item, &matches[1]).await.unwrap();
    client.refresh_metadata(&item).await.unwrap();
    replay.finish();
}

fn provider(replay: &Replay) -> PlexAuth {
    PlexAuth::new(ServerHttp::new().unwrap(), ClientIdentity::generate())
        .with_metadata_provider(Endpoint::lan_http(replay.base.clone()))
}

#[tokio::test]
async fn provider_requires_matching_external_ids_without_conflicts() {
    let replay = Replay::start(
        r#"[
        {"method":"GET","path":"/library/metadata/matches",
         "headers":{"x-plex-token":"test-token"},"query_absent":["X-Plex-Token"],
         "query":{"type":"2","guid":"tvdb://42","includeGuids":"1"},
         "response":{"MediaContainer":{"Metadata":[{"type":"show","guid":"plex://show/0123456789abcdef01234567",
             "Guid":[{"id":"tvdb://42"},{"id":"imdb://tt999"}]}]}}},
        {"method":"GET","path":"/library/metadata/matches","query":{"guid":"imdb://tt123"},
         "response":{"MediaContainer":{"Metadata":[{"type":"show","title":"Same title",
             "guid":"plex://show/0123456789abcdef01234567"}]}}},
        {"method":"GET","path":"/library/metadata/matches","query":{"guid":"tvdb://42"},
         "response":{"MediaContainer":{"Metadata":[{"type":"show","guid":"plex://show/abcdef0123456789abcdef01",
             "Guid":[{"id":"tvdb://42"},{"id":"imdb://tt123"}]}]}}}
    ]"#,
    );
    let auth = provider(&replay);
    let token = Token::new("test-token");
    let ids = IdLinks {
        tvdb: Some(akaru_types::TvdbId::new(42)),
        imdb: Some(akaru_types::ImdbId::new("tt123")),
        ..IdLinks::default()
    };

    let conflict = auth.resolve_show(&token, &ids).await.unwrap();
    let verified = auth.resolve_show(&token, &ids).await.unwrap();

    assert_eq!(conflict, None);
    assert_eq!(verified.as_deref(), Some("abcdef0123456789abcdef01"));

    replay.finish();
}

#[tokio::test]
async fn provider_pages_show_children_and_keeps_only_public_season_art() {
    let replay = Replay::start(
        r#"[
        {"method":"GET","path":"/library/metadata/0123456789abcdef01234567/children",
         "headers":{"x-plex-token":"test-token","x-plex-container-start":"0"},
         "response":{"MediaContainer":{"totalSize":4,"Metadata":[
            {"type":"season","index":"3","title":"The Crossing","summary":"An expedition.",
             "thumb":"https://metadata-static.plex.tv/cover.jpg","art":"https://artworks.thetvdb.com/bg.jpg",
             "year":"2024","originallyAvailableAt":"2024-01-02","leafCount":12},
            {"type":"season","index":0,"thumb":"/library/metadata/123/thumb/45",
             "art":"https://images.plex.tv/bg.jpg?X-Plex-Token=secret"}
         ]}}},
        {"method":"GET","path":"/library/metadata/0123456789abcdef01234567/children",
         "headers":{"x-plex-container-start":"2"},
         "response":{"MediaContainer":{"totalSize":4,"Metadata":[
            {"type":"episode","index":1},
            {"type":"season","index":2,"thumb":"https://images.plex.tv/test-token/cover",
             "art":"https://untrusted.example/image.jpg","originallyAvailableAt":"2023-02-01"}
         ]}}}
    ]"#,
    );
    let auth = provider(&replay);
    let token = Token::new("test-token");
    let ids = IdLinks {
        plex_show_key: Some("0123456789abcdef01234567".to_owned()),
        tvdb: Some(akaru_types::TvdbId::new(42)),
        ..IdLinks::default()
    };

    let key = auth.resolve_show(&token, &ids).await.unwrap().unwrap();
    let seasons = auth.show_seasons(&token, &key).await.unwrap();
    let third = &seasons[&3];

    assert_eq!(seasons.len(), 3);
    assert!(!seasons[&0].has_art());
    assert!(!seasons[&2].has_art());
    assert_eq!(seasons[&2].year, Some(2023));
    assert_eq!(third.title.as_deref(), Some("The Crossing"));
    assert_eq!(third.overview.as_deref(), Some("An expedition."));
    assert_eq!(
        third.poster.as_deref(),
        Some("https://metadata-static.plex.tv/cover.jpg")
    );
    assert_eq!(
        third.backdrop.as_deref(),
        Some("https://artworks.thetvdb.com/bg.jpg")
    );
    assert_eq!(third.year, Some(2024));
    assert_eq!(third.air_date.as_deref(), Some("2024-01-02"));
    assert_eq!(third.episode_count, Some(12));

    replay.finish();
}

#[tokio::test]
async fn plex_meets_the_media_server_contract() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/contract.json"));
    let client = plex(&replay).await;
    let sample = SourceSample {
        libraries: 2,
        missing: ServerItemId::new("absent"),
        refused: ServerItemId::new("forbidden"),
    };

    check_source(&client, &sample).await;

    replay.finish();
}

#[tokio::test]
async fn the_next_episode_carries_the_date_its_show_was_last_watched() {
    let episode = |id: &str, show: &str, offset: u32| {
        json!({
            "ratingKey":id, "grandparentRatingKey":show, "grandparentTitle":show, "type":"episode",
            "title":id, "parentIndex":1, "index":10, "viewOffset":offset, "duration":1_440_000
        })
    };
    let steps = json!([
        {"method":"GET","path":"/identity","response":{"MediaContainer":{"machineIdentifier":"plex-server"}}},
        {"method":"GET","path":"/hubs","response":{"MediaContainer":{"Hub":[
            {"hubIdentifier":"home.ondeck","Metadata":[episode("110","11",0),episode("210","21",0),episode("310","31",60_000)]}
        ]}}},
        {"method":"GET","path":"/library/metadata/11,21","response":{"MediaContainer":{"Metadata":[
            {"ratingKey":"11","title":"Eleven","type":"show","lastViewedAt":1_700_000_000}
        ]}}}
    ]);
    let replay = Replay::start(&steps.to_string());
    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    let hubs = Hubs::hubs(&client, None, 24).await.unwrap();
    let dates: Vec<_> = hubs[0]
        .items
        .iter()
        .map(|item| item.last_played.as_deref())
        .collect();

    assert_eq!(dates, [Some("1700000000"), None, None]);

    replay.finish();
}
