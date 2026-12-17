use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use akaru_ext_seanime::{
    SeanimeManifest, SeanimeProvider, SeanimeProviderSpec, types::OnlinestreamSearchResult,
};
use akaru_net::{AddressPolicy, akaru_user_agent};
use axum::{Json, Router, extract::Path, http::HeaderMap, routing::get};
use serde_json::json;
use tokio::{net::TcpListener, runtime::Handle};
use uuid::Uuid;

use super::{EpisodeKey, OnlineCache, StreamKey, best_series, mapped_episode};
use crate::{
    ProfileId,
    streaming::{
        AnimeMedia, StreamingEpisode, StreamingEpisodeMapping, StreamingProvider,
        TitleStreamingSettings,
    },
};

#[test]
fn failed_stream_eviction_targets_one_mapped_episode_provider_language_and_profile() {
    let provider = StreamingProvider {
        id: "fixture".into(),
        name: "Fixture".into(),
        revision: Uuid::new_v4(),
    };
    let settings = TitleStreamingSettings {
        mappings: vec![StreamingEpisodeMapping {
            provider: "fixture".into(),
            dub: false,
            series_id: "alternate".into(),
            episode_offset: 12,
        }],
        ..Default::default()
    };
    let key = |profile: &str, number, dub| {
        StreamKey::for_episode(
            ProfileId::new(profile),
            7,
            number,
            &provider,
            dub,
            &settings,
        )
        .unwrap()
    };
    let cache = OnlineCache::default();
    let failed = key("profile", 2, false);
    assert_eq!(failed.episode, 14);
    assert_eq!(failed.series.series_override.as_deref(), Some("alternate"));
    let other_revision = StreamingProvider {
        revision: Uuid::new_v4(),
        ..provider.clone()
    };
    let others = [
        key("other", 2, false),
        key("profile", 2, true),
        key("profile", 3, false),
        StreamKey::for_episode(
            ProfileId::new("profile"),
            7,
            2,
            &other_revision,
            false,
            &settings,
        )
        .unwrap(),
    ];
    for stream in others.iter().chain([&failed]) {
        super::store(&cache.streams, stream.clone(), Vec::new());
    }
    cache.streams.lock().remove(&key("profile", 2, false));
    assert!(!cache.streams.lock().contains_key(&failed));
    assert!(
        others
            .iter()
            .all(|other| cache.streams.lock().contains_key(other))
    );
}

#[test]
fn title_mapping_prefers_exact_language_and_never_uses_another_season() {
    let candidate = |id: &str, title: &str, language: &str| OnlinestreamSearchResult {
        id: id.to_owned(),
        title: title.to_owned(),
        sub_or_dub: language.to_owned(),
        ..OnlinestreamSearchResult::default()
    };
    let entries = [
        candidate("sequel", "Skyline Festival Season 2", "dub"),
        candidate("sub", "Skyline Festival", "sub"),
        candidate("neutral", "Skyline Festival", ""),
        candidate("dub", "Skyline-Festival", "dub"),
    ];
    let names = ["Skyline Festival"];

    assert_eq!(best_series(&entries, &names, true).unwrap().id, "dub");
    assert_eq!(best_series(&entries, &names, false).unwrap().id, "sub");
    assert!(best_series(&entries, &["Unrelated"], false).is_none());
}

#[test]
fn episode_overrides_handle_offsets_symmetrically() {
    let mut mapping = StreamingEpisodeMapping {
        provider: "fixture".to_owned(),
        dub: false,
        series_id: "alternate".to_owned(),
        episode_offset: 12,
    };

    assert_eq!(mapped_episode(2, Some(&mapping)), Some(14));
    assert_eq!(mapped_episode(2, None), Some(2));

    mapping.episode_offset = -2;

    assert_eq!(mapped_episode(4, Some(&mapping)), Some(2));
    assert_eq!(mapped_episode(2, Some(&mapping)), None);
    assert_eq!(mapped_episode(1, Some(&mapping)), None);
}

