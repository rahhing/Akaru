#[path = "../../../fixtures/servers/replay.rs"]
mod replay;

use satra_mediabrowser::{Dialect, MediaBrowserClient};
use satra_servers::{
    ClientIdentity, Endpoint, GuideRange, RecordingMode, RecordingOptionValue, RecordingState,
    ServerError, ServerHttp, Source, Token, TvProgramme,
};
use satra_types::{ServerId, ServerItemId};

use crate::replay::Replay;

async fn client(replay: &Replay) -> MediaBrowserClient {
    MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        Dialect::Jellyfin,
        ServerId::new("jellyfin-server"),
        "viewer",
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap()
}

fn news() -> TvProgramme {
    TvProgramme {
        id: ServerItemId::new("p1"),
        channel: ServerItemId::new("ch1"),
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

#[tokio::test]
async fn lists_channels_reads_the_guide_and_closes_the_live_stream_on_release() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/live-tv.json"
    ));
    let client = client(&replay).await;
    let live = client.live_tv().unwrap();
    let range = GuideRange {
        start: 1_800_000_000,
        end: 1_800_007_200,
    };

    let channels = live.channels().await.unwrap();
    let guide = live.guide(&channels, range).await.unwrap();
    let mut stream = live.tune(&channels[0].id).await.unwrap();

    let released = stream.tuner.release().unwrap();

    released.await.unwrap();

    assert_eq!(
        channels
            .iter()
            .map(|channel| (channel.name.as_str(), channel.number.as_deref()))
            .collect::<Vec<_>>(),
        [("KQED", Some("5.1")), ("Nine", Some("9"))]
    );
    assert_eq!(
        channels[0].logo.as_deref(),
        Some("/Items/ch1/Images/Primary")
    );
    assert_eq!(channels[1].logo, None);
    assert_eq!(
        guide
            .iter()
            .map(|programme| (programme.channel.as_str(), programme.title.as_str()))
            .collect::<Vec<_>>(),
        [("ch1", "Evening News"), ("ch2", "Late Film")]
    );
    assert_eq!(
        guide[0].airtime,
        GuideRange {
            start: 1_800_000_000,
            end: 1_800_003_600
        }
    );
    assert_eq!(guide[0].summary.as_deref(), Some("Headlines"));
    assert!(guide[0].can_record_series);
    assert_eq!(guide[1].airtime.start, 1_800_003_600);
    assert!(stream.hls);
    assert_eq!(stream.url.path(), "/videos/ch1/master.m3u8");
    assert!(stream.tuner.release().is_none());

    replay.finish();
}

#[tokio::test]
async fn schedules_edits_and_removes_timers_and_series_timers() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/jellyfin/dvr.json"));
    let client = client(&replay).await;
    let dvr = client.dvr().unwrap();
    let programme = news();

    let templates = dvr.recording_options(&programme).await.unwrap();

    dvr.record(
        &programme,
        RecordingMode::Series,
        &vec![
            ("RecordNewOnly".into(), "true".into()),
            ("PrePaddingSeconds".into(), "120".into()),
        ],
    )
    .await
    .unwrap();

    let invalid = dvr
        .record(
            &programme,
            RecordingMode::Airing,
            &vec![("PrePaddingSeconds".into(), "-5".into())],
        )
        .await;
    let rules = dvr.rules().await.unwrap();

    dvr.update_rule(&rules[0].id, &vec![("KeepUpTo".into(), "10".into())])
        .await
        .unwrap();
    dvr.remove_rule(&rules[0].id).await.unwrap();

    let recordings = dvr.recordings().await.unwrap();

    dvr.cancel_recording(&recordings[0].id).await.unwrap();
    dvr.delete_recording(&recordings[2].id).await.unwrap();

    assert_eq!(
        templates
            .iter()
            .map(|template| (template.mode, template.options.len()))
            .collect::<Vec<_>>(),
        [(RecordingMode::Airing, 2), (RecordingMode::Series, 7)]
    );
    assert_eq!(
        templates[0].options[1].value,
        RecordingOptionValue::Number {
            value: 60,
            minimum: Some(0)
        }
    );
    assert!(matches!(
        invalid,
        Err(ServerError::InvalidRecordingOption { id }) if id == "PrePaddingSeconds"
    ));
    assert_eq!(rules[0].title, "News Hour");
    assert_eq!(
        rules[0]
            .options
            .iter()
            .find(|option| option.id == "KeepUpTo")
            .map(|option| option.wire_value()),
        Some("5".to_owned())
    );
    assert_eq!(
        recordings
            .iter()
            .map(|recording| (recording.id.as_str(), recording.state))
            .collect::<Vec<_>>(),
        [
            ("t1", RecordingState::Scheduled),
            ("t3", RecordingState::Recording),
            ("r1", RecordingState::Recorded),
        ]
    );
    assert_eq!(recordings[2].series.as_deref(), Some("News Hour"));
    assert_eq!(recordings[2].playable, Some(ServerItemId::new("r1")));
    assert_eq!(recordings[0].playable, None);

    replay.finish();
}
