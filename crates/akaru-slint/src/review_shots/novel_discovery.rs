use std::{cell::Cell, env, fs, path::PathBuf, rc::Rc, time::Duration};

use akaru_app::{NOVEL_GENRES, NovelCatalogue, NovelKind, ProfileSettings, WebNovel};
use slint::{
    ComponentHandle, Image, ModelRc, PhysicalSize, Rgba8Pixel, SharedPixelBuffer, VecModel,
    platform::WindowEvent,
};

use super::{
    Shots, art,
    find::{all_labelled, click, click_labelled, labelled, middle},
    review_window, save, size_in_hand, strings,
};
use crate::{
    Feature, FocusState, HomeRail, HoverCard, Ids, Motion, Notice, NovelsData, PageKind, Poster,
    ShellLayout, Slide, appearance, form,
    navigation::Page,
    pages::{notice, novels::catalogue::show_details},
    styles, text,
};

const TITLES: [&str; 16] = [
    "The Tidekeeper’s Atlas",
    "Those Who Cross the Moon",
    "The Last Wild Orchard",
    "Glass Above the Clouds",
    "A Thief of Tomorrows",
    "Tales of the Floating Isles",
    "North of Morning",
    "A Letter in Winter",
    "Where Lanterns Sleep",
    "The Library of Rain",
    "The City Without Birds",
    "Starfall Express",
    "The Seventh Bell",
    "Paper Wings",
    "A Whisper of Snow",
    "The Far Shore",
];
const STORY: &str = "Each spring, a mapmaker charts the islands that rise out of the bay. This year a lighthouse appears on the horizon, and its keeper has a map of a city no one remembers.";

fn rows<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn landscape(index: usize, wide: bool) -> Image {
    let (width, height) = if wide { (960, 420) } else { (180, 264) };

    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let skies = [
        [96, 157, 166],
        [234, 170, 114],
        [157, 142, 188],
        [204, 210, 166],
        [222, 152, 145],
        [138, 176, 203],
    ];
    let [red, green, blue] = skies[index % skies.len()];
    let shift = index as u32 * 37;
    let sun = width * (50 + shift % 36) / 100;

    for (n, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = n as u32 % width;
        let y = n as u32 / width;
        let ridge = (x + shift) % width;
        let shore = height * 3 / 5 + (x + shift).abs_diff(width / 2) % height / 5;

        let reflection = x.abs_diff(sun) < height / 10 && (y + shift) % 12 < 3;
        let color = if y > height * 4 / 5 + (width - x) * height / width / 6 {
            [24, 33, 48]
        } else if y > height * 7 / 10 {
            if reflection {
                [239, 207, 146]
            } else {
                [red / 2, green / 2, blue / 2 + 40]
            }
        } else if y > shore {
            [37, 62, 81]
        } else if y > height / 3 + ridge.abs_diff(width / 2) * height / width / 2 {
            [red / 2, green / 2 + 16, blue / 2 + 24]
        } else if x.abs_diff(sun).pow(2) + y.abs_diff(height / 3).pow(2) < (height / 7).pow(2) {
            [255, 238, 188]
        } else {
            [red, green, blue]
        };

        *pixel = Rgba8Pixel::new(color[0], color[1], color[2], 255);
    }

    Image::from_rgba8(buffer)
}

fn posters(covers: &[Image], start: usize, count: usize) -> ModelRc<Poster> {
    rows(
        (start..start + count)
            .map(|id| {
                let title = TITLES[id % TITLES.len()];
                let number = id / TITLES.len();
                let detail = format!("{} · Fantasy", 2025 - id % 11);

                Poster {
                    id: id as i32,
                    title: if number == 0 {
                        title.into()
                    } else {
                        format!("{title} · {}", number + 1).into()
                    },
                    season: detail.as_str().into(),
                    format_line: detail.into(),
                    action: "Details".into(),
                    cover: covers[id % covers.len()].clone(),
                    ..Default::default()
                }
            })
            .collect(),
    )
}

fn capture(shots: &Shots, style: &str, name: &str) {
    for _ in 0..5 {
        shots.advance(Duration::from_millis(150));
    }
    save(
        &shots.output.join(format!("{style}-{name}.png")),
        &shots.pump,
        shots.pump.window.size(),
    )
    .unwrap();
}

