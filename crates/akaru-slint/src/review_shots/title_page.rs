use std::{cell::Cell, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, Image, ModelRc, PhysicalSize, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

use super::{
    Shots, motion::motion_shots, music_art, review_window, source_browser::set_releases, still,
    strings,
};
use crate::{
    AppWindow, EpisodeRow, Motion, PageKind, SeasonPill, ShellLayout, StreamingData, TitleData,
    TitleHeader,
};

const EPISODES: i32 = 240;

fn white_banner() -> Image {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(960, 540);

    pixels
        .make_mut_slice()
        .fill(Rgba8Pixel::new(255, 255, 255, 255));

    Image::from_rgba8(pixels)
}

fn show_series(ui: &AppWindow, banner: Image) {
    let data = ui.global::<TitleData>();
    let pill = |label: &str, art| SeasonPill {
        label: label.into(),
        detail: "120 episodes".into(),
        cover: music_art(art, false),
        has_metadata: true,
        ..Default::default()
    };
    let episodes = (1..=EPISODES)
        .map(|number| EpisodeRow {
            key: number,
            number,
            label: format!("Episode {number}").into(),
            title: "Outer reef".into(),
            summary: "Fog settles around the lighthouse.".into(),
            length: "24 min".into(),
            thumbnail: if number % 2 == 0 {
                music_art(2, false)
            } else {
                still(132)
            },
            watched: number < 4,
            playable: true,
            ..Default::default()
        })
        .collect::<Vec<_>>();

    ui.set_page(PageKind::Title);
    data.set_header(TitleHeader {
        id: 700,
        title: "Northern Wind".into(),
        kind: "Show".into(),
        format_line: "2022 · Show".into(),
        progress_text: "3".into(),
        total_text: "240".into(),
        play_label: "Resume S1 E4".into(),
        synopsis: "A coastal expedition charts the islands beyond the northern ridge. "
            .repeat(8)
            .into(),
        cover: music_art(1, false),
        banner,
        playable: true,
        seasons: strings(&["Season 1", "Season 2"]),
        season_items: ModelRc::new(VecModel::from(vec![
            pill("Season 1", 0),
            pill("Season 2", 2),
        ])),
        ..Default::default()
    });
    data.set_episodes(ModelRc::new(VecModel::from(episodes)));
    data.set_current_key(4);
    data.set_source_name("Plex · Home server".into());
}

#[test]
fn description_stays_readable_on_a_white_backdrop() {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    show_series(&ui, white_banner());
    pump.run_for(Duration::from_secs(1));

    let pixels = pump.pixels.borrow();
    let title_top = ui.global::<ShellLayout>().get_page_top() as usize + 38;

    let brightest_unlettered = (700..970)
        .flat_map(|x| (title_top..title_top + 36).map(move |y| (x, y)))
        .map(|(x, y)| pixels[y * 1440 + x].r)
        .max()
        .unwrap();
    let open_picture = pixels[260 * 1440 + 1400].r;

    assert!(brightest_unlettered < 90, "{brightest_unlettered}");
    assert!(open_picture > 140, "{open_picture}");
}

#[test]
fn source_panel_keeps_its_rows_until_it_has_left() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<TitleData>();
    let browser = ui.global::<StreamingData>();
    let closed = Rc::new(Cell::new(0));
    let count = closed.clone();
    let advance = |frames| {
        for _ in 0..frames {
            pump.step();
        }
    };

    ui.global::<Motion>().set_live(true);
    show_series(&ui, still(120));
    data.on_sources_closed(move || count.set(count.get() + 1));
    browser.set_available(true);
    set_releases(&ui, 2);
    data.set_source_drawer(true);
    advance(60);

    assert_eq!(closed.get(), 0);

    data.set_source_drawer(false);
    advance(3);

    assert_eq!(closed.get(), 0);

    advance(30);

    assert_eq!(closed.get(), 1);
}

fn title_strips(folder: &str, width: u32, height: u32) {
    let shots: Shots = motion_shots(folder, PhysicalSize::new(width, height)).unwrap();
    let data = shots.ui.global::<TitleData>();

    show_series(&shots.ui, still(120));
    shots.pump.run_for(Duration::from_secs(2));
    shots.take("show.png");

    data.set_expanded(true);
    shots.strip("description-open", 12);
    data.set_expanded(false);
    data.set_tab(4);
    shots.strip("details", 14);
    data.set_tab(0);
    data.set_season(1);
    shots.strip("season", 14);

    data.set_scroll(-4000.0);
    shots.pump.run_for(Duration::from_secs(1));
    shots.take("far-down.png");
    data.set_scroll(0.0);

    shots.ui.global::<StreamingData>().set_available(true);
    set_releases(&shots.ui, 2);
    data.set_source_drawer(true);
    shots.strip("sources-open", 12);
    data.set_source_drawer(false);
    shots.strip("sources-close", 6);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_wide() {
    title_strips("title-1920", 1920, 1080);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_regular() {
    title_strips("title-1440", 1440, 900);
}

#[test]
#[ignore = "renders the title page into AKARU_REVIEW_SHOTS"]
fn review_title_page_compact() {
    title_strips("title-1024", 1024, 640);
}
