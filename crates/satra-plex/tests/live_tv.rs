#[path = "../../../fixtures/servers/replay.rs"]
mod replay;

use satra_plex::PlexClient;
use satra_servers::{
    ClientIdentity, Endpoint, GuideRange, RecordingMode, RecordingOptionValue, ServerError,
    ServerHttp, Source, Token, TvProgramme,
};
use satra_types::{ServerId, ServerItemId};

use crate::replay::Replay;

async fn client(replay: &Replay) -> PlexClient {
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

fn news() -> TvProgramme {
    TvProgramme {
        id: ServerItemId::new("plex://episode/news"),
        channel: ServerItemId::new("5/5.1"),
        title: "Evening News".into(),
        series: Some("News Hour".into()),
        summary: None,
        airtime: GuideRange {
            start: 1_800_000_000,
            end: 1_800_003_600,
        },
        can_record_series: true,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lists_enabled_channels_reads_the_guide_and_releases_a_dropped_tune() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/live-tv.json"));
    let client = client(&replay).await;
    let live = client.live_tv().unwrap();
    let range = GuideRange {
        start: 1_800_000_000,
        end: 1_800_007_200,
    };

    let channels = live.channels().await.unwrap();
    let guide = live.guide(&channels, range).await.unwrap();
    let stream = live.tune(&channels[0].id).await.unwrap();

    assert_eq!(
        channels
            .iter()
            .map(|channel| (channel.id.as_str(), channel.name.as_str()))
            .collect::<Vec<_>>(),
        [("5/5.1", "KQED"), ("5/9.1", "Nine")]
    );
    assert_eq!(channels[0].number.as_deref(), Some("5.1"));
    assert_eq!(channels[0].logo.as_deref(), Some("/library/channel/logo/5"));
    assert_eq!(
        guide
            .iter()
            .map(|programme| (programme.channel.as_str(), programme.title.as_str()))
            .collect::<Vec<_>>(),
        [("5/5.1", "Evening News"), ("5/9.1", "Late Film")]
    );
    assert_eq!(guide[0].series.as_deref(), Some("News Hour"));
    assert!(guide[0].can_record_series);
    assert!(!guide[1].can_record_series);
    assert!(stream.hls);
    assert_eq!(stream.url.path(), "/video/:/transcode/universal/start.m3u8");
    assert!(!stream.url.as_str().contains("test-token"));

    drop(stream);
    tokio::task::spawn_blocking(move || replay.finish())
        .await
        .unwrap();
}

#[tokio::test]
async fn schedules_edits_and_removes_recordings_and_rules() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/dvr.json"));
    let client = client(&replay).await;
    let dvr = client.dvr().unwrap();
    let programme = news();

    let templates = dvr.recording_options(&programme).await.unwrap();
    let invalid = dvr
        .record(
            &programme,
            RecordingMode::Airing,
            &vec![("minVideoQuality".into(), "480".into())],
        )
        .await;

    dvr.record(
        &programme,
        RecordingMode::Series,
        &vec![("onlyNewAirings".into(), "true".into())],
    )
    .await
    .unwrap();

    let rules = dvr.rules().await.unwrap();

    dvr.update_rule(
        &rules[0].id,
        &vec![("startOffsetMinutes".into(), "5".into())],
    )
    .await
    .unwrap();
    dvr.remove_rule(&rules[0].id).await.unwrap();

    let recordings = dvr.recordings().await.unwrap();

    dvr.cancel_recording(&recordings[0].id).await.unwrap();
    dvr.delete_recording(&recordings[1].id).await.unwrap();

    assert_eq!(
        templates
            .iter()
            .map(|template| (template.mode, template.options.len()))
            .collect::<Vec<_>>(),
        [(RecordingMode::Airing, 2), (RecordingMode::Series, 1)]
    );
    assert!(matches!(
        &templates[0].options[1].value,
        RecordingOptionValue::Choice { choices, .. } if choices[1].label == "HD only"
    ));
    assert!(matches!(
        invalid,
        Err(ServerError::InvalidRecordingOption { id }) if id == "minVideoQuality"
    ));
    assert_eq!(rules[0].id, ServerItemId::new("77"));
    assert_eq!(rules[0].mode, RecordingMode::Series);
    assert_eq!(
        rules[0].options[0].value,
        RecordingOptionValue::Toggle(true)
    );
    assert_eq!(
        recordings
            .iter()
            .map(|recording| (recording.title.as_str(), recording.state))
            .collect::<Vec<_>>(),
        [
            ("Evening News", satra_servers::RecordingState::Scheduled),
            ("Morning News", satra_servers::RecordingState::Recorded),
        ]
    );
    assert_eq!(recordings[0].start, Some(1_800_000_000));
    assert_eq!(recordings[1].playable, Some(ServerItemId::new("4401")));

    replay.finish();
}