#[tokio::test]
async fn fixture_resolves_both_servers_and_uses_the_mapped_episode() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mock = Router::new()
        .route("/titles/Skyline", get(|headers: HeaderMap| async move {
            assert_eq!(headers["user-agent"], akaru_user_agent());

            Json(json!([{ "id": "standard", "title": "Skyline", "subOrDub": "sub" }]))
        }))
        .route("/series/{id}", get({
            let calls = calls.clone();

            move |Path(id): Path<String>| {
                let calls = calls.clone();

                async move {
                    calls.fetch_add(1, Ordering::Relaxed);

                    if id == "override" {
                        Json(json!([{ "id": "alternate-14", "number": 14 }]))
                    } else {
                        Json(json!([{ "id": "regular-2", "number": 2 }]))
                    }
                }
            }
        }))
        .route("/streams/{episode}/{server}", get(|Path((episode, server)): Path<(String, String)>| async move {
            let quality = if server == "Primary" { "1080p" } else { "720p" };

            Json(json!({
                "server": server,
                "headers": {"Referer": "https://fixture.invalid/", "User-Agent": "provider-agent"},
                "videoSources": [
                    {"url": format!("https://fixture.invalid/{episode}/{quality}.m3u8"), "quality": quality,
                     "subtitles": [{"url": "https://fixture.invalid/sub.vtt", "language": "en", "isDefault": true}]}
                ]
            }))
        }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());

    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let manifest: SeanimeManifest = serde_json::from_value(json!({
        "id": "online-fixture", "type": "onlinestream-provider", "language": "javascript",
        "userConfig": { "fields": [{"name": "base", "type": "text"}] }
    }))
    .unwrap();
    let mut spec = SeanimeProviderSpec::new(
        manifest,
        include_str!("../../../fixtures/streaming/online.js").to_owned(),
    );

    spec.saved_preferences = vec![("base".to_owned(), base)];
    spec.network.default_user_agent = akaru_user_agent();
    spec.network.address_policy = AddressPolicy::AllowPrivate;

    let extension = SeanimeProvider::load(spec, Handle::current())
        .await
        .unwrap();
    let provider = StreamingProvider {
        id: extension.id().to_owned(),
        name: "Fixture".to_owned(),
        revision: Uuid::new_v4(),
    };
    let episode = StreamingEpisode {
        media: AnimeMedia {
            id: 7,
            romaji_title: "Skyline".to_owned(),
            ..Default::default()
        },
        number: 2,
    };
    let cache = OnlineCache::default();
    let key = EpisodeKey {
        profile: ProfileId::new("fixture"),
        provider: provider.revision,
        title: 7,
        dub: false,
        series_override: None,
    };

    let regular = cache
        .resolve(
            &extension,
            provider.clone(),
            &episode,
            StreamKey {
                episode: 2,
                series: key.clone(),
            },
        )
        .await
        .unwrap();
    let alternate = StreamKey {
        series: EpisodeKey {
            series_override: Some("override".to_owned()),
            ..key
        },
        episode: 14,
    };
    let mapped = cache
        .resolve(&extension, provider.clone(), &episode, alternate.clone())
        .await
        .unwrap();
    let _warm = cache
        .resolve(&extension, provider, &episode, alternate)
        .await
        .unwrap();

    assert_eq!(regular.len(), 2);
    assert_eq!(regular[0].quality, "1080p");
    assert_eq!(regular[1].quality, "720p");
    assert_eq!(regular[0].subtitles[0].language, "en");
    assert!(regular[0].subtitles[0].preferred);
    assert_eq!(regular[0].url.path(), "/regular-2/1080p.m3u8");
    assert_eq!(mapped[0].url.path(), "/alternate-14/1080p.m3u8");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert!(
        regular[0]
            .headers
            .iter()
            .any(|(name, value)| name == "User-Agent" && *value == akaru_user_agent())
    );

    server.abort();
}
