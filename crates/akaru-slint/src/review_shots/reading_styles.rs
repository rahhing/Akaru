use std::{cell::Cell, env, path::PathBuf, rc::Rc, time::Duration};

use akaru_app::ProfileSettings;
use slint::{
    ComponentHandle, Image, ModelRc, PhysicalSize, VecModel,
    private_unstable_api::re_exports::LogicalRect,
};

use super::{
    Shots, browse,
    find::{all_labelled, click_labelled, labelled},
    review_window, save,
};
use crate::{
    DayPlan, DayStop, Episode, Feature, HomeData, HomeRail, Ids, MangaData, Motion, Notice,
    NovelsData, PageKind, Poster, appearance, navigation::Page, pages::notice, styles,
};

fn rows<T: Clone + 'static>(data: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(data))
}

fn waiting_places(shots: &Shots, style: &str, capture: bool) -> [LogicalRect; 2] {
    let ui = &shots.ui;
    let manga = ui.global::<MangaData>();

    manga.set_shelves(ModelRc::default());
    manga.set_feature(Feature::default());
    manga.set_notice(notice::loading());
    ui.set_rail_current(Page::Manga.rail_key());
    ui.set_page(PageKind::Manga);
    for _ in 0..5 {
        shots.pump.step();
    }
    if capture {
        let path = shots.output.join(format!("{style}-waiting.png"));

        save(&path, &shots.pump, shots.size).unwrap();
    }

    let places = if capture {
        Default::default()
    } else {
        ["Featured titles", "Shelf controls"].map(|label| labelled(ui, label))
    };

    manga.set_notice(Notice::default());
    places
}