#[test]
fn the_heading_of_a_loading_shelf_opens_its_list_in_every_style() {
    let (pump, ui, _context) = review_window(1600, 2400);
    let data = ui.global::<NovelsData>();
    let titles = ["Trending", "Popular"];
    let places = (1..).zip(titles);

    let opened = Rc::new(Cell::new(0));
    let seen = opened.clone();

    ui.global::<ShellLayout>().set_reduced_motion(true);
    styles::offer(&ui);
    data.set_genres(strings(NOVEL_GENRES));
    data.set_shelves(rows(
        places
            .clone()
            .map(|(row, title)| HomeRail {
                row,
                title: title.into(),
                loading: true,
                ..Default::default()
            })
            .collect(),
    ));
    data.on_see_all(move |row| seen.set(row));
    ui.set_page(PageKind::Novels);

    for style in styles::STYLES {
        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(&ui, &settings, &[]);
        data.set_scroll(0.);
        pump.pass(Duration::from_millis(100));

        for (row, title) in places.clone() {
            for shelf in all_labelled(&ui, &format!("Show {title}")) {
                click(&pump, &ui, middle(shelf));
                pump.pass(Duration::from_millis(100));
            }
            click_labelled(&pump, &ui, &format!("Open {title}"));

            assert_eq!(opened.replace(0), row, "{}: {title}", style.key);
        }
    }
}

#[test]
fn a_preview_leaves_when_the_list_scrolls() {
    let (pump, ui, _context) = review_window(1600, 900);
    let data = ui.global::<NovelsData>();
    let preview = ui.global::<HoverCard>();
    let covers = [landscape(0, false)];

    styles::offer(&ui);
    data.set_grid_cards(posters(&covers, 0, 45));
    data.set_grid(true);
    ui.set_page(PageKind::Novels);
    pump.pass(Duration::from_millis(400));

    let position = middle(labelled(&ui, TITLES[1]));

    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    pump.pass(Duration::from_millis(1500));

    assert!(preview.get_open());

    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.,
        delta_y: -240.,
    });
    pump.pass(Duration::from_millis(300));

    assert!(data.get_grid_scroll() < 0.);
    assert!(!preview.get_open());
}

#[test]
fn the_genres_make_room_for_the_other_facts_of_a_novel() {
    let (pump, ui, _context) = review_window(1600, 900);
    let data = ui.global::<NovelsData>();
    let facts = [
        "2012",
        "Winter Quill, A Writer Under Another Name",
        "8 Volumes (Complete)",
        "Action, Adventure, Comedy, Drama, Fantasy, Historical, Mystery, Romance, Supernatural",
    ];

    ui.global::<ShellLayout>().set_reduced_motion(true);
    styles::offer(&ui);
    data.set_title(TITLES[0].into());
    data.set_score_text("8.15 · 294 votes".into());
    data.set_facts(text::facts(facts.map(String::from)));
    data.set_entry(true);
    ui.set_page(PageKind::Novels);

    for style in styles::STYLES {
        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(&ui, &settings, &[]);
        pump.pass(Duration::from_millis(100));

        let places = facts
            .iter()
            .flat_map(|fact| all_labelled(&ui, fact))
            .collect::<Vec<_>>();
        let gaps = places
            .windows(2)
            .map(|pair| pair[1].min_x() - pair[0].max_x())
            .collect::<Vec<_>>();

        assert!(places.len() >= 3, "{}: {places:?}", style.key);
        assert!(
            gaps.iter()
                .all(|gap| *gap > 4. && (gap - gaps[0]).abs() <= 1.),
            "{}: {gaps:?}",
            style.key
        );
    }
}

#[test]
fn a_preview_leaves_with_its_list() {
    let (pump, ui, _context) = review_window(1600, 900);
    let data = ui.global::<NovelsData>();
    let preview = ui.global::<HoverCard>();
    let covers = [landscape(0, false)];

    styles::offer(&ui);
    data.set_grid_cards(posters(&covers, 0, 45));
    data.set_grid(true);
    ui.set_page(PageKind::Novels);
    pump.pass(Duration::from_millis(400));

    let position = middle(labelled(&ui, TITLES[1]));

    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    pump.pass(Duration::from_millis(1500));

    assert!(preview.get_open());

    data.set_grid(false);
    pump.pass(Duration::from_millis(300));

    assert!(!preview.get_open());
}

