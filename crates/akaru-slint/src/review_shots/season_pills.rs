use super::*;
use crate::SeasonPill;

#[test]
fn season_pills_narrow() {
    check_season_pills(1024, 640);
}

#[test]
fn season_pills_full() {
    check_season_pills(1440, 900);
}

fn check_season_pills(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);

    let data = ui.global::<TitleData>();
    let show_cover = music_art(1, false);
    let show_banner = still(120);
    let s1_cover = music_art(0, false);
    let s1_banner = still(132);
    let s2_cover = music_art(2, false);
    let s2_banner = still(176);

    let base_header = TitleHeader {
        id: 700,
        title: "Northern Wind".into(),
        format_line: "2022 - Show".into(),
        progress_text: "4".into(),
        total_text: "26".into(),
        status: "Watching".into(),
        studio: "Studio North".into(),
        score: 84,
        score_text: "8.4".into(),
        genres: ModelRc::new(VecModel::from(vec![
            "Adventure".into(),
            "Drama".into(),
            "Mystery".into(),
        ])),
        synopsis: "A coastal expedition charts the islands beyond the northern ridge before winter closes the sea."
            .into(),
        kind: "Show".into(),
        cover: show_cover.clone(),
        banner: show_banner.clone(),
        playable: true,
        in_library: true,
        play_label: "Play episode 5".into(),
        seasons: strings(&["Season 1", "The Storm Gate", "Specials"]),
        season_items: ModelRc::new(VecModel::from(vec![
            SeasonPill {
                label: "Season 1".into(),
                detail: "2022 · 12 ep".into(),
                badge: "1".into(),
                cover: s1_cover.clone(),
                cover_url: "season-1-cover".into(),
                has_metadata: true,
            },
            SeasonPill {
                label: "The Storm Gate".into(),
                detail: "2024 · 12 ep".into(),
                badge: "2".into(),
                cover: s2_cover.clone(),
                cover_url: "season-2-cover".into(),
                has_metadata: true,
            },
            SeasonPill {
                label: "Specials".into(),
                detail: "2 ep".into(),
                badge: "S".into(),
                cover: Image::default(),
                cover_url: "".into(),
                has_metadata: false,
            },
        ])),
        ..TitleHeader::default()
    };

    let apply_season = {
        let base = base_header.clone();
        let s1_cover = s1_cover.clone();
        let s1_banner = s1_banner.clone();
        let s2_cover = s2_cover.clone();
        let s2_banner = s2_banner.clone();

        move |index: i32| {
            let mut next = base.clone();

            match index {
                0 => {
                    next.cover = s1_cover.clone();
                    next.banner = s1_banner.clone();
                    next.season_title = "Season 1".into();
                    next.format_line = "2022 · Show".into();
                    next.progress_text = "4".into();
                    next.total_text = "12".into();
                    next.season_synopsis =
                        "The first crossing sets sail from Harbor Town and maps the outer reefs."
                            .into();
                    next.season_unseen = false;
                    next.season_identity = "season:0".into();
                }
                1 => {
                    next.cover = s2_cover.clone();
                    next.banner = s2_banner.clone();
                    next.season_title = "The Storm Gate".into();
                    next.format_line = "2024 · Show".into();
                    next.progress_text = "0".into();
                    next.total_text = "12".into();
                    next.season_synopsis =
                        "Beyond the storm gate, the crew uncovers a submerged observatory beneath the ice."
                            .into();
                    next.season_unseen = true;
                    next.season_identity = "season:1".into();
                }
                _ => {}
            }

            next
        }
    };

    data.set_episodes(ModelRc::new(VecModel::from(vec![
        crate::EpisodeRow {
            key: 1,
            number: 1,
            label: "Episode 1".into(),
            title: "Harbor Departure".into(),
            summary: "The fleet leaves port at first light.".into(),
            thumbnail: still(132),
            length: "24m".into(),
            playable: true,
            ..crate::EpisodeRow::default()
        },
        crate::EpisodeRow {
            key: 2,
            number: 2,
            label: "Episode 2".into(),
            title: "Outer Reef".into(),
            summary: "Fog settles around the lighthouse.".into(),
            thumbnail: still(144),
            length: "24m".into(),
            playable: true,
            ..crate::EpisodeRow::default()
        },
    ])));
    data.set_season(0);
    data.set_header(apply_season(0));

    let ui_weak = ui.as_weak();

    data.on_select_season(move |index| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.global::<TitleData>().set_header(apply_season(index));
        }
    });

    let capture = |name: &str| {
        pump.run_for(Duration::from_millis(450));
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            let folder = PathBuf::from(dir);

            std::fs::create_dir_all(&folder).unwrap();
            save(
                &folder.join(format!("season-pills-{width}-{name}.png")),
                &pump,
                PhysicalSize::new(width, height),
            )
            .unwrap();
        }
        pump.pixels.borrow().clone()
    };

    let s1_pixels = capture("s1");

    data.set_season(1);
    data.invoke_select_season(1);

    let s2_pixels = capture("s2");

    assert_ne!(s1_pixels, s2_pixels, "switching seasons must update header");
    assert_eq!(data.get_header().season_title, "The Storm Gate");
    assert_eq!(data.get_header().total_text, "12");
    assert_eq!(data.get_header().format_line, "2024 · Show");

    ui.global::<SettingsData>()
        .set_hide_spoiler_descriptions(true);

    let s2_masked = capture("s2-spoiler-masked");

    assert_ne!(
        s2_pixels, s2_masked,
        "spoiler protection must hide unseen season synopsis"
    );

    ui.global::<SettingsData>()
        .set_hide_spoiler_descriptions(false);

    data.set_season(2);
    data.invoke_select_season(2);
    pump.run_for(Duration::from_millis(200));

    assert_eq!(data.get_header().season_title, "");
    assert_eq!(data.get_header().total_text, "26");

    let ids = ui.global::<Ids>();
    let focus = ui.global::<FocusState>();

    focus.set_section(ids.get_title());
    focus.set_row(ids.get_title_seasons_row());
    focus.set_item(1);
    focus.set_index(1);
    focus.set_visible(true);
    pump.step();
    focus.set_visible(false);

    let mut plain = base_header;

    plain.seasons = strings(&["Season 1", "Season 2", "Specials"]);
    plain.season_items = ModelRc::default();
    data.set_season(0);
    data.set_header(plain);

    let plain_pixels = capture("plain");

    assert_ne!(
        s1_pixels, plain_pixels,
        "shows without per-season metadata must render plain segmented switcher"
    );
}
