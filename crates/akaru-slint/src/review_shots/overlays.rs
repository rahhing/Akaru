use std::{cell::Cell, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::{
    Shots, idle::every_style::hold_in_hand, lockers, match_row, motion::motion_shots, music_art,
    profile, review_window, save, seerr_season, still, strings,
};
use crate::{
    AppWindow, BooksData, FocusState, HomeData, HoverCard, LinkChatRow, LinkData, LinkDeviceRow,
    MenuIcon, MetadataData, Motion, NavigationEdge, NoticeData, NoticeRow, NoticeTone, PageKind,
    PlaybackFailure, PlexDiscoverCard, PlexDiscoverData, Poster, ProfilesData, RewatchData,
    SeerrData, SelectMenu, SettingsData, ShellLayout, Tip, TitleData, TitleHeader, TitleMenu,
    TitleMenuItem, VideoData, roam::Roam,
};

fn press(ui: &AppWindow, key: Key) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

fn click(ui: &AppWindow, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
}

#[test]
fn menus_trap_keys_release_pointer_and_restore_page_focus_on_dismissal() {
    let (pump, ui, _context) = review_window(1024, 640);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let focus = ui.global::<FocusState>();
    let title = ui.global::<TitleMenu>();
    let profiles = ui.global::<ProfilesData>();

    ui.on_key(move |_, _, _, _, _, _| {
        count.set(count.get() + 1);
        true
    });
    Rc::new(Roam::default()).bind(&ui);
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Home);
    focus.set_visible(true);
    focus.set_section(2);
    focus.set_row(10);
    focus.set_item(3);
    pump.step();
    profiles.set_menu_open(true);
    pump.step();
    title.set_x(200.0);
    title.set_y(100.0);
    title.set_open(true);
    pump.step();
    pump.clock.set(pump.clock.get() + Duration::from_secs(1));
    pump.step();
    press(&ui, Key::Tab);
    press(&ui, Key::DownArrow);
    press(&ui, Key::Escape);
    pump.step();

    assert!(!title.get_open() && profiles.get_menu_open());
    assert_eq!(calls.get(), 0);

    click(&ui, 270., 124.);
    pump.step();

    assert!(!profiles.get_menu_open());
    assert_eq!(
        (focus.get_section(), focus.get_row(), focus.get_item()),
        (2, 10, 3)
    );

    pump.run_for(Duration::from_millis(400));
    press(&ui, Key::RightArrow);

    assert_eq!(calls.get(), 1);
}

#[test]
fn sheet_tab_cycle_and_escape_do_not_move_the_page() {
    let (pump, ui, _context) = review_window(1024, 640);
    let settings = ui.global::<SettingsData>();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();

    ui.on_key(move |_, _, _, _, _, _| {
        count.set(count.get() + 1);
        true
    });
    Rc::new(Roam::default()).bind(&ui);
    ui.set_page(PageKind::Settings);
    pump.step();
    settings.set_license_title("Licences".into());
    settings.set_license("Licence text".into());
    pump.step();
    for _ in 0..6 {
        press(&ui, Key::Tab);
        pump.step();
        press(&ui, Key::RightArrow);
        pump.step();
    }
    press(&ui, Key::Escape);
    pump.step();
    pump.step();

    assert!(settings.get_license().is_empty());
    assert_eq!(calls.get(), 0);

    press(&ui, Key::RightArrow);

    assert_eq!(calls.get(), 1);
}

#[test]
fn reduced_motion_opens_and_closes_at_once_and_open_surfaces_rest() {
    let (pump, ui, _context) = review_window(1024, 640);
    let notices = ui.global::<NoticeData>();
    let picture = || {
        pump.window.request_redraw();
        pump.step();
        pump.pixels
            .borrow()
            .iter()
            .map(|pixel| [pixel.r, pixel.g, pixel.b])
            .collect::<Vec<_>>()
    };

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Home);
    for _ in 0..80 {
        pump.step();
    }

    let closed = picture();

    notices.set_open(true);
    pump.step();

    let opened = picture();

    pump.clock.set(pump.clock.get() + Duration::from_secs(1));

    let rested = picture();

    assert!(closed != opened);
    assert!(opened == rested);

    notices.set_open(false);
    pump.step();

    assert!(picture() == closed);

    ui.global::<ShellLayout>().set_reduced_motion(false);
    notices.set_open(true);
    pump.step();

    assert!(pump.window.has_active_animations());

    for _ in 0..60 {
        pump.step();
    }

    assert!(!pump.window.has_active_animations());
}