#[test]
#[ignore = "renders both novel catalogues and a web novel detail page"]
fn review_novel_discovery() {
    let asked = |name: &str| env::var(name).ok().and_then(|value| value.parse().ok());
    let width = asked("AKARU_REVIEW_WIDTH").unwrap_or(2000);

    let height = asked("AKARU_REVIEW_HEIGHT").unwrap_or(match width {
        1024 => 640,
        _ => width * 9 / 16,
    });

    let size = PhysicalSize::new(width, height);
    let (pump, ui, _context) = review_window(width, height);
    let output =
        PathBuf::from(env::var_os("AKARU_REVIEW_SHOTS").unwrap()).join(format!("novels-{width}"));
    let selected = env::var("AKARU_REVIEW_STYLE").unwrap_or_default();

    fs::create_dir_all(&output).unwrap();

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let ui = &shots.ui;
    let data = ui.global::<NovelsData>();
    let focus = ui.global::<FocusState>();
    let section = ui.global::<Ids>().get_novels();
    let covers = (0..16)
        .map(|index| art("p", index, || landscape(index, false)))
        .collect::<Vec<_>>();

    form::connect(ui, size_in_hand().is_some());
    styles::offer(ui);
    ui.global::<Motion>().set_live(false);
    ui.set_rail_current(Page::Novels.rail_key());
    ui.set_page(PageKind::Novels);
    data.set_genres(strings(NOVEL_GENRES));
    for style in styles::STYLES {
        if !selected.is_empty() && !selected.split(',').any(|key| key == style.key) {
            continue;
        }

        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(ui, &settings, &[]);
        for (tab, name, kind) in [
            (0, "light", NovelKind::LightNovel),
            (1, "web", NovelKind::WebNovel),
        ] {
            let banner = if tab == 0 {
                art("h", 0, || landscape(0, true))
            } else {
                Image::default()
            };

            data.set_grid(false);
            data.set_entry(false);
            data.set_editions(false);
            data.set_scroll(0.);
            data.set_tab(tab);
            data.set_genre(0);
            data.set_shelves(Default::default());
            data.set_feature(Feature::default());
            data.set_filter_before(0);
            data.set_notice(notice::loading());
            focus.set_visible(false);
            focus.set_section(-1);
            capture(&shots, style.key, &format!("{name}-loading"));
            data.set_notice(notice::offline());
            capture(&shots, style.key, &format!("{name}-offline"));
            data.set_notice(Notice::default());
            data.set_shelves(rows(
                NovelCatalogue::rows(kind, None)
                    .iter()
                    .enumerate()
                    .map(|(index, list)| HomeRail {
                        row: index as i32 + 1,
                        title: list.title(kind).into(),
                        posters: posters(&covers, index * 16, 16),
                        ..Default::default()
                    })
                    .collect(),
            ));
            data.set_filter_before(2);
            data.set_feature(Feature {
                item: Slide {
                    id: 0,
                    title: TITLES[0].into(),
                    episodes: "2025 · Fantasy · 8.15 / 10".into(),
                    synopsis: STORY.into(),
                    cover: covers[0].clone(),
                    banner: banner.clone(),
                    ..Default::default()
                },
                section,
                reading: true,
                count: 8,
                banner: banner.clone(),
                previous: banner.clone(),
                next: banner,
                ..Default::default()
            });
            capture(&shots, style.key, name);
            data.set_genre(1);
            focus.set_visible(true);
            focus.set_section(section);
            focus.set_row(ui.global::<crate::Ids>().get_genres_row());
            focus.set_index(1);
            focus.set_item(1);
            capture(&shots, style.key, &format!("{name}-genre"));
        }

        focus.set_visible(false);
        focus.set_section(-1);
        data.set_scroll(0.);
        data.set_entry(true);
        data.set_editions(true);
        data.set_read_label("Find a source".into());
        data.set_cover(covers[0].clone());
        data.set_bannerless(true);
        data.set_shelves(rows(vec![HomeRail {
            row: 1,
            title: "Similar novels".into(),
            posters: posters(&covers, 1, 14),
            ..Default::default()
        }]));
        show_details(
            &data,
            &WebNovel {
                title: TITLES[0].into(),
                aliases: vec![
                    "The Atlas of the Tides".into(),
                    "Maps of the Unknown Sea".into(),
                ],
                score: "8.6".into(),
                votes: 294,
                authors: vec!["Winter Quill".into()],
                year: "2025".into(),
                status: "Complete".into(),
                chapters: Some(551),
                genres: vec!["Fantasy".into(), "Adventure".into()],
                description: STORY.into(),
                url: "https://mangabaka.org/novel/1/The-Tidekeepers-Atlas".into(),
                ..Default::default()
            },
        );
        capture(&shots, style.key, "details");
        data.set_entry(false);
        data.set_grid_title("Trending this week".into());
        data.set_grid_cards(posters(&covers, 0, 45));
        data.set_grid(true);
        capture(&shots, style.key, "grid");
        data.set_grid_cards(Default::default());
        data.set_grid_busy(true);
        capture(&shots, style.key, "grid-loading");
        data.set_grid_busy(false);
        data.set_grid_error(true);
        capture(&shots, style.key, "grid-offline");
        data.set_grid_error(false);
        capture(&shots, style.key, "grid-empty");
    }
}
