#[path = "../../../fixtures/servers/replay.rs"]
mod replay;

use satra_mediabrowser::{Dialect, MediaBrowserClient};
use satra_servers::{
    BrowseQuery, ClientIdentity, Endpoint, MediaKind, PageRequest, PlayMethod, PlaybackRequest,
    ServerHttp, Source, Token,
};
use satra_types::{ServerId, ServerItemId};

use crate::replay::Replay;

#[tokio::test]
async fn browses_tag_linked_music_and_loads_a_jellyfin_mix_and_lyrics() {
    let replay = Replay::start(include_str!(
        "../../../fixtures/servers/jellyfin/music.json"
    ));
    let client = MediaBrowserClient::connect(
        ServerHttp::new().unwrap(),
        ClientIdentity::generate(),
        Dialect::Jellyfin,
        ServerId::new("jellyfin-server"),
        "viewer",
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
    let top = music.artist_tracks(&artists[0].id, Some(12)).await.unwrap();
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
    let request = PlaybackRequest {
        kind: MediaKind::Track,
        ..PlaybackRequest::new(tracks[0].id.clone())
    };
    let stream = client
        .playback_init()
        .unwrap()
        .initialize(&request)
        .await
        .unwrap();
    let lyrics = music.lyrics(&tracks[0].id).await.unwrap();
    let absent = music.lyrics(&ServerItemId::new("absent")).await.unwrap();

    assert_eq!(artists[0].title, "Night Atlas");
    assert_eq!(albums[0].title, "Low Orbit");
    assert_eq!(tracks[0].album_title.as_deref(), Some("Low Orbit"));
    assert_eq!(
        tracks[0].artwork.poster.as_deref(),
        Some("/Items/album/Images/Primary?tag=cover")
    );
    assert_eq!(tracks[0].season, Some(2));
    assert_eq!(top[0].id, tracks[0].id);
    assert_eq!(playlist.title, "After Hours");
    assert_eq!(entries.items[0].id, tracks[0].id);
    assert_eq!(mix[0].id, tracks[0].id);
    assert_eq!(stream.method, PlayMethod::DirectPlay);
    assert_eq!(
        stream.versions[0].parts[0].stream.path(),
        "/Audio/song/stream"
    );
    assert_eq!(
        lyrics.as_deref(),
        Some("[00:01.250]Send a signal\n[00:02.180]Stay\n")
    );
    assert_eq!(absent, None);

    replay.finish();
}
