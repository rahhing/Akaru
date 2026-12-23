use std::sync::Arc;

use akaru_secrets::MemorySecretStore;
use serde_json::{Value, json};

use super::{ChannelFavourites, GuideRange, LiveTvError, LiveTvSettings};
use crate::{
    App, LiveLink, MediaBrowserKind, StartConfig, context::ProfilePreference, media::MediaOptions,
    media_tests::replay::Replay,
};

const EIGHT: i64 = 1_800_000_000;

fn server() -> Replay {
    let sign_in: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/servers/jellyfin/sign-in.json"
    ))
    .unwrap();
    let channels = json!({
        "method": "GET",
        "path": "/LiveTv/Channels",
        "query": {"userId": "viewer"},
        "response": {"TotalRecordCount": 4, "Items": [
            {"Id": "twelve", "Name": "Twelve", "ChannelNumber": "12"},
            {"Id": "stream", "Name": "Stream"},
            {"Id": "kids", "Name": "Two Kids", "ChannelNumber": "2.2"},
            {"Id": "two", "Name": "Two", "ChannelNumber": "2.1"}
        ]}
    });
    let programmes = json!({
        "method": "GET",
        "path": "/LiveTv/Programs",
        "query": {"minEndDate": "2027-01-15T08:00:00Z", "maxStartDate": "2027-01-15T10:00:00Z"},
        "response": {"TotalRecordCount": 3, "Items": [
            {"Id": "news", "ChannelId": "two", "Name": "News", "StartDate": "2027-01-15T08:00:00Z", "EndDate": "2027-01-15T09:00:00Z"},
            {"Id": "film", "ChannelId": "two", "Name": "Film", "StartDate": "2027-01-15T09:00:00Z", "EndDate": "2027-01-15T10:00:00Z"},
            {"Id": "sport", "ChannelId": "twelve", "Name": "Sport", "StartDate": "2027-01-15T08:30:00Z", "EndDate": "2027-01-15T09:30:00Z"}
        ]}
    });

    Replay::start(
        &serde_json::to_string(&[sign_in[0].clone(), sign_in[1].clone(), channels, programmes])
            .unwrap(),
    )
}

#[tokio::test]
async fn the_guide_orders_channels_by_number_and_remembers_favourites() {
    let directory = tempfile::tempdir().unwrap();
    let replay = server();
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

    app.sign_in_with_password(
        MediaBrowserKind::Jellyfin,
        vec![replay.base.to_string()],
        "test-user".into(),
        "test-password".into(),
        true,
    )
    .await
    .unwrap();

    let guide = app
        .live_guide(GuideRange {
            start: EIGHT,
            end: EIGHT + 7_200,
        })
        .await
        .unwrap();
    let names: Vec<_> = guide
        .channels
        .iter()
        .map(|entry| entry.channel.name.as_str())
        .collect();
    let two = guide.now_next(0, EIGHT + 600);
    let twelve = guide.now_next(2, EIGHT + 600);
    let favourite = guide.channels[2].key.clone();

    app.set_live_favourite(favourite.clone(), true)
        .await
        .unwrap();

    let channels = app.live_channels().await.unwrap();
    let unknown = app
        .tune_live_link(LiveLink {
            channel: "99".into(),
            server: None,
            start: Default::default(),
            profile: None,
        })
        .await;

    assert_eq!(names, ["Two", "Two Kids", "Twelve", "Stream"]);
    assert_eq!(
        two.current.map(|entry| entry.value.title.as_str()),
        Some("News")
    );
    assert_eq!(
        two.next.map(|entry| entry.value.title.as_str()),
        Some("Film")
    );
    assert_eq!(twelve.current, None);
    assert_eq!(
        twelve.next.map(|entry| entry.value.title.as_str()),
        Some("Sport")
    );
    assert!(guide.failures.is_empty());
    assert_eq!(
        channels
            .iter()
            .filter(|entry| entry.favourite)
            .map(|entry| &entry.key)
            .collect::<Vec<_>>(),
        [&favourite]
    );
    assert!(matches!(unknown, Err(LiveTvError::ChannelNotFound)));

    app.shutdown().await;
    replay.finish();
}

#[test]
fn live_tv_tables_keep_their_stored_names() {
    assert_eq!(LiveTvSettings::TABLE.name(), "live_tv_settings");
    assert_eq!(ChannelFavourites::TABLE.name(), "live_tv_favourites");
}
