use std::{
    cell::Cell,
    collections::BTreeMap,
    ops::ControlFlow,
    process::Command,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use akaru_app::{
    App, LibraryId, LiveTvTab, MediaBrowserKind, MemorySecretStore, ProfileSettings, StartConfig,
    live_tv::{Guide, GuideRange},
};
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use i_slint_core::{
    accessibility::AccessibleStringProperty, item_tree::ItemRc, items::AccessibleRole,
    lengths::LogicalRect, window::WindowInner,
};
use serde_json::{Value, json};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, SharedString,
    platform::{PointerEventButton, WindowEvent},
};
use tokio::net::TcpListener;
use zeroize::Zeroizing;

use super::{
    Shots,
    live_tv_shots::{live_channels, live_programmes},
    motion::motion_shots,
    review_window, still, strings,
};
use crate::{
    AppWindow, BookShelfRow, BooksData, DiscoverControls, DiscoverShelfRow, HomeData, HomeRail,
    LibrariesData, LibraryData, LibraryTile, LiveTvData, MangaData, MusicCardData, MusicData,
    MyListsData, Notice, NoticeAct, NoticeKind, Notices, NovelsData, Options, PageKind,
    PlexDiscoverData, PlexDiscoverRail, Poster, ScheduleData, SeerrData, SeerrRail, ShellLayout,
    StatsData, Styles, appearance, bind_session,
    navigation::Page,
    pages::{live_tv, notice},
    prepare_profile,
    router::Video,
    screenshot::{Pump, setup},
    styles::{self, STYLES},
    ui_runtime,
};

const GUIDE_START: i64 = 1_800_000_000;
const CHILD: &str = "AKARU_STATES_CHILD";
const SIZES: [(u32, u32); 2] = [(1024, 640), (1440, 900)];
const LONG_NAME: &str = "International Web Novel Collection of Translated Adventures";
const TECHNICAL: [&str; 8] = [
    "http", "request", "status", "error", "500", "api", "json", "timeout",
];
const WAIT: Duration = Duration::from_secs(30);

struct Stage {
    name: &'static str,
    page: PageKind,
    subject: &'static str,
    show: fn(&AppWindow, Notice),
    fill: fn(&AppWindow),
}