fn reading_styles(size: PhysicalSize, capture: bool) {
    let (pump, ui, _context) = review_window(size.width, size.height);
    let output = if capture {
        let path = PathBuf::from(env::var_os("AKARU_REVIEW_SHOTS").unwrap())
            .join(format!("reading-{}", size.width));

        std::fs::create_dir_all(&path).unwrap();
        path
    } else {
        PathBuf::new()
    };

    let shots = Shots {
        pump,
        ui,
        size,
        output,
    };
    let ui = &shots.ui;

    styles::offer(ui);
    ui.global::<Motion>().set_live(false);

    let filter = env::var("AKARU_REVIEW_STYLE").unwrap_or_default();
    let slides = browse::slides();
    let cards = browse::posters(14);
    for style in styles::STYLES {
        if capture && !filter.is_empty() && !filter.split(',').any(|key| key == style.key) {
            continue;
        }

        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(ui, &settings, &[]);

        let waiting = waiting_places(&shots, style.key, capture);

        for sparse in [false, true] {
            let count = if sparse { 1 } else { 10 };
            let mut reference = None;
            let mut shelves = Vec::new();

            for (row, title) in [
                "Continue reading",
                "Planned",
                "New chapters",
                "On hold",
                "Completed",
            ]
            .iter()
            .enumerate()
            .take(if sparse { 1 } else { 5 })
            {
                let posters = (0..count)
                    .map(|i| {
                        let mut poster = cards[(row * 3 + i) % cards.len()].clone();

                        poster.id = (row * count + i) as i32;
                        if !capture && row == 0 && i == 0 {
                            poster.title = "First shelf title".into();
                        }
                        poster.season = if row == 0 {
                            format!("Chapter {} of 120", 59 - i * 5).into()
                        } else {
                            "24 chapters".into()
                        };
                        poster.format_line = poster.season.clone();
                        poster.action = if row == 0 && !sparse {
                            format!("Continue · Chapter {}", 60 - i * 5).into()
                        } else {
                            "Details".into()
                        };
                        poster.progress = if row == 0 {
                            (59 - i * 5) as f32 / 120.0
                        } else {
                            0.0
                        };
                        poster
                    })
                    .collect::<Vec<Poster>>();

                shelves.push(HomeRail {
                    row: row as i32 + 1,
                    title: (*title).into(),
                    posters: rows(posters),
                    ..Default::default()
                });
            }

            let lead = (0..count)
                .map(|i| Episode {
                    id: i as i32,
                    series: if !capture && i == 0 {
                        "First shelf title".into()
                    } else {
                        cards[i].title.clone()
                    },
                    thumbnail: slides[i % 3].banner.clone(),
                    title: "The golden light".into(),
                    progress: 0.43,
                    ..Default::default()
                })
                .collect::<Vec<_>>();
            let home = ui.global::<HomeData>();

            home.set_managed_layout(true);
            home.set_lead_continue(true);
            home.set_continue_watching(rows(lead));
            home.set_rails(rows(
                shelves
                    .iter()
                    .enumerate()
                    .map(|(i, shelf)| HomeRail {
                        row: i as i32 + 1,
                        title: if i == 0 {
                            "Continue watching".into()
                        } else {
                            shelf.title.clone()
                        },
                        posters: shelf.posters.clone(),
                        ..Default::default()
                    })
                    .collect(),
            ));
            home.set_play_id(0);

            let mut shown = slides.clone();

            shown[0].id = 0;
            browse::show_features(ui, shown);

            let day = ui.global::<DayPlan>();

            day.set_heading("Today".into());
            day.set_detail("Upcoming episodes".into());
            day.set_posters(shelves[0].posters.clone());

            let step = (size.width as f32 * 0.08).max(116.);

            day.set_stops(rows(
                (0..count)
                    .map(|i| DayStop {
                        time: format!("{}:00", 10 + i).into(),
                        x: i as f32 * step,
                        past: false,
                    })
                    .collect(),
            ));
            day.set_line_width(step * count as f32);

            let manga = ui.global::<MangaData>();
            let novels = ui.global::<NovelsData>();
            let ids = ui.global::<Ids>();
            let feature = |section, cover_only| Feature {
                section,
                reading: true,
                item: crate::Slide {
                    id: 0,
                    episodes: "Chapter 59 of 120 · Adventure".into(),
                    banner: Image::default(),
                    ..slides[0].clone()
                },
                action: if sparse {
                    Default::default()
                } else {
                    "Continue · Chapter 60".into()
                },
                count: if sparse { 1 } else { 8 },
                banner: if cover_only || sparse {
                    Image::default()
                } else {
                    slides[0].banner.clone()
                },
                previous: slides[1].banner.clone(),
                next: slides[2].banner.clone(),
                ..Default::default()
            };

            manga.set_shelves(rows(shelves.clone()));
            novels.set_shelves(rows(shelves));
            manga.set_feature(feature(ids.get_manga(), false));
            novels.set_feature(feature(ids.get_novels(), true));
            for (name, page, key) in [
                ("home", PageKind::Home, Page::Home),
                ("manga", PageKind::Manga, Page::Manga),
                ("novels", PageKind::Novels, Page::Novels),
            ] {
                ui.set_rail_current(key.rail_key());
                ui.set_page(page);
                for _ in 0..5 {
                    shots.pump.step();
                }
                if capture {
                    let path = shots.output.join(format!(
                        "{}-{name}{}.png",
                        style.key,
                        if sparse { "-sparse" } else { "" }
                    ));

                    save(&path, &shots.pump, size).unwrap();
                } else {
                    let frame = labelled(ui, "Featured titles");
                    let tools = labelled(ui, "Shelf controls");
                    let shelf = labelled(ui, "First shelf title");

                    assert!(
                        frame.size.width > 0. && frame.size.height > 0. && shelf.origin.y > 0.,
                        "{} {name}",
                        style.key
                    );
                    assert!(
                        tools.origin.y < shelf.origin.y,
                        "{} {name}: the tools stand below what they change",
                        style.key
                    );

                    if name == "manga" && !sparse {
                        assert_eq!(waiting, [frame, tools], "{}", style.key);
                    }

                    let geometry = (frame, shelf.origin.y, tools.origin.y);
                    let expected = reference.get_or_insert(geometry);

                    assert_eq!(*expected, geometry, "{} {name}", style.key);
                }
            }
        }
    }
}

