#[path = "../../../fixtures/servers/replay.rs"]
mod replay;

use satra_plex::PlexClient;
use satra_servers::{ClientIdentity, Endpoint, PreviewIndex, ServerHttp, Source, Token};
use satra_types::{ServerId, ServerItemId, VersionId};

use crate::replay::Replay;

const BIF_START: [u8; 12] = [137, 66, 73, 70, 13, 10, 26, 10, 0, 0, 0, 0];

#[tokio::test]
async fn fetches_the_bif_index_of_an_indexed_part_only() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/plex/seek-previews.json"
    ));
    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap();

    let previews = client.seek_previews().unwrap();
    let item = ServerItemId::new("41");
    let indexed = VersionId::new("501");
    let plain = VersionId::new("502");

    let index = previews.seek_previews(&item, &indexed, 0).await.unwrap();
    let second_part = previews.seek_previews(&item, &indexed, 1).await.unwrap();
    let other_version = previews.seek_previews(&item, &plain, 0).await.unwrap();
    let missing = previews.seek_previews(&item, &indexed, 0).await.unwrap();

    assert_eq!(index, Some(PreviewIndex::Bif(BIF_START.to_vec())));
    assert_eq!(second_part, None);
    assert_eq!(other_version, None);
    assert_eq!(missing, None);

    replay.finish();
}