fn render(width: u32, height: u32) {
    let shots = motion_shots(
        &format!("{width}x{height}"),
        PhysicalSize::new(width, height),
    )
    .unwrap();

    draw(&shots);
}

fn render_in_hand(width: u32, height: u32) {
    let size = PhysicalSize::new(width, height);
    let shots = motion_shots(&format!("touch-{width}x{height}"), size).unwrap();

    hold_in_hand(&shots.pump, &shots.ui, size);
    draw(&shots);
}

fn draw(shots: &Shots) {
    let ui = &shots.ui;
    let width = shots.size.width;
    let profiles = ui.global::<ProfilesData>();
    let people = [
        profile(1, "Local profile", 1, false, true),
        profile(2, "Family", 2, true, false),
        profile(3, "Guest", 4, false, false),
    ];

    ui.set_page(PageKind::Home);
    crate::pages::home::show_banner(&ui.global::<HomeData>(), lockers());
    profiles.set_current(people[0].clone());
    profiles.set_profiles(ModelRc::from(people.as_slice()));
    profiles.set_can_delete(true);
    profiles.set_editor_name("Local profile".into());
    shots.settle_overlay();
    profiles.set_menu_open(true);
    shots.overlay_strip("profile-open", 8);
    shots.overlay("profile-menu");
    profiles.set_menu_open(false);
    shots.overlay_strip("profile-close", 4);
    profiles.set_editor_open(true);
    shots.overlay("profile-editor");
    profiles.set_confirm_delete(true);
    shots.overlay("profile-confirm");
    profiles.set_editor_open(false);

    let data = ui.global::<MetadataData>();
    let menu = ui.global::<TitleMenu>();

    menu.set_x(256.);
    menu.set_y(142.);
    data.set_menu_title("Orbit of Ash".into());
    data.set_menu_detail("Plex · Living room".into());
    data.set_menu_items(ModelRc::new(VecModel::from(
        [
            "Edit details",
            "Fix match",
            "Refresh details",
            "Mark as watched",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, label)| TitleMenuItem {
            icon: [
                MenuIcon::Edit,
                MenuIcon::Search,
                MenuIcon::Refresh,
                MenuIcon::Done,
            ][index],
            label: label.into(),
            divider: index == 3,
            key: index as i32,
        })
        .collect::<Vec<_>>(),
    )));
    menu.set_open(true);
    shots.overlay("title-menu");
    menu.set_open(false);
    data.set_editor_heading("Edit details".into());
    data.set_editor_note("Changes apply to this copy in your library.".into());
    data.set_title("Orbit of Ash".into());
    data.set_year("2024".into());
    data.set_genres("Adventure, Drama".into());
    data.set_summary("An explorer returns from the last station in orbit.".into());
    data.set_editor_open(true);
    shots.overlay_strip("editor-open", 8);
    shots.overlay("editor");
    data.set_match_heading("Find title details".into());
    data.set_match_note("Choose an entry to use its details.".into());
    data.set_providers(strings(&["Plex", "AniList", "TVmaze", "Kitsu"]));
    data.set_query("Orbit".into());
    data.set_results(ModelRc::new(VecModel::from(vec![
        match_row(
            "Orbit of Ash",
            "2024 · Series",
            "An explorer returns from orbit.",
            1,
            true,
        ),
        match_row(
            "The Last Orbit",
            "2024 · Film",
            "Two friends face the unexpected.",
            2,
            false,
        ),
    ])));
    data.set_match_open(true);
    shots.overlay("matching");
    data.set_match_open(false);
    data.set_editor_open(false);

    let notices = ui.global::<NoticeData>();
    let rows = [
        NoticeRow {
            id: 1,
            slot: 1,
            heading: "Download complete".into(),
            detail: "Orbit of Ash · Episode 4".into(),
            tone: NoticeTone::Success,
            link: true,
            ..Default::default()
        },
        NoticeRow {
            id: 2,
            slot: 2,
            heading: "Your library is up to date".into(),
            ..Default::default()
        },
    ];

    notices.set_history(ModelRc::from(rows.as_slice()));
    notices.set_toasts(ModelRc::from(rows.as_slice()));
    shots.overlay_strip("toast-open", 8);
    shots.overlay("toasts");
    notices.set_toasts(ModelRc::from(&rows[1..]));
    shots.overlay_strip("toast-dismiss", 9);
    notices.set_open(true);
    shots.overlay("notifications");
    notices.set_toasts(ModelRc::default());
    notices.set_open(false);

    let seerr = ui.global::<SeerrData>();

    seerr.set_sheet_title("Skyline Festival".into());
    seerr.set_sheet_subtitle("Series · 2024 · 3 seasons".into());
    seerr.set_sheet_overview("A summer festival brings three friends back together.".into());
    seerr.set_sheet_poster(music_art(1, false));
    seerr.set_sheet_status("1 of 3 seasons".into());
    seerr.set_sheet_requestable(true);
    seerr.set_sheet_pick_seasons(true);
    seerr.set_sheet_seasons(ModelRc::new(VecModel::from(vec![
        seerr_season("Season 1", "Available", false, false),
        seerr_season("Season 2", "12 episodes", true, true),
        seerr_season("Season 3", "12 episodes", true, false),
    ])));
    seerr.set_sheet_can_4k(true);
    seerr.set_sheet_advanced(true);
    seerr.set_sheet_servers(strings(&["Living room", "Bedroom"]));
    seerr.set_sheet_server("Living room".into());
    seerr.set_sheet_profiles(strings(&["HD", "Anime", "Highest quality"]));
    seerr.set_sheet_profile("Anime".into());
    seerr.set_sheet_folders(strings(&["Shows", "Anime"]));
    seerr.set_sheet_folder("Anime".into());
    seerr.set_sheet_submit_label("Request 1 season".into());
    seerr.set_sheet_open(true);
    shots.overlay("request");
    seerr.set_sheet_open(false);

    let link = ui.global::<LinkData>();

    link.set_enabled(true);
    link.set_devices(ModelRc::from(
        &[LinkDeviceRow {
            name: "Living room".into(),
            detail: "Connected".into(),
            online: true,
            approved: true,
            ..Default::default()
        }][..],
    ));
    link.set_open(true);
    shots.overlay("link");
    link.set_open(false);
    link.set_party("Orbit of Ash".into());
    link.set_participant_label("2 people watching".into());
    link.set_chat(ModelRc::from(
        &[LinkChatRow {
            sender: "Guest".into(),
            message: "Ready when you are.".into(),
        }][..],
    ));
    link.set_chat_open(true);
    shots.overlay("chat");
    link.set_chat_open(false);
    link.set_party("".into());

    let hover = ui.global::<HoverCard>();

    hover.invoke_show(
        Poster {
            title: "Orbit of Ash".into(),
            format_line: "Series · 2024".into(),
            action: "Watch".into(),
            cover: music_art(1, false),
            banner: still(160),
            has_banner: true,
            ..Default::default()
        },
        190.,
        166.,
        222.,
        366.,
    );
    shots.overlay("hover");
    hover.set_open(false);

    let tip = ui.global::<Tip>();

    tip.set_x(width as f32 * 0.55);
    tip.set_y(130.);
    tip.set_text("Open downloads".into());
    tip.set_open(true);
    ui.set_route_loading(true);
    shots.overlay("tooltip-loading");
    tip.set_open(false);
    ui.set_route_loading(false);

    let rewatch = ui.global::<RewatchData>();

    rewatch.set_ticket(1);
    rewatch.set_label("Orbit of Ash".into());
    shots.overlay("rewatch");
    rewatch.set_ticket(0);

    let failure = ui.global::<PlaybackFailure>();

    failure.set_reason("File not found".into());
    failure.set_advice("Check the drive or choose another copy.".into());
    failure.set_choose_source(true);
    failure.set_visible(true);
    shots.overlay("playback-failure");
    failure.set_visible(false);

    let layout = ui.global::<ShellLayout>();

    for (edge, label) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);
        profiles.set_menu_open(true);
        shots.overlay(&format!("menu-{label}"));
        profiles.set_menu_open(false);
        shots.settle_overlay();
    }

    layout.set_edge(NavigationEdge::Top);
    ui.set_page(PageKind::Title);
    ui.global::<TitleData>().set_header(TitleHeader {
        title: "Orbit of Ash".into(),
        cover: music_art(4, false),
        ..Default::default()
    });
    shots.settle_overlay();

    let video = ui.global::<VideoData>();

    video.set_trailer(true);
    video.set_still(still(120));
    ui.set_page(PageKind::Player);
    shots.overlay("trailer");
    video.set_trailer(false);
    settings_surfaces(shots);
    book_match(shots);
    player_popups(shots);
}