#[test]
fn home_manga_and_novels_match_in_every_style() {
    reading_styles(PhysicalSize::new(2000, 1125), false);
}

#[test]
fn a_long_title_in_big_type_ends_before_the_cover_beside_it() {
    const TITLE: &str =
        "The Quiet Year I Spent as a Lighthouse Keeper and Everything That Came After";

    for (width, height) in [(880, 680), (1440, 900), (2000, 1125)] {
        let (pump, ui, _context) = review_window(width, height);
        let novels = ui.global::<NovelsData>();
        let long = Poster {
            title: TITLE.into(),
            action: "Continue · Chapter 60".into(),
            season: "Chapter 59 of 120".into(),
            progress: 0.5,
            ..browse::posters(1).remove(0)
        };
        let mut settings = ProfileSettings::default();

        styles::offer(&ui);
        ui.global::<Motion>().set_live(false);
        settings.appearance.style = "big-type".into();
        appearance::apply(&ui, &settings, &[]);
        novels.set_shelves(rows(vec![HomeRail {
            row: 1,
            title: "Continue reading".into(),
            posters: rows(vec![long]),
            ..Default::default()
        }]));
        ui.set_page(PageKind::Novels);
        for _ in 0..5 {
            pump.step();
        }

        let frame = labelled(&ui, "Featured titles");
        let cover = frame.max_x() - frame.width() * 0.22;

        for part in [TITLE, "Details", "Chapter 59 of 120"] {
            let end = labelled(&ui, part).max_x();

            assert!(end < cover, "{width}: {part} ends at {end} of {cover}");
        }
    }
}

#[test]
fn the_labels_of_a_small_cover_never_touch() {
    let (pump, ui, _context) = review_window(1440, 900);
    let novels = ui.global::<NovelsData>();
    let covers = browse::posters(10)
        .into_iter()
        .enumerate()
        .map(|(index, poster)| Poster {
            id: index as i32,
            progress: 0.4,
            progress_text: ["5/12", "1024/1200"][index % 2].into(),
            score: 82,
            score_text: "82%".into(),
            ..poster
        })
        .collect();

    styles::offer(&ui);
    ui.global::<Motion>().set_live(false);
    novels.set_shelves(rows(vec![HomeRail {
        row: 1,
        title: "Popular".into(),
        posters: rows(covers),
        ..Default::default()
    }]));
    ui.set_page(PageKind::Novels);

    let mut counted = 0;

    for style in styles::STYLES {
        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(&ui, &settings, &[]);
        for _ in 0..5 {
            pump.step();
        }

        let scores = all_labelled(&ui, "82%");
        let counts = ["5/12", "1024/1200"]
            .into_iter()
            .flat_map(|count| all_labelled(&ui, count))
            .collect::<Vec<_>>();

        let touching = counts
            .iter()
            .filter(|count| {
                let near = count.inflate(3.0, 0.0);

                scores.iter().any(|score| score.intersects(&near))
            })
            .count();

        assert_eq!(touching, 0, "{}", style.key);

        counted += usize::from(!counts.is_empty());
    }

    assert!(counted >= 5, "only {counted} styles count on their covers");
}

#[test]
#[ignore = "renders Home, Manga and Novels in each style"]
fn review_reading_styles() {
    let width = env::var("AKARU_REVIEW_WIDTH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    let height = match width {
        1440 => 900,
        1024 => 640,
        880 => 680,
        _ => width * 9 / 16,
    };

    reading_styles(PhysicalSize::new(width, height), true);
}

