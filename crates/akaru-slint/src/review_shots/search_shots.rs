use std::time::Duration;

use akaru_app::{
    FILTERS, FilterId, LibraryChoice, ReleaseStatus, SearchArea, SearchConditions, SearchFacets,
    Span, Wish,
};
use slint::{ComponentHandle, Image, ModelRc, PhysicalSize, VecModel};

use super::{Shots, lockers, motion::motion_shots, music_art, still, strings};
use crate::{
    NavigationEdge, PageKind, Poster, SearchBest, SearchChip, SearchData, SearchMode, SearchMood,
    SearchShelfRow, SearchSide, ShellLayout, SpotlightCover, SpotlightData, SpotlightGroup,
    SpotlightRow, pages::search::view,
};

const SIZES: [(u32, u32); 3] = [(1024, 640), (1440, 900), (1920, 1080)];
const TITLES: [&str; 6] = [
    "Orbit of Ash",
    "Paper Planets",
    "The Quiet Season of the Northern Lighthouse",
    "Night Train",
    "City Pop",
    "Garden of Glass",
];

fn rows<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.into_iter().collect::<Vec<_>>()))
}

fn shots(folder: &str) -> Shots {
    let index = std::env::var("AKARU_REVIEW_INDEX")
        .ok()
        .and_then(|index| index.parse::<usize>().ok())
        .unwrap_or(1);
    let (width, height) = SIZES[index];

    motion_shots(
        &format!("{folder}-{width}"),
        PhysicalSize::new(width, height),
    )
    .unwrap()
}

fn posters(count: usize) -> Vec<Poster> {
    (0..count)
        .map(|index| Poster {
            id: index as i32,
            title: TITLES[index % TITLES.len()].into(),
            season: "Spring 2025 · Anime".into(),
            format_line: "Spring 2025 · Anime".into(),
            action: "Play".into(),
            cover: if index % 5 == 4 {
                Image::default()
            } else {
                music_art(index % 6, false)
            },
            ..Default::default()
        })
        .collect()
}

fn facets() -> SearchFacets {
    SearchFacets {
        genres: [
            "Action",
            "Adventure",
            "Comedy",
            "Drama",
            "Ecchi",
            "Fantasy",
            "Horror",
            "Mecha",
            "Music",
            "Mystery",
            "Romance",
            "Sci-Fi",
        ]
        .map(str::to_owned)
        .to_vec(),
        tags: [
            "Magic",
            "School",
            "Space",
            "Time Travel",
            "Trains",
            "Travel",
        ]
        .map(str::to_owned)
        .to_vec(),
        areas: SearchArea::ALL.to_vec(),
        lists: true,
        this_year: 2026,
        ..Default::default()
    }
}

fn show_conditions(data: &SearchData<'_>, conditions: &SearchConditions, tag_query: &str) {
    let facets = facets();
    let active = conditions
        .active(&facets)
        .iter()
        .enumerate()
        .map(|(index, chip)| view::chip(index, &chip.label, Wish::With))
        .collect::<Vec<_>>();

    data.set_active(rows(active));
    data.set_sentence(rows(view::sentence(conditions, &facets)));
    data.set_filters(rows(view::filter_groups(conditions, &facets, tag_query)));
    data.set_tag_query(tag_query.into());
}

fn many_conditions() -> SearchConditions {
    let mut conditions = SearchConditions {
        area: SearchArea::Anime,
        statuses: vec![ReleaseStatus::Finished],
        years: Span {
            from: Some(2015),
            to: Some(2024),
        },
        library: Some(LibraryChoice::Missing),
        ..Default::default()
    };

    conditions.genres.set("Fantasy", Wish::With);
    conditions.genres.set("Adventure", Wish::With);
    conditions.genres.set("Ecchi", Wish::Without);
    conditions.tags.set("Magic", Wish::With);
    conditions.score.from = Some(75);
    conditions
}

fn show_idle(shots: &Shots) {
    let data = shots.ui.global::<SearchData>();
    let areas = [
        "Everything",
        "My library",
        "Anime",
        "Manga",
        "Novels",
        "Music",
    ]
    .iter()
    .enumerate()
    .map(|(index, label)| SearchChip {
        id: index as i32,
        label: (*label).into(),
        ..Default::default()
    });
    let moods = [
        "Action",
        "Romance",
        "Fantasy",
        "Mystery",
        "Slice of Life",
        "Horror",
        "Sci-Fi",
        "Comedy",
    ]
    .iter()
    .enumerate()
    .map(|(index, label)| SearchMood {
        label: (*label).into(),
        art: if index == 3 || index == 6 {
            Image::default()
        } else {
            still((index * 30) as u8)
        },
        ..Default::default()
    });

    data.set_query("".into());
    data.set_mode(SearchMode::Idle);
    data.set_areas(rows(areas));
    data.set_area(0);
    data.set_recents(strings(&["night train", "orbit", "paper planets"]));
    data.set_saved(strings(&["Cosy autumn", "Finished mecha"]));
    data.set_moods(rows(moods));
    data.set_sorts(strings(&["Best match", "Highest score", "Lowest score"]));
    data.set_sort(0);
    show_conditions(&data, &SearchConditions::default(), "");
    shots.ui.set_page(PageKind::Search);
}

