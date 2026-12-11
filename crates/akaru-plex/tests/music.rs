#[path = "../../../fixtures/servers/replay.rs"]
mod replay;

use akaru_plex::PlexClient;
use akaru_servers::{
    BrowseQuery, ClientIdentity, Endpoint, MediaKind, PageRequest, ServerHttp, Source, Token,
};
use akaru_types::{ServerId, ServerItemId};

use crate::replay::Replay;

#[tokio::test]
async fn browses_music_and_loads_a_seeded_mix_and_plex_lyrics() {
    let replay = Replay::start(include_str!("../../../fixtures/servers/plex/music.json"));
    let client = PlexClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        ServerId::new("plex-server"),
        vec![Endpoint::lan_http(replay.base.clone())],
        Token::new("test-token"),
    )
    .await
    .unwrap();
    let browse = client.browse().unwrap();
    let music = client.music().unwrap();
    let libraries = browse.libraries().await.unwrap();
    let query = BrowseQuery {
        kind: Some(MediaKind::Artist),
        ..BrowseQuery::default()
    };

    let artists = browse
        .library_items(&libraries[0].id, &query)
        .await
        .unwrap()
        .items;
    let albums = music.albums(&artists[0].id).await.unwrap();
    let tracks = music.tracks(&albums[0].id).await.unwrap();
    let playlists = music
        .music_playlists(PageRequest::default())
        .await
        .unwrap()
        .items;
    let playlist = music
        .music_playlist(&playlists[0].id)
        .await
        .unwrap()
        .unwrap();
    let entries = browse
        .playlist_items(&playlist.id, PageRequest::default())
        .await
        .unwrap();
    let mix = music.instant_mix(&albums[0].id).await.unwrap();
    let lyrics = music.lyrics(&tracks[0].id).await.unwrap();

    assert_eq!(libraries[0].kind, MediaKind::Artist);
    assert_eq!(artists[0].title, "Night Atlas");
    assert_eq!(albums[0].title, "Low Orbit");
    assert_eq!(
        tracks
            .iter()
            .map(|track| track.title.as_str())
            .collect::<Vec<_>>(),
        ["Signal", "Evening"]
    );
    assert_eq!(tracks[0].series_title.as_deref(), Some("Night Atlas"));
    assert_eq!(tracks[0].album_title.as_deref(), Some("Low Orbit"));
    assert_eq!(
        tracks[0].artwork.poster.as_deref(),
        Some("/library/metadata/91/thumb/1")
    );
    assert_eq!(playlist.title, "After Hours");
    assert_eq!(entries.items[0].id, ServerItemId::new("101"));
    assert_eq!(mix[0].id, tracks[0].id);
    assert_eq!(lyrics.as_deref(), Some("[00:01.250]Send a signal & stay\n"));

    replay.finish();
}