#[test]
fn the_reading_opening_routes_actions_to_the_active_page() {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<Motion>().set_live(false);

    let manga = ui.global::<MangaData>();
    let novels = ui.global::<NovelsData>();
    let ids = ui.global::<Ids>();
    let shelves = rows(vec![HomeRail {
        row: 1,
        title: "Continue reading".into(),
        posters: rows(browse::posters(4)),
        ..Default::default()
    }]);
    let mut feature = Feature {
        item: browse::slides()[0].clone(),
        section: ids.get_manga(),
        count: 3,
        action: "Continue · Chapter 60".into(),
        reading: true,
        ..Default::default()
    };
    let event = Rc::new(Cell::new(0));
    let observed = Rc::downgrade(&event);

    manga.on_act(move || observed.upgrade().unwrap().set(1));

    let observed = Rc::downgrade(&event);

    manga.on_select(move |id| observed.upgrade().unwrap().set(10 + id));

    let observed = Rc::downgrade(&event);

    manga.on_books(move || observed.upgrade().unwrap().set(2));

    let observed = Rc::downgrade(&event);

    novels.on_browse(move |tab, _| observed.upgrade().unwrap().set(20 + tab));

    let observed = Rc::downgrade(&event);

    novels.on_select(move |id| observed.upgrade().unwrap().set(30 + id));

    let observed = Rc::downgrade(&event);

    novels.on_act(move || observed.upgrade().unwrap().set(3));

    manga.set_shelves(shelves.clone());
    manga.set_feature(feature.clone());
    ui.set_page(PageKind::Manga);
    for _ in 0..4 {
        pump.step();
    }
    click_labelled(&pump, &ui, "Continue · Chapter 60");

    assert_eq!(event.get(), 1);

    click_labelled(&pump, &ui, "Details");

    assert_eq!(event.get(), 10 + feature.item.id);

    click_labelled(&pump, &ui, "Books");

    assert_eq!(event.get(), 2);

    feature.section = ids.get_novels();
    feature.action = "Read".into();
    novels.set_shelves(shelves);
    novels.set_feature(feature.clone());
    ui.set_page(PageKind::Novels);
    for _ in 0..4 {
        pump.step();
    }
    click_labelled(&pump, &ui, "Read");

    assert_eq!(event.get(), 3);

    click_labelled(&pump, &ui, "Web novels");

    assert_eq!(event.get(), 21);

    click_labelled(&pump, &ui, "Light novels");

    assert_eq!(event.get(), 20);

    feature.action = Default::default();
    novels.set_feature(feature.clone());
    pump.step();

    assert!(all_labelled(&ui, "Read").is_empty());

    click_labelled(&pump, &ui, "Details");

    assert_eq!(event.get(), 30 + feature.item.id);
}

#[test]
fn a_title_without_a_wide_picture_slides_out_of_the_opening() {
    let (pump, ui, _context) = review_window(1440, 900);
    let novels = ui.global::<NovelsData>();
    let section = ui.global::<Ids>().get_novels();
    let slides = browse::slides();

    let feature = |index: usize, banner: Image| Feature {
        item: slides[index].clone(),
        index: index as i32,
        count: slides.len() as i32,
        reading: true,
        section,
        banner,
        ..Default::default()
    };
    let places = |title: &str| all_labelled(&ui, title);

    ui.global::<Motion>().set_live(true);
    novels.set_shelves(rows(vec![HomeRail {
        row: 1,
        title: "Trending".into(),
        posters: rows(vec![Poster::default()]),
        ..Default::default()
    }]));
    novels.set_feature(feature(0, Image::default()));
    ui.set_page(PageKind::Novels);
    pump.pass(Duration::from_secs(1));

    let resting = labelled(&ui, &slides[0].title);

    novels.set_feature(feature(1, slides[1].banner.clone()));
    pump.pass(Duration::from_millis(80));

    let leaving = places(&slides[0].title);

    assert_eq!(leaving.len(), 1);
    assert!(leaving[0].origin.x < resting.origin.x);

    pump.pass(Duration::from_secs(1));

    let arrived = labelled(&ui, &slides[1].title);

    assert!(places(&slides[0].title).is_empty());
    assert_eq!(arrived.origin.x, resting.origin.x);
}