fn show_stage(shots: &Shots, wide: Image) {
    let data = shots.ui.global::<SearchData>();

    data.set_query("orbit".into());
    data.set_mode(SearchMode::Stage);
    data.set_empty_title("".into());
    data.set_best(SearchBest {
        id: 0,
        title: "Orbit of Ash".into(),
        eyebrow: "Best match · In your library".into(),
        detail: "2023 · Anime · 28 episodes · Adventure, Fantasy".into(),
        action: "Resume S1 E9".into(),
        wide,
        cover: music_art(1, false),
        ..Default::default()
    });
    data.set_has_best(true);
    data.set_sides(rows((1..5).map(|index| SearchSide {
        id: index,
        title: TITLES[index as usize].into(),
        detail: "2021 · Movie".into(),
        action: "Play".into(),
        cover: music_art(index as usize, false),
        ..Default::default()
    })));
    data.set_shelves(rows([(0, "Anime", 12), (3, "Manga", 5)].map(
        |(row, heading, count)| SearchShelfRow {
            row,
            heading: heading.into(),
            posters: rows(posters(count)),
        },
    )));
}

fn show_grid(shots: &Shots, count: usize) {
    let data = shots.ui.global::<SearchData>();

    data.set_mode(SearchMode::Grid);
    data.set_empty_title("".into());
    data.set_area_heading("Anime".into());
    data.set_area(2);
    data.set_cards(rows(posters(count)));
    data.set_total(format!("{count}+ results").into());
    data.set_result_revision(data.get_result_revision() + 1);
}

fn show_empty(shots: &Shots, title: &str, help: &str, action: &str, offline: bool) {
    let data = shots.ui.global::<SearchData>();

    data.set_has_best(false);
    data.set_sides(ModelRc::default());
    data.set_shelves(ModelRc::default());
    data.set_cards(ModelRc::default());
    data.set_total("No results".into());
    data.set_empty_offline(offline);
    data.set_empty_title(title.into());
    data.set_empty_help(help.into());
    data.set_empty_action(action.into());
}

pub(super) fn search(shots: &Shots) {
    let data = shots.ui.global::<SearchData>();

    show_idle(shots);
    shots.take("70-search-empty.png");

    data.set_query("orb".into());
    data.set_mode(SearchMode::Stage);
    data.set_busy(true);
    shots.take("72-search-loading.png");

    data.set_busy(false);
    show_stage(shots, lockers());
    shots.take("71-search-results.png");

    show_stage(shots, Image::default());
    shots.take("71-search-no-picture.png");

    show_empty(
        shots,
        "Nothing found for “distant constellations”",
        "Check the spelling or try fewer words.",
        "Clear search",
        false,
    );
    data.set_query("distant constellations".into());
    data.set_notice("Could not reach Home media server.".into());
    shots.take("73-search-unavailable.png");
    data.set_notice("".into());

    show_empty(
        shots,
        "You are offline",
        "Only titles saved on this device can be found right now.",
        "",
        true,
    );
    shots.take("73-search-offline.png");
}

pub(super) fn requests(shots: &Shots) {
    let data = shots.ui.global::<SearchData>();

    show_idle(shots);
    show_stage(shots, lockers());
    data.set_shelves(rows([SearchShelfRow {
        row: 6,
        heading: "Requests".into(),
        posters: rows(posters(3)),
    }]));
    shots.take("115-seerr-search.png");
}

fn show_covers(data: &SpotlightData<'_>, titles: &[&str]) {
    data.set_covers(rows(titles.iter().enumerate().map(|(index, title)| {
        SpotlightCover {
            id: index as i32,
            title: (*title).into(),
            detail: if index == 0 {
                "14 min left"
            } else {
                "Anime · 2024"
            }
            .into(),
            cover: if index == 4 {
                Image::default()
            } else {
                music_art(index, false)
            },
            ..Default::default()
        }
    })));
    data.set_cover(0);
    data.set_row(-1);
}

type SampleLine<'a> = (&'a str, &'a str, &'a str, &'a str);

