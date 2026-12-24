use std::fs;

use akaru_stage::words::SHARED_FILM;
use i_slint_core::lengths::LogicalPoint;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{
    LAID_TABLET, Live, MOVEMENT, PHONE, TABLET, runs_alone, track::connect_anilist,
    watch::press_control,
};
use crate::{
    InboxPreview, MatchInboxData, PageKind, VideoData, navigation::Page, text::OWN_FOLDER,
};

const ALONE: &str = "own";
const FOLDER: &str = "Harbour Lights";
const CHOOSE: &str = "Use this number";

fn put_a_film_in(live: &Live) {
    let folder = live.folder.path();
    let inside = folder.join("Documents").join(FOLDER);

    fs::create_dir(&inside).unwrap();
    fs::copy(folder.join("props/clip-40.mkv"), inside.join(SHARED_FILM)).unwrap();
}

fn name_the_film(live: &Live) {
    let inbox = live.ui.global::<MatchInboxData>();
    let changes = || live.ui.global::<InboxPreview>().get_changes().row_count();
    let number = if live.size == TABLET {
        "AniList or TMDB"
    } else {
        "AniList or TMDB number"
    };

    live.press_named(SHARED_FILM);
    live.until("the chosen file", || inbox.get_selected() == 1);
    live.wait(MOVEMENT);

    if live.size.width < TABLET.width {
        let strip = LogicalPoint::new(live.size.width as f32 * 0.8, live.field(number).unwrap().y);

        live.drag(strip, -200.0, 0.0);
        live.wait(MOVEMENT);
    }
    live.write(number, "1");
    live.press_named(CHOOSE);
    live.until("the change", || changes() == 1);
    live.wait(MOVEMENT);
    live.take("live", "match-change");
    live.press_named("Apply");
    live.until("an empty inbox", || inbox.get_groups().row_count() == 0);
}

fn look_at_the_folders(live: &Live, picture: &str) {
    let inbox = live.ui.global::<MatchInboxData>();

    live.press_named("Library folders");
    live.until("the folders", || inbox.get_manage_roots());
    live.wait(MOVEMENT);
    live.take("live", picture);

    let folders: Vec<_> = inbox
        .get_roots()
        .iter()
        .map(|root| (root.path, root.status))
        .collect();

    assert_eq!(folders, [(OWN_FOLDER.into(), Default::default())]);
    assert!(live.named("Scan again").is_some());
    assert!(live.named("Remove").is_none());

    assert!(live.press_back());

    live.until("the closed folders", || !inbox.get_manage_roots());
    live.wait(MOVEMENT);
}

fn plays_from_its_own_folder(size: PhysicalSize) {
    let live = Live::new(size);
    let inbox = live.ui.global::<MatchInboxData>();
    let video = live.ui.global::<VideoData>();

    live.start(Page::Home, PageKind::Home);
    connect_anilist(&live);
    put_a_film_in(&live);
    live.session.router.open(Page::Home);
    live.rest();

    assert!(live.reach("Match inbox"));

    live.until("the new file", || inbox.get_groups().row_count() == 1);
    live.rest();
    live.take("live", "match-inbox");

    assert_eq!(
        inbox.get_groups().row_data(0).unwrap().path,
        format!("{OWN_FOLDER}/{FOLDER}")
    );

    look_at_the_folders(&live, "own-folder");
    name_the_film(&live);
    look_at_the_folders(&live, "own-folder-read");

    live.session.router.open(Page::library("all"));
    live.rest();
    live.take("live", "own-library");
    live.open_named(FOLDER);
    live.until("the title page", || live.ui.get_page() == PageKind::Title);
    live.rest();
    live.take("live", "own-title");
    live.find_by_scrolling(&live.starting("Play Episode 1"));
    live.press_named(&live.starting("Play Episode 1"));
    live.until("the film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.02
    });
    live.take("live", "own-player");
    press_control(&live, "Back");
    live.until("the title page again", || {
        live.ui.get_page() == PageKind::Title
    });
}

#[test]
fn a_film_in_its_own_folder_plays_on_a_phone() {
    if runs_alone(ALONE, "a_film_in_its_own_folder_plays_on_a_phone") {
        plays_from_its_own_folder(PHONE);
    }
}

#[test]
fn a_film_in_its_own_folder_plays_on_a_tablet() {
    if runs_alone(ALONE, "a_film_in_its_own_folder_plays_on_a_tablet") {
        plays_from_its_own_folder(TABLET);
    }
}

#[test]
fn a_film_in_its_own_folder_plays_on_a_laid_tablet() {
    if runs_alone(ALONE, "a_film_in_its_own_folder_plays_on_a_laid_tablet") {
        plays_from_its_own_folder(LAID_TABLET);
    }
}
