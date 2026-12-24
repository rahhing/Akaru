use std::time::Duration;

use akaru_mediabrowser::{Dialect, MediaBrowserClient};
use akaru_servers::{
    ClientIdentity, Endpoint, PreviewIndex, ServerHttp, Source, TileSheets, Token,
};
use akaru_testkit::Replay;
use akaru_types::{ServerId, ServerItemId, VersionId};

const BIF_START: [u8; 12] = [137, 66, 73, 70, 13, 10, 26, 10, 0, 0, 0, 0];

async fn connect(replay: &Replay, dialect: Dialect, server: &str) -> MediaBrowserClient {
    MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        dialect,
        ServerId::new(server),
        "viewer",
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn jellyfin_trickplay_sheets_are_fetched_at_the_width_nearest_the_preview() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/seek-previews.json"
    ));
    let client = connect(&replay, Dialect::Jellyfin, "jellyfin-server").await;

    let previews = client.seek_previews().unwrap();
    let source = VersionId::new("src1");

    let tiles = previews
        .seek_previews(&ServerItemId::new("77"), &source, 0)
        .await
        .unwrap();
    let later_part = previews
        .seek_previews(&ServerItemId::new("77"), &source, 1)
        .await
        .unwrap();
    let untiled = previews
        .seek_previews(&ServerItemId::new("78"), &source, 0)
        .await
        .unwrap();

    assert_eq!(
        tiles,
        Some(PreviewIndex::Tiles(TileSheets {
            interval: Duration::from_secs(10),
            width: 320,
            height: 180,
            columns: 10,
            rows: 10,
            count: 150,
            sheets: vec![vec![255, 216, 0, 255, 217], vec![255, 216, 1, 255, 217]],
        }))
    );
    assert_eq!(later_part, None);
    assert_eq!(untiled, None);

    replay.finish();
}

#[tokio::test]
async fn emby_serves_its_bif_index_and_reports_a_missing_one_as_none() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/emby/seek-previews.json"
    ));
    let client = connect(&replay, Dialect::Emby, "emby-server").await;

    let previews = client.seek_previews().unwrap();

    let index = previews
        .seek_previews(
            &ServerItemId::new("88"),
            &VersionId::new("mediasource_88"),
            0,
        )
        .await
        .unwrap();
    let missing = previews
        .seek_previews(
            &ServerItemId::new("89"),
            &VersionId::new("mediasource_89"),
            0,
        )
        .await
        .unwrap();

    let original = previews
        .original_file(
            &ServerItemId::new("89"),
            &VersionId::new("mediasource_89"),
            0,
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(original.path(), "/Videos/89/stream");
    assert!(
        original
            .query_pairs()
            .any(|(name, value)| name == "MediaSourceId" && value == "mediasource_89")
    );
    assert!(!original.query().unwrap().contains("test-token"));
    assert_eq!(index, Some(PreviewIndex::Bif(BIF_START.to_vec())));
    assert_eq!(missing, None);

    replay.finish();
}