fn show_rows(data: &SpotlightData<'_>, groups: &[(&str, bool, &[SampleLine<'_>])]) {
    let mut index = -1;

    data.set_groups(rows(groups.iter().map(|(heading, wide, lines)| {
        SpotlightGroup {
            heading: (*heading).into(),
            wide: *wide,
            rows: rows(
                lines
                    .iter()
                    .map(|(title, detail, kind, key)| {
                        index += 1;
                        SpotlightRow {
                            index,
                            title: (*title).into(),
                            detail: (*detail).into(),
                            kind: (*kind).into(),
                            key: (*key).into(),
                        }
                    })
                    .collect::<Vec<_>>(),
            ),
        }
    })));
}

fn show_welcome(shots: &Shots) {
    let data = shots.ui.global::<SpotlightData>();

    data.set_query("".into());
    data.set_placeholder("Search, or type / for commands".into());
    data.set_scopes(strings(&["All", "My library", "Anime", "Manga", "Music"]));
    data.set_scope(0);
    data.set_status("".into());
    data.set_notice("".into());
    show_covers(&data, &TITLES);
    show_rows(
        &data,
        &[
            (
                "",
                false,
                &[
                    ("Resume Orbit of Ash", "", "play", "Enter"),
                    ("Details", "", "details", "Shift Enter"),
                    ("Advanced search", "", "advanced", "Ctrl E"),
                ],
            ),
            (
                "Go to",
                false,
                &[
                    ("Home", "", "home", ""),
                    ("Libraries", "", "libraries", ""),
                    ("Discover", "", "discover", ""),
                    ("Search", "", "search", ""),
                    ("Schedule", "", "schedule", ""),
                    ("Downloads", "", "downloads", ""),
                ],
            ),
            (
                "Recent searches",
                false,
                &[
                    ("night train", "", "search", ""),
                    ("paper planets", "", "search", ""),
                ],
            ),
        ],
    );
}

pub(super) fn show_found(shots: &Shots) {
    let data = shots.ui.global::<SpotlightData>();

    data.set_query("orb".into());
    show_covers(&data, &TITLES[..5]);
    show_rows(
        &data,
        &[
            (
                "",
                false,
                &[
                    ("Resume Orbit of Ash", "", "play", "Enter"),
                    ("Details", "", "details", "Shift Enter"),
                    ("Search everywhere for “orb”", "", "search", "Ctrl Enter"),
                    ("Advanced search", "", "advanced", "Ctrl E"),
                ],
            ),
            (
                "Go to",
                false,
                &[
                    ("Schedule", "", "schedule", ""),
                    ("Downloads", "", "downloads", ""),
                ],
            ),
        ],
    );
}

