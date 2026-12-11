use std::sync::Arc;

use akaru_secrets::MemorySecretStore;
use serde_json::{Value, json};

use super::{RankedHit, merge};
use crate::{
    App, MediaBrowserKind, Route, SearchFilters, SearchHit, SearchScope, SearchSource, ServerId,
    StartConfig, TitleKey, media::MediaOptions, media_tests::replay::Replay,
};

fn server(id: &str, hits: Value, status: u16) -> Replay {
    let sign_in: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/servers/jellyfin/sign-in.json"
    ))
    .unwrap();
    let mut discovery = sign_in[0].clone();
    let mut search = json!({
        "method": "GET",
        "path": "/Items",
        "headers": {"x-emby-token": "test-token"},
        "query": {"SearchTerm": "The Orbit", "IncludeItemTypes": "Movie,Series,Episode", "Limit": "48"},
        "status": status
    });

    discovery["response"]["Id"] = json!(id);
    discovery["response"]["ServerName"] = json!(id);

    if status == 200 {
        search["response"] = json!({"Items": hits});
    }

    Replay::start(&serde_json::to_string(&[discovery, sign_in[1].clone(), search]).unwrap())
}

#[tokio::test]
async fn searches_multiple_mock_servers_and_keeps_ranked_results_when_one_fails() {
    let directory = tempfile::tempdir().unwrap();
    let first = server(
        "alpha",
        json!([
            {"Id": "inside", "Name": "Beyond The Orbit", "Type": "Movie"},
            {"Id": "episode", "Name": "The Orbit", "Type": "Episode"},
            {"Id": "prefix", "Name": "The Orbit Returns", "Type": "Series"},
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"},
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"},
            {"Id": "words", "Name": "Orbit Around The Sun", "Type": "Movie"}
        ]),
        200,
    );
    let second = server(
        "beta",
        json!([
            {"Id": "exact", "Name": "The Orbit", "Type": "Movie"}
        ]),
        200,
    );
    let failed = server("gamma", Value::Null, 403);
    let app = App::start_internal(
        StartConfig {
            database_path: directory.path().join("akaru.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
        MediaOptions::default(),
    )
    .await
    .unwrap();

    let mut ids = Vec::new();

    for server in [&first, &second, &failed] {
        let summary = app
            .sign_in_with_password(
                MediaBrowserKind::Jellyfin,
                vec![server.base.to_string()],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();

        ids.push(summary.id);
    }

    let response = app
        .search(
            SearchFilters {
                query: "  The Orbit  ".to_owned(),
                ..Default::default()
            },
            SearchScope::Servers,
        )
        .await
        .unwrap();
    let titles = response
        .groups
        .iter()
        .map(|group| group.hits.iter().map(SearchHit::title).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let first_matches = &response.groups[0];

    assert_eq!(
        titles,
        [
            vec![
                "The Orbit",
                "The Orbit Returns",
                "Beyond The Orbit",
                "Orbit Around The Sun"
            ],
            vec!["The Orbit"]
        ]
    );
    assert!(matches!(&first_matches.source, SearchSource::Server { id, .. } if id == &ids[0]));
    assert!(matches!(&response.groups[1].source, SearchSource::Server { id, .. } if id == &ids[1]));
    assert_eq!(response.failures.len(), 1);
    assert!(
        matches!(&response.failures[0].source, SearchSource::Server { id, .. } if id == &ids[2])
    );
    assert!(matches!(
        &first_matches.hits[0],
        SearchHit::Title { route: Route::Title { key: TitleKey::Server { server, item }, .. }, .. }
            if server == &ids[0] && item.as_str() == "exact"
    ));

    app.shutdown().await;
    first.finish();
    second.finish();
    failed.finish();
}

#[test]
fn merges_sources_in_order_and_uses_normalized_aliases() {
    let hit = |name: &str, alias: &str| RankedHit {
        hit: SearchHit::Extension {
            id: name.to_owned(),
            name: name.to_owned(),
            kind: "Fixture".to_owned(),
        },
        aliases: vec![alias.to_owned()],
    };
    let source = SearchSource::Server {
        id: ServerId::new("one"),
        name: "One".to_owned(),
    };
    let hits = vec![hit("The Orbit Returns", ""), hit("L’Orbite", "THE–ORBIT")];

    let response = merge(
        "the orbit",
        vec![
            (SearchSource::InstalledExtensions, Ok(hits)),
            (source.clone(), Ok(vec![hit("The Orbit Returns", "")])),
        ],
    );
    let titles = response.groups[1]
        .hits
        .iter()
        .map(SearchHit::title)
        .collect::<Vec<_>>();

    assert_eq!(response.groups[0].source, source);
    assert_eq!(titles, ["L’Orbite", "The Orbit Returns"]);
}
