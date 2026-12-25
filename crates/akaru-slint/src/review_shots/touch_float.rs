use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_stage::Service;
use slint::{ComponentHandle, PhysicalSize};

use super::{
    LAID_TABLET, Live, PHONE, TABLET, runs_alone,
    watch::{open_series, play, show_controls, sign_in, starts_over},
};
use crate::{PlayerStyle, VideoData};

const ALONE: &str = "float";
const BUTTON: &str = "Picture in picture";
const NOTICE: &str = "Playing in the small window";
const WAY_BACK: &str = "Watch here";
const WAY_BACK_ABOVE: &str = "Restore video";
const LAST_PART: f32 = 0.9;
const LONGER_THAN_CONTROLS_STAY: Duration = Duration::from_secs(5);
const A_FADE: Duration = Duration::from_millis(600);
const LOOKS: [PlayerStyle; 3] = [
    PlayerStyle::Islands,
    PlayerStyle::Floating,
    PlayerStyle::BigType,
];

fn stays_clear_of_its_neighbours(live: &Live) {
    let button = live.placed_named(BUTTON).unwrap();
    let neighbours = [
        "Back",
        "Subtitles",
        "Audio",
        "Settings",
        "Full screen",
        "Episodes",
        "Play",
        "Pause",
    ];

    assert!(button.width() >= 44.0 && button.height() >= 44.0);
    assert!(button.min_x() >= 0.0 && button.max_x() <= live.size.width as f32);

    for name in neighbours {
        if let Some(neighbour) = live.placed_named(name) {
            assert!(!button.intersects(&neighbour), "{name}");
        }
    }
}

fn the_page_says_where_the_film_is(upright: PhysicalSize, laid: PhysicalSize) {
    let mut live = Live::new(upright);

    sign_in(&live, Service::Jellyfin);
    open_series(&live);
    play(&live, 0);

    let ui = live.ui.clone_strong();
    let video = ui.global::<VideoData>();
    let asked = Rc::new(Cell::new(0));

    video.on_toggle_pip({
        let asked = asked.clone();

        move || asked.set(asked.get() + 1)
    });

    assert!(live.named(BUTTON).is_none());

    video.set_small_window_offered(true);

    for (index, look) in LOOKS.into_iter().enumerate() {
        for size in [upright, laid] {
            let way = if size == upright {
                "upright"
            } else {
                "sideways"
            };

            starts_over(&live);
            live.turn(size);
            video.set_style(look);
            show_controls(&live);
            live.take("live", &format!("float-{index}-{way}-button"));
            stays_clear_of_its_neighbours(&live);

            let before = asked.get();

            live.press_named(BUTTON);

            assert_eq!(asked.get(), before + 1);

            video.set_small_window(true);
            video.set_pip_active(true);
            live.wait(LONGER_THAN_CONTROLS_STAY);
            live.take("live", &format!("float-{index}-{way}-notice"));

            assert!(video.get_controls_visible());
            assert!(live.placed_named(NOTICE).is_some());

            live.press_named(WAY_BACK);

            assert_eq!(asked.get(), before + 2);

            live.press_named(WAY_BACK_ABOVE);

            assert_eq!(asked.get(), before + 3);

            video.set_small_window(false);
            video.set_pip_active(false);
            live.wait(A_FADE);

            assert!(live.placed_named(NOTICE).is_none());
        }
    }

    makes_room_for_the_next_episode(&live);

    let before = asked.get();

    live.press_named(WAY_BACK_ABOVE);

    assert_eq!(asked.get(), before + 1);
}

fn makes_room_for_the_next_episode(live: &Live) {
    let video = live.ui.global::<VideoData>();

    video.set_small_window(true);
    video.set_pip_active(true);
    show_controls(live);
    video.invoke_seek_to(LAST_PART);
    live.until("the next episode", || !video.get_up_next().is_empty());
    live.wait(A_FADE);
    live.take("live", "float-next");

    let card = live.placed_named("Play now").unwrap();
    let words = live.placed_named(WAY_BACK);

    assert!(words.is_none_or(|words| !words.intersects(&card)));
    assert_eq!(words.is_none(), live.size.height < 500);
}

#[test]
fn the_page_behind_the_small_window_says_so_on_a_phone() {
    if runs_alone(ALONE, "the_page_behind_the_small_window_says_so_on_a_phone") {
        the_page_says_where_the_film_is(PHONE, PhysicalSize::new(PHONE.height, PHONE.width));
    }
}

#[test]
fn the_page_behind_the_small_window_says_so_on_a_tablet() {
    if runs_alone(
        ALONE,
        "the_page_behind_the_small_window_says_so_on_a_tablet",
    ) {
        the_page_says_where_the_film_is(TABLET, LAID_TABLET);
    }
}