pub(super) fn spotlight(shots: &Shots) {
    let data = shots.ui.global::<SpotlightData>();

    show_welcome(shots);
    data.set_open(true);
    shots.take("74-spotlight-navigation.png");

    show_found(shots);
    shots.take("76-spotlight-results.png");

    data.set_query("/".into());
    data.set_covers(ModelRc::default());
    data.set_row(0);
    show_rows(
        &data,
        &[(
            "Commands",
            false,
            &[
                ("/anime", "Search for anime", "command", ""),
                ("/manga", "Search for manga", "command", ""),
                ("/library", "Search my library", "command", ""),
                ("/search", "Search everywhere", "command", ""),
                ("/advanced", "Search with every filter", "command", ""),
                ("/magnet", "Send a magnet link", "command", ""),
                ("/logs", "Show recent logs", "command", ""),
            ],
        )],
    );
    shots.take("75-spotlight-commands.png");

    data.set_query("/logs".into());
    data.set_row(1);
    show_rows(
        &data,
        &[(
            "Recent logs",
            true,
            &[
                ("INFO · Catalog", "Local library indexed", "log", ""),
                ("INFO · akaru", "Application started", "log", ""),
                ("WARN · akaru", "A server did not answer in time", "log", ""),
            ],
        )],
    );
    shots.take("77-spotlight-logs.png");

    data.set_query("/magnet magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into());
    data.set_row(0);
    show_rows(
        &data,
        &[(
            "",
            false,
            &[(
                "Send magnet link",
                "Your torrent app starts the download",
                "downloads",
                "Enter",
            )],
        )],
    );
    shots.take("78-spotlight-magnet.png");
    data.set_open(false);
}

#[test]
#[ignore = "renders the search page into AKARU_REVIEW_SHOTS"]
fn review_search_page() {
    let shots = shots("search");
    let data = shots.ui.global::<SearchData>();

    search(&shots);
    show_idle(&shots);
    show_empty(&shots, "", "", "", false);
    shots.take("back-to-empty.png");

    data.set_query("o".into());
    data.set_mode(SearchMode::Stage);
    data.set_busy(true);
    shots.strip("typing", 10);
    show_stage(&shots, lockers());
    data.set_busy(false);
    shots.strip("arrive", 8);

    show_conditions(&data, &many_conditions(), "");
    show_grid(&shots, 40);
    shots.take("grid.png");
    data.set_filters_open(true);
    shots.take("filters-open.png");
}

#[test]
#[ignore = "renders the advanced search into AKARU_REVIEW_SHOTS"]
fn review_advanced_search() {
    let shots = shots("advanced");
    let data = shots.ui.global::<SearchData>();

    show_idle(&shots);
    shots.take("before.png");
    data.set_advanced(true);
    show_grid(&shots, 0);
    data.set_area_heading("Everything".into());
    shots.strip("enter", 12);
    shots.take("empty.png");

    data.set_query("orb".into());
    data.set_completion("it of Ash".into());
    show_grid(&shots, 40);
    shots.take("query.png");

    show_conditions(&data, &many_conditions(), "");
    shots.take("many.png");

    show_conditions(&data, &many_conditions(), "tr");

    let tags = FILTERS
        .iter()
        .position(|spec| spec.id == FilterId::Tag)
        .unwrap();

    data.set_jump(tags as i32);
    shots.take("tags.png");

    show_empty(
        &shots,
        "Nothing fits these filters",
        "Remove one or two of them to see more.",
        "Remove all filters",
        false,
    );
    shots.take("nothing.png");

    data.set_filters_open(true);
    shots.take("sheet.png");
    data.set_filters_open(false);
    data.set_advanced(false);
    shots.strip("leave", 12);
}

#[test]
#[ignore = "renders Spotlight into AKARU_REVIEW_SHOTS"]
fn review_spotlight() {
    let shots = shots("spotlight");
    let data = shots.ui.global::<SpotlightData>();

    show_idle(&shots);
    show_stage(&shots, lockers());
    show_welcome(&shots);
    shots.take("closed.png");
    data.set_open(true);
    shots.strip("open", 10);
    data.set_open(false);
    shots.strip("close", 10);

    for (edge, name) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Bottom, "bottom"),
        (NavigationEdge::Top, "top"),
    ] {
        shots.ui.global::<ShellLayout>().set_edge(edge);
        shots.take(&format!("{name}-closed.png"));
        data.set_open(true);
        shots.take(&format!("{name}.png"));
        data.set_open(false);
        shots.take(&format!("{name}-after.png"));
    }
    spotlight(&shots);
}

#[test]
#[ignore = "renders Spotlight in very small windows into AKARU_REVIEW_SHOTS"]
fn review_small_spotlight() {
    let shots = motion_shots("spotlight-small", PhysicalSize::new(480, 320)).unwrap();

    show_idle(&shots);
    spotlight(&shots);
}

#[test]
fn spotlight_opens_and_closes_at_once_with_reduced_motion() {
    let (pump, ui, _context) = super::review_window(1440, 900);

    ui.global::<crate::Motion>().set_live(true);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Search);

    let shots = Shots {
        pump,
        ui,
        output: std::path::PathBuf::new(),
        size: PhysicalSize::new(1440, 900),
    };
    let data = shots.ui.global::<SpotlightData>();

    show_welcome(&shots);
    shots.advance(Duration::from_millis(20));

    let closed = picture(&shots);

    data.set_open(true);
    for _ in 0..3 {
        shots.advance(Duration::from_millis(20));
    }

    let open = picture(&shots);

    shots.advance(Duration::from_millis(100));

    assert!(open == picture(&shots), "Spotlight still moved");
    assert!(open != closed);

    data.set_open(false);
    for _ in 0..3 {
        shots.advance(Duration::from_millis(20));
    }

    let after = picture(&shots);

    shots.advance(Duration::from_millis(400));

    assert!(after == picture(&shots), "Spotlight still faded");
}

fn picture(shots: &Shots) -> Vec<slint::Rgb8Pixel> {
    shots.pump.pixels.borrow().clone()
}

#[test]
fn spotlight_shows_fewer_covers_in_a_small_window() {
    let (pump, ui, _context) = super::review_window(560, 420);

    let shots = Shots {
        pump,
        ui,
        output: std::path::PathBuf::new(),
        size: PhysicalSize::new(560, 420),
    };
    let data = shots.ui.global::<SpotlightData>();

    show_welcome(&shots);
    data.set_open(true);
    for _ in 0..4 {
        shots.advance(Duration::from_millis(120));
    }

    assert!((1..6).contains(&data.get_cover_room()));
    assert_eq!(data.get_columns(), 1);
}