fn settings_surfaces(shots: &Shots) {
    let settings = shots.ui.global::<SettingsData>();
    let plex = shots.ui.global::<PlexDiscoverData>();

    shots.ui.set_page(PageKind::Settings);
    settings.set_license_title("Inter".into());
    settings.set_license(
        "Permission is hereby granted, free of charge, to use this font. "
            .repeat(40)
            .into(),
    );
    shots.overlay("licence");
    settings.set_license("".into());

    shots.ui.set_page(PageKind::Discover);
    plex.set_selected(PlexDiscoverCard {
        id: 1,
        name: "Orbit of Ash".into(),
        detail: "Series · 2024".into(),
        summary: "An explorer returns from the last station in orbit.".into(),
        poster: music_art(1, false),
    });
    plex.set_details_open(true);
    shots.overlay("plex-details");
    plex.set_details_open(false);
}

fn book_match(shots: &Shots) {
    let books = shots.ui.global::<BooksData>();

    shots.ui.set_page(PageKind::Books);
    books.set_heading("Books".into());
    shots.settle_overlay();
    books.set_matches(strings(&["Orbit of Ash", "The Last Orbit"]));
    books.set_link_book(true);
    shots.overlay_strip("book-match-open", 8);
    shots.overlay("book-match");

    let select = (0..shots.size.width)
        .step_by(20)
        .flat_map(|x| (60..400).step_by(12).map(move |y| (x as f32, y as f32)))
        .find(|&(x, y)| {
            click(&shots.ui, x, y);
            shots.pump.step();
            shots.ui.global::<SelectMenu>().get_open()
        });

    assert!(select.is_some(), "the match list opens from the page");

    shots.overlay_strip("book-select-open", 8);
    shots.overlay("book-select");
    press(&shots.ui, Key::Escape);
    shots.settle_overlay();
    books.set_link_book(false);
}

