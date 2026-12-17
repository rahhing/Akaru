//! End-to-end synthetic release browser tests with the signed loopback repository fixture.
use super::{RepositoryServer, index, key, profile};
use crate::{
    AniListId,
    streaming::{AnimeMedia, StreamingEpisode, StreamingError, StreamingSource, TorrentQuery},
};
use akaru_market::sha256_hex;
use minisign::{KeyAlgorithm, KeyPair};
use serde_json::json;

const SOURCE: &str = r#"
class Provider {
    getSettings() { return { canSmartSearch: true }; }
    search(opts) { return [{ name: opts.query + " - 12.mkv", episodeNumber: 12 }]; }
    smartSearch(opts) {
        if (opts.batch) throw new Error("Partial failure");
        return [{ name: opts.query + " - 02.mkv", episodeNumber: opts.episodeNumber,
            resolution: opts.resolution, isBestRelease: opts.bestReleases, seeders: 8 }];
    }
}"#;

const FAIL: &str = r#"
class Provider {
    getSettings() { return { canSmartSearch: false }; }
    search() { throw new Error("Fixture failure"); }
}"#;

#[tokio::test]
async fn release_browser_uses_only_chosen_providers_and_survives_partial_failure() {
    let fixture = RepositoryServer::new();
    let signing = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let (app, profile) = profile().await;
    let mut catalog: serde_json::Value =
        serde_json::from_slice(&index("1.0.0", "archive.example", "storage")).unwrap();
    let template = catalog["entries"][0].clone();
    let ids = ["fixture.primary", "fixture.other", "fixture.failing"];
    catalog["entries"] = json!([]);
    for (id, script) in ids.into_iter().zip([SOURCE, SOURCE, FAIL]) {
        let mut entry = template.clone();
        let uri = format!("/{id}.js");
        entry["id"] = json!(id);
        entry["name"] = json!(id);
        entry["config"] = json!([]);
        entry["upstream"]["id"] = json!(id);
        entry["upstream"]["payloadUri"] = json!(uri);
        entry["upstream"]["payloadSha256"] = json!(sha256_hex(script.as_bytes()));
        entry["upstream"]["payloadBytes"] = json!(script.len());
        catalog["entries"].as_array_mut().unwrap().push(entry);
        fixture.set(&uri, script, None);
    }
    fixture.publish_index(&signing, "1.0.0", catalog.to_string().into_bytes());
    let repo = profile
        .add_repository(&fixture.url("/index.json"), Some(key(&signing)))
        .await
        .unwrap();
    let episode = StreamingEpisode {
        media: AnimeMedia {
            id: 7,
            romaji_title: "Skyline".to_owned(),
            ..Default::default()
        },
        number: 2,
    };
    // The title controller dispatches this future on its worker runtime.
    fn require_send<T: Send>(future: T) -> T {
        future
    }
    assert!(matches!(
        require_send(app.browse_torrent_releases(&episode, TorrentQuery::default())).await,
        Err(StreamingError::NoTorrentProviders)
    ));
    for id in ids {
        let consent = profile.prepare_install(&repo.id, id).await.unwrap();
        profile.approve(consent).unwrap();
    }
    assert_eq!(
        app.streaming_providers(StreamingSource::Torrent)
            .unwrap()
            .len(),
        3
    );
    let primary = ids[0].to_owned();
    let additional = ids[1].to_owned();
    let failing = ids[2].to_owned();
    let mut query = TorrentQuery {
        provider: Some(primary.clone()),
        additional_providers: vec![failing.clone(), primary.clone(), failing.clone()],
        query: "  Blue Skyline  ".into(),
        resolution: "720p".into(),
        best_only: true,
        ..Default::default()
    };
    let found = app
        .browse_torrent_releases(&episode, query.clone())
        .await
        .unwrap();
    assert_eq!(found.searched, 2);
    assert_eq!(found.failed_providers.len(), 2);
    assert!(!found.notice().is_empty());
    assert_eq!(found.releases.len(), 1);
    let row = &found.releases[0];
    assert_eq!(row.name, "Blue Skyline - 02.mkv");
    assert_eq!(row.provider.id, primary);
    assert_eq!(row.episode, Some(2));
    assert_eq!(row.resolution, "720p");
    assert!(row.best_release);
    query.additional_providers = vec![additional.clone()];
    query.batch = crate::streaming::BatchFilter::Episodes;
    let complete = app
        .browse_torrent_releases(&episode, query.clone())
        .await
        .unwrap();
    assert_eq!(complete.releases.len(), 2);
    assert!(complete.notice().is_empty());
    assert_eq!(complete.releases[0].provider.id, primary);
    let refreshed = require_send(app.refresh_torrent_releases(&episode, query.clone()))
        .await
        .unwrap();
    assert_eq!(refreshed.releases.len(), 2);
    assert!(refreshed.notice().is_empty());
    let failed = TorrentQuery {
        provider: Some(failing),
        ..Default::default()
    };
    assert!(matches!(
        app.browse_torrent_releases(&episode, failed).await,
        Err(StreamingError::Provider(_))
    ));
    query.smart_search = false;
    query.resolution.clear();
    query.best_only = false;
    let empty = app
        .browse_torrent_releases(&episode, query.clone())
        .await
        .unwrap();
    assert!(empty.releases.is_empty());
    assert!(empty.notice().starts_with("No matching"));
    query.title_wide = true;
    query.smart_search = true;
    let wide = app
        .browse_torrent_releases(&episode, query.clone())
        .await
        .unwrap();
    assert!(wide.releases.iter().all(|row| row.episode == Some(12)));
    assert_eq!(wide.releases.len(), 2);
    assert!(matches!(
        app.resolve_debrid(&episode, &wide.releases[0], false).await,
        Err(StreamingError::EpisodeMismatch)
    ));
    let title = AniListId::new(7);
    app.set_title_torrent_providers(
        title,
        vec![primary.clone(), additional.clone(), primary.clone()],
    )
    .await
    .unwrap();
    assert_eq!(
        app.title_torrent_providers(title).unwrap(),
        [primary.clone(), additional.clone()]
    );
    assert!(
        app.title_torrent_providers(AniListId::new(8))
            .unwrap()
            .is_empty()
    );
    profile.disable(&additional).unwrap();
    let reduced = app
        .browse_torrent_releases(&episode, query.clone())
        .await
        .unwrap();
    assert_eq!(reduced.releases.len(), 1);
    assert_eq!(reduced.failed_providers, [additional]);
    profile.disable(&primary).unwrap();
    assert!(matches!(
        app.browse_torrent_releases(&episode, query).await,
        Err(StreamingError::ProviderUnavailable)
    ));
    assert!(matches!(
        app.set_title_torrent_providers(title, vec![primary]).await,
        Err(StreamingError::ProviderUnavailable)
    ));
    let first = app.active_profile().unwrap().id;
    let guest = app.create_profile("Guest".into(), None).await.unwrap();
    app.switch_profile(guest.id, None).await.unwrap();
    assert!(app.title_torrent_providers(title).unwrap().is_empty());
    app.switch_profile(first, None).await.unwrap();
    assert_eq!(app.title_torrent_providers(title).unwrap().len(), 2);
    app.set_title_torrent_providers(title, Vec::new())
        .await
        .unwrap();
    assert!(app.title_torrent_providers(title).unwrap().is_empty());
}