fn posters(count: i32) -> ModelRc<Poster> {
    let rows = (0..count)
        .map(|index| Poster {
            id: index,
            title: format!("Paper Planets {}", index + 1).into(),
            cover: still((index * 31) as u8),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    ModelRc::from(rows.as_slice())
}

fn channels(ui: &AppWindow) {
    let channels = live_channels();
    let programmes = live_programmes(GUIDE_START, &channels);
    let range = GuideRange {
        start: GUIDE_START,
        end: GUIDE_START + 86_400,
    };

    let guide = Guide::new(range, channels, programmes, Vec::new());
    let data = ui.global::<LiveTvData>();

    live_tv::setup_guide(&data, &guide);
    live_tv::paint_channels(&data, &guide, GUIDE_START, &BTreeMap::new());
}

fn discover(ui: &AppWindow, tab: i32) {
    ui.set_tabs(strings(&["Anime", "Manga", "Movies & TV", "Plex"]));
    ui.set_tab(tab);
    ui.global::<SeerrData>().set_discover_tab(2);
    ui.global::<PlexDiscoverData>().set_tab_index(3);
}

fn stages() -> Vec<Stage> {
    vec![
        Stage {
            name: "discover",
            page: PageKind::Discover,
            subject: "Discover",
            show: |ui, notice| {
                discover(ui, 0);
                ui.global::<DiscoverControls>().set_notice(notice);
            },
            fill: |ui| {
                ui.global::<DiscoverControls>()
                    .set_anime_shelves(ModelRc::from(
                        [DiscoverShelfRow {
                            heading: "Popular this season".into(),
                            cards: posters(8),
                            ..Default::default()
                        }]
                        .as_slice(),
                    ));
            },
        },
        Stage {
            name: "movies",
            page: PageKind::Discover,
            subject: "Movies and shows",
            show: |ui, notice| {
                discover(ui, 2);
                ui.global::<SeerrData>().set_connected(true);
                ui.global::<SeerrData>().set_rails_notice(notice);
            },
            fill: |ui| {
                ui.global::<SeerrData>().set_rails(ModelRc::from(
                    [SeerrRail {
                        title: "Popular movies".into(),
                        cards: posters(8),
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "plex",
            page: PageKind::Discover,
            subject: "Plex",
            show: |ui, notice| {
                discover(ui, 3);
                ui.global::<PlexDiscoverData>().set_notice(notice);
            },
            fill: |ui| {
                ui.global::<PlexDiscoverData>().set_rails(ModelRc::from(
                    [PlexDiscoverRail {
                        name: "Trending".into(),
                        entries: posters(8),
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "libraries",
            page: PageKind::Libraries,
            subject: "Your libraries",
            show: |ui, notice| {
                ui.global::<LibrariesData>().set_heading("Libraries".into());
                ui.global::<LibrariesData>().set_notice(notice);
            },
            fill: |ui| {
                ui.global::<LibrariesData>().set_tiles(ModelRc::from(
                    [LibraryTile {
                        name: "Films".into(),
                        ..Default::default()
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "library",
            page: PageKind::Library,
            subject: "This library",
            show: |ui, notice| {
                ui.global::<LibraryData>().set_name("Films".into());
                ui.global::<LibraryData>()
                    .set_sorts(strings(&["Recently added", "Title"]));
                ui.global::<LibraryData>().set_notice(notice);
            },
            fill: |ui| ui.global::<LibraryData>().set_posters(posters(14)),
        },
        Stage {
            name: "music",
            page: PageKind::Music,
            subject: "Your music",
            show: |ui, notice| ui.global::<MusicData>().set_notice(notice),
            fill: |ui| {
                ui.global::<MusicData>().set_cards(ModelRc::from(
                    [MusicCardData {
                        title: "Harbour Lights".into(),
                        ..Default::default()
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "live-tv",
            page: PageKind::LiveTv,
            subject: "Live TV",
            show: |ui, notice| ui.global::<LiveTvData>().set_notice(notice),
            fill: channels,
        },
        Stage {
            name: "manga",
            page: PageKind::Manga,
            subject: "Manga",
            show: |ui, notice| {
                ui.global::<MangaData>().set_title("Manga".into());
                ui.global::<MangaData>().set_notice(notice);
            },
            fill: |ui| {
                ui.global::<MangaData>().set_shelves(ModelRc::from(
                    [HomeRail {
                        row: 1,
                        title: "Continue reading".into(),
                        posters: posters(8),
                        ..Default::default()
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "novels",
            page: PageKind::Novels,
            subject: "Novels",
            show: |ui, notice| ui.global::<NovelsData>().set_notice(notice),
            fill: |ui| {
                ui.global::<NovelsData>().set_shelves(ModelRc::from(
                    [HomeRail {
                        row: 1,
                        title: "Popular novels".into(),
                        posters: posters(8),
                        ..Default::default()
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "books",
            page: PageKind::Books,
            subject: "This catalog",
            show: |ui, notice| {
                ui.global::<BooksData>().set_heading("Books".into());
                ui.global::<BooksData>().set_notice(notice);
            },
            fill: |ui| {
                ui.global::<BooksData>().set_rows(ModelRc::from(
                    [BookShelfRow {
                        title: "The Quiet Current".into(),
                        detail: "Catalog".into(),
                        ..Default::default()
                    }]
                    .as_slice(),
                ));
            },
        },
        Stage {
            name: "lists",
            page: PageKind::MyLists,
            subject: "Your list",
            show: |ui, notice| ui.global::<MyListsData>().set_page_notice(notice),
            fill: super::seed_lists,
        },
        Stage {
            name: "schedule",
            page: PageKind::Schedule,
            subject: "The schedule",
            show: |ui, notice| {
                let schedule = ui.global::<ScheduleData>();

                schedule.set_loading(notice.kind == NoticeKind::Loading);
                schedule.set_notice(notice);
            },
            fill: |ui| super::schedule::fill(ui, 1),
        },
        Stage {
            name: "stats",
            page: PageKind::Stats,
            subject: "Your stats",
            show: |ui, notice| ui.global::<StatsData>().set_notice(notice),
            fill: |ui| {
                ui.global::<StatsData>()
                    .set_sections(ModelRc::from(super::stats_sections().as_slice()));
            },
        },
    ]
}

fn root(ui: &AppWindow) -> ItemRc {
    ItemRc::new_root(WindowInner::from_pub(ui.window()).component())
}

fn text(item: &ItemRc, property: AccessibleStringProperty) -> SharedString {
    item.accessible_string_property(property)
        .unwrap_or_default()
}

fn place(item: &ItemRc) -> LogicalRect {
    let geometry = item.geometry();

    LogicalRect::new(item.map_to_window(geometry.origin), geometry.size)
}

fn repeats_its_frame(item: &ItemRc, property: AccessibleStringProperty) -> bool {
    property == AccessibleStringProperty::Label && item.accessible_role() == AccessibleRole::Text
}

fn labelled(ui: &AppWindow, property: AccessibleStringProperty, wanted: &str) -> Vec<LogicalRect> {
    let mut found = Vec::new();

    root(ui).visit_descendants(|item| {
        if item.is_accessible()
            && item.is_visible()
            && !repeats_its_frame(item, property)
            && text(item, property) == wanted
        {
            found.push(place(item));
        }
        ControlFlow::<()>::Continue(())
    });
    found
}

fn labels(ui: &AppWindow) -> Vec<SharedString> {
    let mut found = Vec::new();

    root(ui).visit_descendants(|item| {
        if item.is_accessible() && item.is_visible() {
            found.push(text(item, AccessibleStringProperty::Label));
            found.push(text(item, AccessibleStringProperty::Description));
        }
        ControlFlow::<()>::Continue(())
    });
    found.retain(|label| !label.is_empty());
    found
}

fn press(ui: &AppWindow, label: &str) {
    let buttons = labelled(ui, AccessibleStringProperty::Label, label);

    assert_eq!(buttons.len(), 1, "one {label} button in {:?}", labels(ui));

    let centre = buttons[0].center();
    let position = LogicalPosition::new(centre.x, centre.y);

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }
}

fn rest(pump: &Pump) {
    for _ in 0..50 {
        pump.clock.set(pump.clock.get() + Duration::from_millis(20));
        pump.step();
    }
}

fn plain(notice: &Notice) {
    let words = format!("{} {}", notice.title, notice.help).to_lowercase();

    for word in TECHNICAL {
        assert!(!words.contains(word), "{words:?} shows {word:?}");
    }
}

#[test]
fn a_failed_source_shows_the_shared_state_and_its_button_on_every_page() {
    let (pump, ui, _context) = review_window(1024, 640);
    let asked = Rc::new(Cell::new(0));

    ui.global::<Notices>().on_act({
        let asked = asked.clone();

        move |act| {
            assert_eq!(act, NoticeAct::Retry);

            asked.set(asked.get() + 1);
        }
    });

    for (index, stage) in stages().iter().enumerate() {
        let failed = notice::failed(stage.subject);

        plain(&failed);
        (stage.show)(&ui, failed.clone());
        ui.set_page(stage.page);
        rest(&pump);

        let shown = labelled(&ui, AccessibleStringProperty::Label, &failed.title);

        assert_eq!(shown.len(), 1, "{} shows the state once", stage.name);

        if stage.page == PageKind::Schedule {
            let agenda = shown[0];

            assert!(
                agenda.origin.x > 320.0 && agenda.max_x() <= 1024.0,
                "{agenda:?}"
            );
            assert!(agenda.max_y() <= 640.0, "{agenda:?}");
        } else {
            assert!(
                (shown[0].center().x - 512.0).abs() <= 1.0,
                "{} is centred, not {:?}",
                stage.name,
                shown[0]
            );
            assert!(
                (540.0..=640.0).contains(&shown[0].max_y()),
                "{} fills the free room without scrolling, not {:?}",
                stage.name,
                shown[0]
            );
        }

        press(&ui, "Try again");
        rest(&pump);

        assert_eq!(asked.get(), index + 1, "{} asks again", stage.name);

        (stage.show)(&ui, Notice::default());
    }
}

#[test]
fn a_page_with_nothing_on_it_has_nothing_to_scroll() {
    let mut loose = Vec::new();

    for (width, height) in [(1440, 900), (2000, 1125)] {
        let (pump, ui, _context) = review_window(width, height);
        let position = LogicalPosition::new(width as f32 * 0.6, height as f32 * 0.6);

        ui.global::<ShellLayout>().set_reduced_motion(true);
        for style in STYLES {
            styles::apply(&ui, style);
            for stage in stages() {
                let empty = notice::failed(stage.subject);

                (stage.show)(&ui, empty.clone());
                ui.set_page(stage.page);
                rest(&pump);

                let place = || {
                    labelled(&ui, AccessibleStringProperty::Label, &empty.title)
                        .first()
                        .map(|shown| shown.origin.y)
                };
                let before = place();

                ui.window().dispatch_event(WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.0,
                    delta_y: -400.0,
                });
                rest(&pump);

                let after = place();

                if before != after {
                    loose.push(format!(
                        "{} {} at {width}: {before:?} {after:?}",
                        style.name, stage.name
                    ));
                }
                (stage.show)(&ui, Notice::default());
            }
        }
    }

    assert!(loose.is_empty(), "{loose:#?}");
}

#[test]
fn a_tool_page_with_nothing_on_it_has_nothing_to_scroll() {
    let mut loose = Vec::new();

    for (width, height) in [(1440, 900), (2000, 1125)] {
        let (pump, ui, _context) = review_window(width, height);
        let position = LogicalPosition::new(width as f32 * 0.6, height as f32 * 0.6);

        ui.global::<ShellLayout>().set_reduced_motion(true);
        for style in STYLES {
            styles::apply(&ui, style);
            for page in [
                PageKind::Downloads,
                PageKind::AutoDownloader,
                PageKind::Extensions,
                PageKind::MatchInbox,
            ] {
                ui.set_page(page);
                rest(&pump);

                let before = pump.pixels.borrow().clone();

                ui.window().dispatch_event(WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.0,
                    delta_y: -400.0,
                });
                rest(&pump);
                if before != *pump.pixels.borrow() {
                    loose.push(format!("{} {page:?} at {width}", style.name));
                }
            }
        }
    }

    assert!(loose.is_empty(), "{loose:#?}");
}

#[test]
fn a_failed_home_shelf_offers_another_try_in_every_way_of_drawing_it() {
    let (pump, ui, _context) = review_window(1440, 900);
    let asked = Rc::new(Cell::new(0));
    let home = ui.global::<HomeData>();

    ui.global::<Notices>().on_act({
        let asked = asked.clone();

        move |act| {
            assert_eq!(act, NoticeAct::Retry);

            asked.set(asked.get() + 1);
        }
    });
    home.set_managed_layout(true);
    home.set_rails(ModelRc::from([HomeRail {
        kind: 3,
        row: 5,
        title: "Shows".into(),
        empty: "Couldn’t load this library".into(),
        failed: true,
        ..Default::default()
    }]));
    ui.set_page(PageKind::Home);

    for (index, style) in ["floating", "compact", "stage"].into_iter().enumerate() {
        ui.global::<Styles>().set_key(style.into());
        rest(&pump);
        press(&ui, "Try again");
        rest(&pump);

        assert_eq!(asked.get(), index + 1, "{style} asks again");
    }
}

#[test]
fn a_page_with_content_keeps_it_beside_a_failed_source() {
    let (pump, ui, _context) = review_window(1440, 900);
    let asked = Rc::new(Cell::new(0));

    ui.global::<Notices>().on_act({
        let asked = asked.clone();

        move |_| asked.set(asked.get() + 1)
    });

    let stages = stages();
    let partial = stages.iter().filter(|stage| stage.name != "libraries");

    for (index, stage) in partial.enumerate() {
        let failed = notice::failed(stage.subject);

        (stage.show)(&ui, failed.clone());
        (stage.fill)(&ui);
        ui.set_page(stage.page);
        rest(&pump);

        let shown = labelled(&ui, AccessibleStringProperty::Label, &failed.title);

        assert_eq!(shown.len(), 1, "{} shows the state once", stage.name);
        assert!(
            shown[0].size.height <= 64.0,
            "{} uses the one line version, not {:?}",
            stage.name,
            shown[0]
        );

        press(&ui, "Try again");
        rest(&pump);

        assert_eq!(asked.get(), index + 1, "{} asks again", stage.name);

        (stage.show)(&ui, Notice::default());
    }
}

#[test]
fn page_headings_share_one_place_in_a_small_window() {
    headings_agree(SIZES[0]);
}

#[test]
fn page_headings_share_one_place_in_a_large_window() {
    headings_agree(SIZES[1]);
}

#[test]
fn a_long_heading_stays_inside_a_small_window() {
    long_headings_fit(SIZES[0]);
}

#[test]
fn a_long_heading_stays_inside_a_large_window() {
    long_headings_fit(SIZES[1]);
}

fn long_headings_fit((width, height): (u32, u32)) {
    let (pump, ui, _context) = review_window(width, height);
    let library = ui.global::<LibraryData>();
    let novels = ui.global::<NovelsData>();

    styles::offer(&ui);
    library.set_name(LONG_NAME.into());
    library.set_count("1204 titles".into());
    novels.set_grid_title(LONG_NAME.into());
    novels.set_grid(true);

    for style in STYLES {
        let mut settings = ProfileSettings::default();

        settings.appearance.style = style.key.into();
        appearance::apply(&ui, &settings, &[]);

        for page in [PageKind::Library, PageKind::Novels] {
            ui.set_page(page);
            rest(&pump);

            let found = labelled(&ui, AccessibleStringProperty::Id, "page-heading");

            assert_eq!(found.len(), 1, "{}: {page:?}", style.key);

            let heading = found[0];

            assert!(
                heading.size.width > 200. && heading.max_x() <= width as f32 - 16.,
                "{} {page:?} at {width}: {heading:?}",
                style.key
            );
        }
    }
}

fn headings_agree((width, height): (u32, u32)) {
    let (pump, ui, _context) = review_window(width, height);
    let mut places = BTreeMap::new();

    for stage in stages() {
        (stage.show)(&ui, notice::failed(stage.subject));
    }
    discover(&ui, 0);
    ui.set_page(PageKind::Discover);
    rest(&pump);

    let tabs = labelled(&ui, AccessibleStringProperty::Label, "Anime");

    assert!(!tabs.is_empty(), "{:?}", labels(&ui));

    for (name, page) in [
        ("libraries", PageKind::Libraries),
        ("library", PageKind::Library),
        ("music", PageKind::Music),
        ("live tv", PageKind::LiveTv),
        ("books", PageKind::Books),
        ("lists", PageKind::MyLists),
        ("schedule", PageKind::Schedule),
        ("stats", PageKind::Stats),
        ("downloads", PageKind::Downloads),
        ("auto downloader", PageKind::AutoDownloader),
        ("extensions", PageKind::Extensions),
        ("accounts", PageKind::Accounts),
        ("match inbox", PageKind::MatchInbox),
    ] {
        ui.set_page(page);
        rest(&pump);

        let found = labelled(&ui, AccessibleStringProperty::Id, "page-heading");

        assert_eq!(found.len(), 1, "{name} has one heading");

        let heading = found[0];

        places.insert(
            name,
            (
                heading.origin.x.round() as i32,
                heading.origin.y.round() as i32,
                heading.size.height.round() as i32,
            ),
        );
    }

    let first = places["music"];

    assert!(
        places.values().all(|place| *place == first),
        "headings at {width}x{height}: {places:?}"
    );
    assert_eq!(
        tabs[0].center().y.round() as i32,
        first.1 + first.2 / 2,
        "the Discover tabs stand on the heading line"
    );
}

fn states(stage: &Stage) -> [(&'static str, Notice); 5] {
    [
        ("loading", notice::loading()),
        ("failed", notice::failed(stage.subject)),
        ("offline", notice::offline()),
        (
            "empty",
            notice::empty(
                "Nothing here yet",
                "Titles appear here after you add them.",
                "Browse the library",
                NoticeAct::Libraries,
            ),
        ),
        (
            "setup",
            notice::note(
                NoticeKind::Setup,
                "Connect a media server first",
                "Your movies, shows and music appear here once a server is connected.",
                "Open media servers",
                NoticeAct::Servers,
            ),
        ),
    ]
}

fn shots() -> Shots {
    let index = std::env::var("AKARU_REVIEW_INDEX")
        .ok()
        .and_then(|index| index.parse::<usize>().ok())
        .unwrap_or(0);
    let (width, height) = SIZES[index];

    let shots = motion_shots(&format!("states-{width}"), PhysicalSize::new(width, height)).unwrap();

    if std::env::var_os("AKARU_REVIEW_STILL").is_some() {
        shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    }
    shots
}

#[test]
#[ignore = "renders every page in every state into AKARU_REVIEW_SHOTS"]
fn review_page_states() {
    let shots = shots();

    for stage in stages() {
        shots.ui.set_page(stage.page);
        for (state, notice) in states(&stage) {
            (stage.show)(&shots.ui, notice);
            rest(&shots.pump);
            shots.take(&format!("{}-{state}.png", stage.name));
        }

        (stage.fill)(&shots.ui);
        (stage.show)(&shots.ui, notice::failed(stage.subject));
        rest(&shots.pump);
        shots.take(&format!("{}-partly.png", stage.name));
    }
}

#[test]
#[ignore = "renders the tool pages without content into AKARU_REVIEW_SHOTS"]
fn review_empty_tools() {
    let shots = shots();

    for (name, page) in [
        ("downloads", PageKind::Downloads),
        ("auto-downloader", PageKind::AutoDownloader),
        ("extensions", PageKind::Extensions),
        ("match-inbox", PageKind::MatchInbox),
        ("accounts", PageKind::Accounts),
    ] {
        shots.ui.set_page(page);
        rest(&shots.pump);
        shots.take(&format!("{name}-empty.png"));
    }
}

#[derive(Clone, Default)]
pub(super) struct Server {
    pub(super) healthy: Arc<AtomicBool>,
    pub(super) asked: Arc<AtomicUsize>,
}

fn answer(value: &Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

pub(super) async fn respond(State(server): State<Server>, request: Request) -> Response {
    let path = request.uri().path();

    match path {
        "/System/Info/Public" => {
            return answer(&json!({
                "ServerName": "Screening Room", "Version": "10.10.7", "Id": "server",
                "ProductName": "Jellyfin Server", "StartupWizardCompleted": true,
            }));
        }
        "/Users/AuthenticateByName" => {
            return answer(&json!({
                "User": {"Id": "viewer", "Name": "test-user"},
                "AccessToken": "test-token", "ServerId": "server",
            }));
        }
        "/Users/Me" | "/Users/viewer" => return answer(&json!({"Id": "viewer"})),
        "/catalog" if server.healthy.load(Ordering::SeqCst) => {
            return (
                [(header::CONTENT_TYPE, "application/atom+xml")],
                "<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Shelf</title><entry><title>Fiction</title><id>fiction</id><link rel=\"subsection\" type=\"application/atom+xml;profile=opds-catalog\" href=\"/fiction\"/></entry><entry><title>Low Tide</title><id>tide</id><link rel=\"http://opds-spec.org/acquisition/open-access\" type=\"application/epub+zip\" href=\"/low-tide.epub\"/></entry></feed>",
            )
                .into_response();
        }
        _ => {}
    }

    server.asked.fetch_add(1, Ordering::SeqCst);

    if !server.healthy.load(Ordering::SeqCst) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    match path {
        "/LiveTv/Channels" => answer(&json!({
            "TotalRecordCount": 1,
            "Items": [{"Id": "news", "Name": "News", "ChannelNumber": "1"}],
        })),
        "/Users/viewer/Views" => answer(&json!({
            "Items": [
                {"Id": "movies", "Name": "Films", "CollectionType": "movies"},
                {"Id": "songs", "Name": "Songs", "CollectionType": "music"},
            ],
        })),
        "/Users/viewer/Items/Latest" => answer(&json!([])),
        "/Items" | "/Users/viewer/Items" => answer(&json!({
            "TotalRecordCount": 1,
            "Items": [{"Id": "movie", "Name": "Northbound", "Type": "Movie"}],
        })),
        _ => answer(&json!({"TotalRecordCount": 0, "Items": []})),
    }
}

pub(super) fn until(pump: &Pump, what: &str, ready: impl Fn() -> bool) {
    let started = Instant::now();

    while !ready() {
        assert!(started.elapsed() < WAIT, "still waiting for {what}");

        pump.clock.set(pump.clock.get() + Duration::from_millis(16));
        pump.step();
        thread::sleep(Duration::from_millis(4));
    }
    rest(pump);
}

pub(super) fn runs_alone(test: &str) -> bool {
    let alone = std::env::var_os(CHILD).is_some();

    if !alone {
        let folder = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("screenshot::review_shots::{test}"),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("HOME", folder.path())
            .env("XDG_RUNTIME_DIR", folder.path())
            .env("XDG_CONFIG_HOME", folder.path())
            .env("XDG_DATA_HOME", folder.path())
            .env("XDG_CACHE_HOME", folder.path())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    alone
}

#[test]
fn trying_again_reaches_the_failed_server_and_brings_the_page_back() {
    if !runs_alone("states::trying_again_reaches_the_failed_server_and_brings_the_page_back") {
        return;
    }

    let runtime = ui_runtime().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let server = Server::default();

    let (app, library) = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let routes = Router::new().fallback(respond).with_state(server.clone());

        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });

        let app = App::start(
            StartConfig {
                database_path: directory.path().join("states.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();

        prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        let account = app
            .sign_in_with_password(
                MediaBrowserKind::Jellyfin,
                vec![address.clone()],
                "test-user".into(),
                "test-password".into(),
                true,
            )
            .await
            .unwrap();
        let profile = app.active_profile().unwrap().id;

        app.set_live_tv_enabled(profile, true).await.unwrap();
        app.add_opds_catalog(
            "Shelf".into(),
            format!("{address}/catalog"),
            String::new(),
            Zeroizing::default(),
        )
        .await
        .unwrap();

        (
            Arc::new(app),
            Page::Library {
                server: account.id,
                library: LibraryId::new("movies"),
            },
        )
    });

    let options = Options::parse(std::iter::empty()).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = bind_session(&ui, &options, Video::Headless, runtime, app, None).unwrap();

    session.router.start(Page::Books);

    let books = ui.global::<BooksData>();

    until(&pump, "the saved catalog", || {
        books.get_rows().iter().any(|row| row.title == "Shelf")
    });

    let row = books
        .get_rows()
        .iter()
        .find(|row| row.title == "Shelf")
        .unwrap()
        .index;

    let open_catalog = || books.invoke_action("open".into(), row);
    let check =
        |name: &str, open: &dyn Fn(), notice: &dyn Fn() -> Notice, full: &dyn Fn() -> bool| {
            server.healthy.store(false, Ordering::SeqCst);
            open();
            until(&pump, &format!("the failed {name}"), || {
                notice().kind == NoticeKind::Failed && !session.router.loading()
            });
            plain(&notice());

            let asked = server.asked.load(Ordering::SeqCst);

            press(&ui, "Try again");
            until(&pump, &format!("{name} to ask its server again"), || {
                server.asked.load(Ordering::SeqCst) > asked && notice().kind == NoticeKind::Failed
            });

            server.healthy.store(true, Ordering::SeqCst);
            press(&ui, "Try again");
            until(&pump, &format!("the content of {name}"), || {
                notice().kind != NoticeKind::Failed && full()
            });
        };

    check(
        "book catalog",
        &open_catalog,
        &|| books.get_notice(),
        &|| books.get_rows().iter().any(|row| row.title == "Fiction"),
    );

    let book = || books.get_rows().iter().find(|row| row.title == "Low Tide");

    books.invoke_action("open".into(), book().unwrap().index);
    until(&pump, "the book", || {
        matches!(session.router.current(), Page::BookReader(_)) && !session.router.loading()
    });
    session.router.back();
    until(&pump, "the shelf the book came from", || {
        session.router.current() == Page::Books && book().is_some()
    });

    assert!(books.get_source_page());

    session.router.open(Page::Schedule);
    until(&pump, "the schedule", || {
        session.router.current() == Page::Schedule && !session.router.loading()
    });
    session.router.open(Page::Books);
    until(&pump, "the first page of Books", || {
        session.router.current() == Page::Books && !session.router.loading()
    });

    assert!(!books.get_source_page());

    let live = ui.global::<LiveTvData>();

    check(
        "live TV",
        &|| session.router.open(Page::LiveTv(LiveTvTab::Guide)),
        &|| live.get_notice(),
        &|| live.get_lineup().row_count() == 1,
    );

    let shown = ui.global::<LibraryData>();

    session.router.open(library.clone());
    until(&pump, "the open library", || {
        session.router.current() == library && shown.get_posters().row_count() == 1
    });

    check(
        "library",
        &|| {
            shown.set_sort(1);
            shown.invoke_sort_selected(1);
        },
        &|| shown.get_notice(),
        &|| shown.get_posters().row_count() == 1,
    );

    assert_eq!(shown.get_sort(), 1);

    for page in [Page::Home, Page::Libraries] {
        server.healthy.store(true, Ordering::SeqCst);
        session.router.open(Page::Schedule);
        until(&pump, "the schedule", || {
            session.router.current() == Page::Schedule && !session.router.loading()
        });
        server.healthy.store(false, Ordering::SeqCst);
        session.router.open(page.clone());
        until(&pump, "an answer from the failed server", || {
            !session.router.loading()
        });

        assert_eq!(session.router.current(), page);

        if page == Page::Home {
            let home = ui.global::<HomeData>();
            let claims: Vec<_> = home
                .get_rails()
                .iter()
                .map(|rail| rail.empty)
                .filter(|empty| empty.contains("your servers") || empty.contains("Start watching"))
                .collect();

            assert!(!home.get_status().is_empty());
            assert!(
                claims.is_empty(),
                "Home claims {claims:?} without an answer"
            );
        }
    }

    session.router.leave();
}