fn player_popups(shots: &Shots) {
    let video = shots.ui.global::<VideoData>();

    video.set_still(still(200));
    video.set_can_seek(true);
    video.set_controls_visible(true);
    shots.ui.set_page(PageKind::Player);
    shots.settle_overlay();
    video.set_skip_label("Skip intro".into());
    video.set_toast("Subtitles off".into());
    shots.overlay_strip("player-skip-open", 8);
    shots.overlay("player-skip");
    video.set_skip_label("".into());
    video.set_toast("".into());
    shots.overlay_strip("player-skip-close", 4);
    shots.settle_overlay();
    video.set_next_title("The long way home".into());
    video.set_next_detail("Season 1".into());
    video.set_next_art(still(90));
    video.set_countdown(8);
    video.set_up_next("Episode 5".into());
    shots.overlay("player-next");
    video.set_up_next("".into());
    video.set_next_title("".into());
    video.set_next_detail("".into());
    video.set_countdown(0);
    shots.overlay_strip("player-next-close", 4);
}

impl Shots {
    fn settle_overlay(&self) {
        self.pump.step();
        self.advance(Duration::from_millis(720));
        self.advance(Duration::from_millis(720));
    }

    fn overlay(&self, name: &str) {
        self.settle_overlay();
        save(
            &self.output.join(format!("{name}.png")),
            &self.pump,
            self.size,
        )
        .unwrap();
    }

    fn overlay_strip(&self, name: &str, count: u32) {
        if self.size.width == 1440 {
            self.strip(name, count);
        }
    }
}

#[test]
#[ignore = "renders compact overlays"]
fn review_overlays_compact() {
    render(1024, 640);
}

#[test]
#[ignore = "renders overlays and motion strips"]
fn review_overlays_regular() {
    render(1440, 900);
}

#[test]
#[ignore = "renders wide overlays"]
fn review_overlays_wide() {
    render(1920, 1080);
}

#[test]
#[ignore = "renders large overlays"]
fn review_overlays_large() {
    render(2560, 1440);
}

#[test]
#[ignore = "renders the overlays of a phone"]
fn review_overlays_phone() {
    render_in_hand(390, 844);
}

#[test]
#[ignore = "renders the overlays of the smallest phone"]
fn review_overlays_small_phone() {
    render_in_hand(360, 640);
}

#[test]
#[ignore = "renders the overlays of an upright tablet"]
fn review_overlays_tablet() {
    render_in_hand(834, 1194);
}
