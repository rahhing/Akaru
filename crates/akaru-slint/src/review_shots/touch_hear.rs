use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    Live, PHONE, TABLET, runs_alone,
    theatre::{ALBUM, SONGS},
    watch::sign_in,
};
use crate::{MusicData, PageKind};

const ALONE: &str = "hear";

fn plays_an_album(size: PhysicalSize) {
    let live = Live::new(size);
    let theatre = live.theatre();
    let music = live.ui.global::<MusicData>();
    let song = |index: usize| music.get_current().title == SONGS[index];

    sign_in(&live, &theatre);

    assert!(live.reach("Music"));

    live.until("the Music page", || live.ui.get_page() == PageKind::Music);
    live.rest();
    live.press_named("Albums");
    live.rest();
    live.take("live", "music");
    live.open_named(&live.starting(ALBUM));
    live.until("the songs", || {
        music.get_tracks().row_count() == SONGS.len()
    });
    live.rest();
    live.take("live", "album");
    live.press_named("Play");
    live.until("the first song", || song(0) && music.get_progress() > 0.02);
    live.press_named("Open now playing");
    live.until("the open player", || music.get_expanded());
    live.wait(super::MOVEMENT);
    live.take("live", "now-playing");
    live.press_named("Lyrics");
    live.until("the lyrics", || music.get_lyrics().row_count() == 2);
    live.wait(super::MOVEMENT);
    live.take("live", "lyrics");
    live.press_named("Pause");
    live.until("the pause", || music.get_paused());
    live.press_named("Play");
    live.until("the song to go on", || !music.get_paused());
    live.press_named("Next");
    live.until("the second song", || song(1));
    live.press_named("Close now playing");
    live.until("the closed player", || !music.get_expanded());

    assert!(theatre.unknown().is_empty(), "{:#?}", theatre.unknown());
}

#[test]
fn an_album_plays_on_a_phone() {
    if runs_alone(ALONE, "an_album_plays_on_a_phone") {
        plays_an_album(PHONE);
    }
}

#[test]
fn an_album_plays_on_a_tablet() {
    if runs_alone(ALONE, "an_album_plays_on_a_tablet") {
        plays_an_album(TABLET);
    }
}
