use std::{cell::RefCell, rc::Rc, time::Duration};

use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, VecModel, platform::WindowEvent};

use super::{
    Shots, hover_seek_bar, motion::motion_shots, music_card, review_live_tv, review_music,
    review_window, still,
};
use crate::{MenuRow, Motion, MusicData, PageKind, ShellLayout, VideoData, VideoMenuKind};

#[test]
fn frost_tracks_the_menu_only_while_moving() {
    let (pump, ui, _context) = review_window(1024, 640);
    let video = ui.global::<VideoData>();
    let history = Rc::new(RefCell::new(Vec::new()));
    let reported = history.clone();

    video.on_frost_changed(move |regions| {
        reported
            .borrow_mut()
            .push(regions.iter().filter(|r| r.width > 0.0).collect::<Vec<_>>());
    });

    let advance = |ms| {
        pump.clock.set(pump.clock.get() + Duration::from_millis(ms));
        pump.step();
    };

    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Player);
    video.set_diagnostics("Software video".into());
    video.set_menu_rows(ModelRc::new(VecModel::from(vec![MenuRow::default(); 5])));
    pump.run_for(Duration::from_secs(2));
    video.set_menu(VideoMenuKind::Settings);
    advance(1);
    advance(45);

    let opening = history.borrow().last().unwrap().clone();

    assert_eq!(opening.len(), 2);
    assert!((307.0..320.0).contains(&opening[1].width));

    advance(500);
    advance(20);

    let open = history.borrow().last().unwrap().clone();

    assert_eq!(open[1].width, 320.0);
    assert_eq!(open[0].x, open[1].x);
    assert_eq!(open[0].y + open[0].height + 6.0, open[1].y);

    let count = history.borrow().len();

    video.set_progress(0.7);
    video.set_time_text("00:07".into());
    advance(200);

    assert_eq!(history.borrow().len(), count);

    video.set_menu(VideoMenuKind::None);
    advance(1);
    advance(40);

    let closing = history.borrow().last().unwrap().clone();

    assert_eq!(closing.len(), 2);
    assert!(closing[1].width < open[1].width);

    advance(200);

    assert!(history.borrow().last().unwrap().is_empty());

    ui.global::<ShellLayout>().set_reduced_motion(true);
    video.set_menu(VideoMenuKind::Audio);
    advance(1);

    let audio = history.borrow().last().unwrap().clone();

    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].width, 320.0);

    video.set_menu(VideoMenuKind::None);
    advance(1);

    assert!(history.borrow().last().unwrap().is_empty());
}

fn player(shots: &Shots, strips: bool) {
    let video = shots.ui.global::<VideoData>();

    shots.ui.set_page(PageKind::Player);
    video.set_controls_visible(true);
    video.set_episode_title("Second Signal".into());
    video.set_series_title("Orbit of Ash · S1 E2".into());
    video.set_still(still(130));
    video.set_time_text("08:12 / 24:00".into());
    video.set_progress(0.34);
    video.set_buffered(0.65);
    video.set_menu_rows(ModelRc::new(VecModel::from(
        [
            "Skip intros",
            "Skip recaps",
            "Skip credits",
            "Play next episode",
            "Shaders",
            "Picture",
            "Chapters",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, label)| MenuRow {
            key: index as i32,
            label: label.into(),
            detail: ["On", "Off", "Off", "On", "Off", "Fit", "3"][index].into(),
            selected: index == 0 || index == 3,
            heading: false,
        })
        .collect::<Vec<_>>(),
    )));
    video.set_diagnostics("Software video".into());
    shots.take("controls.png");
    video.set_menu(VideoMenuKind::Settings);
    if strips {
        shots.strip("menu-in", 12);
    }
    shots.take("settings.png");
    video.set_menu(VideoMenuKind::None);
    if strips {
        shots.strip("menu-out", 6);
    }
    video.set_preview_image(still(210));
    video.set_thumbnails_ready(true);
    video.set_preview_time("12:00".into());
    video.set_preview_chapter("Chapter 2".into());
    hover_seek_bar(shots, 0.5);
    shots.take("preview.png");
    if strips {
        hover_seek_bar(shots, 0.75);
        shots.strip("seek", 6);
    }
    shots.ui.window().dispatch_event(WindowEvent::PointerExited);
    video.set_skip_label("Skip credits".into());
    video.set_up_next("S01 E03".into());
    video.set_next_title("A quiet morning".into());
    video.set_next_art(still(200));
    video.set_countdown(7);
    if strips {
        shots.strip("next", 12);
    }
    shots.take("next.png");
    video.set_skip_label("".into());
    video.set_up_next("".into());
    video.set_next_art(Default::default());
    video.set_controls_visible(false);
    if strips {
        shots.strip("hide", 6);
    }
    shots.take("hidden.png");
    video.set_controls_visible(true);
    video.set_flash_visible(true);
    if strips {
        shots.strip("show", 12);
    }
    video.set_flash_visible(false);
    video.set_compact(true);
    shots.take("compact.png");
    video.set_compact(false);
}

fn render(width: u32, height: u32) {
    let shots = motion_shots(&format!("media-{width}"), PhysicalSize::new(width, height)).unwrap();
    let strips = width == 1024;

    player(&shots, strips);
    review_music(&shots);
    if strips {
        let data = shots.ui.global::<MusicData>();

        data.set_visible(true);
        shots.take("mini.png");
        data.set_expanded(true);
        shots.strip("expand", 15);
        data.set_current(music_card("Passenger Lights", "Soft Weather", 3));
        shots.strip("cover", 13);
        data.set_queue_open(true);
        shots.strip("queue", 12);
        data.set_queue_open(false);
        data.set_expanded(false);
        shots.strip("minimize", 7);
        data.set_visible(false);
    }
    review_live_tv(&shots);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_compact() {
    render(1024, 640);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_regular() {
    render(1440, 900);
}

#[test]
#[ignore = "renders media pages into AKARU_REVIEW_SHOTS"]
fn media_wide() {
    render(1920, 1080);
}
