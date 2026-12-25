use std::time::Duration;

use akaru_stage::{Service, words::EPISODES};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, plex, runs_alone, watch};
use crate::{TitleData, TitleMenu};

const ALONE: &str = "mark";
const HELD: Duration = Duration::from_millis(650);
const CHOSEN: usize = 1;

fn marked_episodes(live: &Live) -> Vec<usize> {
    live.ui
        .global::<TitleData>()
        .get_episodes()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.watched)
        .map(|(index, _)| index)
        .collect()
}

fn choose(live: &Live, row: &str, answer: &str) {
    live.find_by_scrolling(row);
    live.hold(live.named(row).unwrap().center(), HELD);
    live.until("the menu of the episode", || {
        live.ui.global::<TitleMenu>().get_open()
    });
    live.wait(super::MOVEMENT);
    live.take("live", &answer.to_lowercase().replace(' ', "-"));
    live.press_named(answer);
}

fn marks_of(live: &Live, server: Service) -> Vec<(String, String, Option<String>)> {
    live.stage
        .heard(server)
        .into_iter()
        .filter(|heard| heard.path.contains("PlayedItems") || heard.path.contains("scrobble"))
        .map(|heard| (heard.method, heard.path, heard.query.get("key").cloned()))
        .collect()
}

fn marks_one_episode(size: PhysicalSize, server: Service) {
    let live = Live::new(size);
    let unwatched = format!("Play Episode {}, {}", CHOSEN + 1, EPISODES[CHOSEN]);
    let watched = format!("{unwatched}, watched");

    if server == Service::Plex {
        plex::sign_in(&live);
    } else {
        watch::sign_in(&live, server);
    }
    watch::open_series(&live);

    assert!(marked_episodes(&live).is_empty());

    choose(&live, &unwatched, "Mark as watched");
    live.until("the watched episode", || live.named(&watched).is_some());

    assert_eq!(marked_episodes(&live), [CHOSEN]);

    live.wait(super::MOVEMENT);
    live.take("live", "one-watched");
    choose(&live, &watched, "Mark as unwatched");
    live.until("the unwatched episode", || live.named(&unwatched).is_some());

    assert!(marked_episodes(&live).is_empty());

    let expected = match server {
        Service::Plex => [
            ("GET", "/:/scrobble", Some("31")),
            ("GET", "/:/unscrobble", Some("31")),
        ],
        Service::Emby => [
            ("POST", "/Users/viewer/PlayedItems/episode-1", None),
            ("DELETE", "/Users/viewer/PlayedItems/episode-1", None),
        ],
        _ => [
            ("POST", "/UserPlayedItems/episode-1", None),
            ("DELETE", "/UserPlayedItems/episode-1", None),
        ],
    }
    .map(|(method, path, key)| (method.to_owned(), path.to_owned(), key.map(str::to_owned)));

    assert_eq!(marks_of(&live, server), expected);

    live.was_understood_by(server);
}

#[test]
fn one_episode_is_marked_on_jellyfin_on_a_phone() {
    if runs_alone(ALONE, "one_episode_is_marked_on_jellyfin_on_a_phone") {
        marks_one_episode(PHONE, Service::Jellyfin);
    }
}

#[test]
fn one_episode_is_marked_on_emby_on_a_phone() {
    if runs_alone(ALONE, "one_episode_is_marked_on_emby_on_a_phone") {
        marks_one_episode(PHONE, Service::Emby);
    }
}

#[test]
fn one_episode_is_marked_on_plex_on_a_phone() {
    if runs_alone(ALONE, "one_episode_is_marked_on_plex_on_a_phone") {
        marks_one_episode(PHONE, Service::Plex);
    }
}
