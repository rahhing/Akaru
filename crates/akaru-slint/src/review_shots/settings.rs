use std::{rc::Rc, sync::Arc, time::Duration};

use akaru_app::App;
use akaru_player::StoryboardStore;
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, SharedString, VecModel,
    platform::{PointerEventButton, WindowEvent},
};
use tokio::runtime::Runtime;

use super::{
    Pump,
    find::{all_labelled, labelled, middle},
    motion::motion_shots,
    review_window,
};
use crate::{
    AppWindow, FocusState, Motion, NavigationEdge, NavigationLabels, PageKind, SettingControl,
    SettingRow, SettingsData, SettingsPanel, ShellLayout,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    keys::Pressed,
    navigation::{Page, RAIL_SETTINGS},
    pages::{
        Command, Context, Controller,
        settings::{SettingsController, SettingsHub, panel, present},
    },
};

const FOLD_FRAMES: usize = 45;
const HANDLE_BEFORE_TEXT: f32 = 22.;

pub(super) fn fixture(
    ui: &AppWindow,
    runtime: &Runtime,
    directory: &std::path::Path,
) -> (Rc<SettingsHub>, Arc<App>) {
    let app = Arc::new(App::synthetic().unwrap());
    let profile = runtime
        .block_on(app.create_profile("Review".into(), None))
        .unwrap();

    runtime
        .block_on(app.switch_profile(profile.id, None))
        .unwrap();

    let artwork = ArtworkStore::install(runtime.handle().clone(), app.clone()).unwrap();
    let ctx = Context::new(
        ui,
        app.clone(),
        runtime.handle().clone(),
        Cards::new(artwork, Frames::open(directory.join("frames"))),
        StoryboardStore::new(directory.join("storyboards"), 0),
        None,
        true,
    );
    let hub = SettingsHub::new(&ctx, ui);
    let weak = Rc::downgrade(&hub);
    let window = ui.as_weak();

    ctx.set_navigator(move |command| {
        if let Command::Open(Page::Settings(tab)) = command
            && let Some(hub) = weak.upgrade()
            && let Some(window) = window.upgrade()
        {
            hub.show(&window, panel(tab).unwrap());
        }
    });
    ui.set_rail_current(RAIL_SETTINGS);
    ui.set_page(PageKind::Settings);
    hub.show(ui, SettingsPanel::Appearance);

    (hub, app)
}

fn capture(width: u32, height: u32) {
    let shots = motion_shots(
        &format!("{width}x{height}"),
        PhysicalSize::new(width, height),
    )
    .unwrap();
    let ui = &shots.ui;
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let settle = || {
        for _ in 0..3 {
            shots.advance(Duration::from_millis(600));
        }
    };
    let take = |name: &str| {
        settle();
        shots.take(name);
    };
    let layout = ui.global::<ShellLayout>();

    data.set_inside(true);
    shots.advance(Duration::from_secs(2));
    take("look-and-feel.png");
    for (edge, label) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);
        take(&format!("bar-{label}.png"));
    }
    layout.set_edge(NavigationEdge::Left);
    layout.set_navigation_labels(NavigationLabels::Always);
    take("bar-expanded.png");
    layout.set_edge(NavigationEdge::Top);
    layout.set_navigation_labels(NavigationLabels::OnHover);
    data.set_appearance_scroll(-560.);
    take("cards-and-motion.png");
    data.set_appearance_scroll(0.);
    data.invoke_change("more:theme".into(), "true".into());
    take("themes.png");
    data.invoke_change("more:theme".into(), "false".into());
    if width == 1440 {
        settle();
        data.invoke_change("navigation.labels".into(), "Always".into());
        shots.strip("labels", 12);
    }

    hub.show(ui, SettingsPanel::Home);
    if width == 1440 {
        shots.strip("section", 12);
    }
    take("home.png");
    data.invoke_move_home(0, 3);
    if width == 1440 {
        shots.strip("reorder", 10);
    }
    take("reordered.png");

    for (panel, name) in [
        (SettingsPanel::Library, "library"),
        (SettingsPanel::LiveTv, "live-tv"),
        (SettingsPanel::Sources, "sources"),
        (SettingsPanel::Player, "playback"),
        (SettingsPanel::Reading, "reading"),
        (SettingsPanel::Streaming, "streaming"),
        (SettingsPanel::TorrentClient, "torrent-client"),
        (SettingsPanel::Downloads, "downloads"),
        (SettingsPanel::AutoDownloader, "auto-downloader"),
        (SettingsPanel::Sharing, "accounts"),
        (SettingsPanel::Shortcuts, "shortcuts"),
        (SettingsPanel::Transfer, "backup"),
        (SettingsPanel::About, "about"),
    ] {
        hub.show(ui, panel);
        take(&format!("{name}.png"));
    }

    data.invoke_search_changed("zoom".into());
    take("search.png");
    data.invoke_action("manga.zoom".into());
    take("search-target.png");
    if width == 1440 {
        data.set_appearance_scroll(0.);
        data.invoke_change("more:manga".into(), "false".into());
        shots.strip("less", 14);
        data.invoke_change("more:manga".into(), "true".into());
        shots.strip("more", 14);
    }
    data.set_appearance_scroll(0.);
    take("reading-more.png");
    data.invoke_change("more:books".into(), "true".into());
    settle();
    data.set_appearance_scroll(-600.);
    take("books-more.png");

    hub.show(ui, SettingsPanel::Sources);
    take("sources-checked.png");
    data.invoke_action("streaming.account:0".into());
    if width == 1440 {
        shots.strip("sheet", 10);
    }
    take("account-link.png");
    data.set_streaming_link_code("231307".into());
    data.set_streaming_link_address("tor.box/link".into());
    data.set_streaming_link_status("Waiting for you to approve it…".into());
    take("account-code.png");
    data.set_streaming_use_key(true);
    take("account-key.png");
    data.set_streaming_login(false);
    data.set_torrent_client_label("qBittorrent".into());
    data.set_torrent_client_url("http://127.0.0.1:8080".into());
    data.set_torrent_client_edit(true);
    take("client-sheet.png");
    data.set_torrent_client_edit(false);

    hub.show(ui, SettingsPanel::About);
    data.invoke_action("license:Inter".into());
    take("license-sheet.png");
    data.set_license("".into());

    hub.show(ui, SettingsPanel::Appearance);
    data.invoke_change("more:theme".into(), "true".into());
    settle();
    data.set_accent_picker_open(true);
    data.set_background_picker_open(true);
    settle();
    data.set_appearance_scroll(-500.);
    take("colour-pickers.png");
    data.set_accent_picker_open(false);
    data.set_background_picker_open(false);

    hub.show(ui, SettingsPanel::Requests);
    take("requests.png");
    hub.show(ui, SettingsPanel::Accounts);
    take("accounts-page.png");

    hub.show(ui, SettingsPanel::About);
    data.set_heading("Media sources".into());
    present(ui, SettingsPanel::Sources, vec![dropdown_row()]);
    settle();

    let row = if height < 754 { 246. } else { 258. };
    let position = LogicalPosition::new(content_right(width) - 60., row);

    click(&shots.pump, ui, position);
    take("dropdown.png");
}

fn content_right(width: u32) -> f32 {
    let width = width as f32;

    width - ((width - 1488.) / 2.).max(48.)
}

pub(super) fn dropdown_row() -> SettingRow {
    let providers = [
        "Any provider",
        "Nyaa · nyaa",
        "AnimeTosho · animetosho",
        "SubsPlease · subsplease",
        "Tokyo Toshokan · tokyotosho",
        "A provider with a remarkably long name · long-provider-name",
    ]
    .map(SharedString::from);

    SettingRow {
        id: "streaming.torrent-provider".into(),
        section: "Trackers and other sources".into(),
        label: "Preferred torrent tracker".into(),
        kind: SettingControl::Choice,
        options: ModelRc::new(VecModel::from(providers.to_vec())),
        ..Default::default()
    }
}

fn pointer(ui: &AppWindow, pump: &Pump, event: WindowEvent) {
    ui.window().dispatch_event(event);
    pump.step();
}

fn click(pump: &Pump, ui: &AppWindow, position: LogicalPosition) {
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        pointer(ui, pump, event);
    }
    pump.run_for(Duration::from_millis(60));
}

#[test]
#[ignore = "renders the settings review into AKARU_REVIEW_SHOTS"]
fn review_settings_compact() {
    capture(1024, 640);
}

#[test]
#[ignore = "renders the settings review into AKARU_REVIEW_SHOTS"]
fn review_settings_regular() {
    capture(1440, 900);
}

#[test]
#[ignore = "renders the settings review into AKARU_REVIEW_SHOTS"]
fn review_settings_wide() {
    capture(1920, 1080);
}

#[test]
#[ignore = "renders the settings review into AKARU_REVIEW_SHOTS"]
fn review_settings_large() {
    capture(2560, 1440);
}

#[test]
fn settings_search_reveals_nested_rows_without_executing_them() {
    let (pump, ui, _context) = review_window(1024, 640);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let zoom = app.manga_reader_settings().unwrap().zoom;

    data.invoke_search_changed("zoom".into());
    pump.step();

    let results = data.get_rows();
    let row = results.iter().find(|row| row.id == "manga.zoom").unwrap();

    assert!(row.detail.contains("Reading"));
    assert_eq!(row.disclosure, "more:manga");
    assert!(data.get_cards().iter().any(|card| card.place == 5));

    data.invoke_action(row.id);
    pump.run_for(Duration::from_millis(140));

    assert_eq!(data.get_panel(), SettingsPanel::Reading);
    assert_eq!(data.get_highlight(), "manga.zoom");
    assert!(!data.get_searching());
    assert!(data.get_rows().iter().any(|row| row.id == "manga.zoom"));
    assert!(data.get_appearance_scroll() < -100.);
    assert_eq!(app.manga_reader_settings().unwrap().zoom, zoom);

    data.invoke_search_changed("qBittorrent".into());
    data.invoke_action("streaming.client".into());
    pump.run_for(Duration::from_millis(100));

    assert_eq!(data.get_panel(), SettingsPanel::Streaming);
    assert!(
        data.get_rows()
            .iter()
            .any(|row| row.id == "streaming.client")
    );

    data.invoke_select(SettingsPanel::Streaming);
    pump.step();

    assert_eq!(data.get_appearance_scroll(), 0.);
}

#[test]
fn settings_home_controls_follow_a_moved_section_and_preserve_hidden_state() {
    let (pump, ui, _context) = review_window(1024, 640);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    hub.show(&ui, SettingsPanel::Home);

    let controller = SettingsController::open(&ui, &hub);
    let focus = ui.global::<FocusState>();
    let name = data.get_rows().row_data(2).unwrap().label;

    focus.set_visible(true);
    controller.focus().borrow().sync(&ui);

    let right = Pressed::plain(char::from(slint::platform::Key::RightArrow).to_string());
    let down = Pressed::plain(char::from(slint::platform::Key::DownArrow).to_string());

    assert_eq!(controller.key(&ui, &right), Some(true));

    controller.focus().borrow_mut().handle(&ui, &down);
    controller.focus().borrow_mut().handle(&ui, &down);
    controller.focus().borrow_mut().handle(&ui, &right);

    let item = controller.focus().borrow().focus().unwrap();

    assert_eq!(focus.get_row(), 3);
    assert_eq!(focus.get_item(), 1);

    data.invoke_change("home.section:0".into(), "false".into());

    assert!(controller.activate(&ui, item));
    assert_eq!(focus.get_row(), 4);

    data.invoke_move_home(1, 3);

    assert_eq!(focus.get_row(), 6);
    assert_eq!(data.get_rows().row_data(5).unwrap().label, name);

    pump.run_for(Duration::from_millis(500));

    let saved = app.home_page_layout().unwrap();

    assert_eq!(saved.items()[3].section.label(), name.as_str());
    assert!(!saved.items()[3].visible);
}

#[test]
fn moving_onto_a_list_of_choices_starts_at_the_saved_one() {
    let (_pump, ui, _context) = review_window(1024, 640);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(&ui, &runtime, directory.path());
    let focus = ui.global::<FocusState>();
    let choice = |id: &str, selected| SettingRow {
        id: id.into(),
        kind: SettingControl::Choice,
        options: ModelRc::new(VecModel::from(
            ["Automatic", "Amber", "Birch", "Cedar"]
                .map(SharedString::from)
                .to_vec(),
        )),
        selected,
        ..Default::default()
    };

    present(
        &ui,
        SettingsPanel::Streaming,
        vec![choice("first", 3), choice("second", 2)],
    );

    let controller = SettingsController::open(&ui, &hub);
    let press = |key| {
        let pressed = Pressed::plain(char::from(key).to_string());

        if controller.key(&ui, &pressed) != Some(true) {
            controller.focus().borrow_mut().handle(&ui, &pressed);
        }
    };

    focus.set_visible(true);
    controller.focus().borrow().sync(&ui);
    press(slint::platform::Key::RightArrow);

    assert_eq!((focus.get_row(), focus.get_item()), (1, 3));

    press(slint::platform::Key::DownArrow);

    assert_eq!((focus.get_row(), focus.get_item()), (2, 2));

    press(slint::platform::Key::RightArrow);
    press(slint::platform::Key::UpArrow);
    press(slint::platform::Key::DownArrow);

    assert_eq!((focus.get_row(), focus.get_item()), (2, 2));
}

#[test]
fn settings_motion_and_navigation_choices_apply_to_the_same_profile() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let layout = ui.global::<ShellLayout>();
    let motion = ui.global::<Motion>();

    motion.set_live(true);
    data.invoke_change("motion.reduce".into(), "Reduced".into());

    assert!(!motion.get_on());

    data.invoke_change("navigation.expand".into(), "true".into());
    data.invoke_change("navigation.keep-expanded".into(), "true".into());

    assert_eq!(layout.get_navigation_labels(), NavigationLabels::Always);

    data.invoke_change("navigation.labels".into(), "Icons only".into());
    data.invoke_change("appearance.navigation-transparency".into(), "0".into());

    assert_eq!(layout.get_navigation_labels(), NavigationLabels::IconsOnly);
    assert_eq!(layout.get_navigation_blur_radius(), 0.0);

    data.invoke_change("motion.reduce".into(), "Full".into());

    assert!(motion.get_on());

    pump.run_for(Duration::from_millis(500));

    let saved = app.settings().unwrap();

    assert_eq!(saved.appearance.navigation_transparency, 0);
    assert_eq!(saved.interface.navigation.label_choice(), "Icons only");
}

#[test]
fn the_compact_side_bar_gives_back_the_names_it_had_before_it_was_folded() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let layout = ui.global::<ShellLayout>();
    let press = |label| {
        pump.run_for(Duration::from_millis(500));
        click(&pump, &ui, middle(labelled(&ui, label)));
    };

    data.invoke_change("appearance.style".into(), "Compact".into());

    for (choice, names) in [
        ("Always", NavigationLabels::Always),
        ("On hover", NavigationLabels::OnHover),
    ] {
        data.invoke_change("navigation.labels".into(), choice.into());
        press("Show icons only");

        assert_eq!(layout.get_navigation_labels(), NavigationLabels::IconsOnly);

        press("Show names");

        assert_eq!(layout.get_navigation_labels(), names);
    }
}

#[test]
fn settings_sidebar_pointer_changes_the_content_and_keeps_the_sidebar_in_place() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let sidebar_link = |section: &str| {
        all_labelled(&ui, section)
            .into_iter()
            .find(|place| place.origin.x < 266.)
            .expect("the sidebar lists every section")
    };

    pump.step();

    let places = ["Home", "Media sources", "Playback", "Look and feel"].map(sidebar_link);

    for (section, place) in ["Home", "Media sources", "Playback", "Look and feel"]
        .into_iter()
        .zip(places)
    {
        click(&pump, &ui, middle(place));

        assert_eq!(data.get_heading(), section);
        assert_eq!(sidebar_link(section), place);
    }
}

#[test]
fn closing_more_options_keeps_the_rows_until_the_fold_ends() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let motion = ui.global::<Motion>();
    let has_zoom = || data.get_rows().iter().any(|row| row.id == "manga.zoom");
    let open = || {
        let rows = data.get_rows();
        rows.iter().any(|row| row.id == "more:manga" && row.checked)
    };

    let settle = || {
        for _ in 0..FOLD_FRAMES {
            pump.step();
        }
    };

    hub.show(&ui, SettingsPanel::Reading);
    pump.step();
    data.invoke_change("more:manga".into(), "true".into());

    assert!(has_zoom());
    assert_eq!(data.get_folding(), 0);

    data.invoke_change("more:manga".into(), "false".into());

    assert!(!has_zoom());

    motion.set_live(true);
    data.invoke_change("more:manga".into(), "true".into());

    assert!(has_zoom() && open());
    assert!(data.get_folding() > 0);

    settle();

    assert_eq!(data.get_folding(), 0);

    data.invoke_change("more:manga".into(), "false".into());
    pump.step();

    assert!(has_zoom() && !open());

    settle();

    assert!(!has_zoom());
    assert_eq!(data.get_folding(), 0);
}

#[test]
fn dragging_a_home_handle_moves_the_section_where_it_is_dropped() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (hub, app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();

    hub.show(&ui, SettingsPanel::Home);
    pump.step();

    let name = data.get_rows().row_data(2).unwrap().label;
    let button = PointerEventButton::Left;
    let text = labelled(&ui, &name);
    let handle = text.min_x() - HANDLE_BEFORE_TEXT;
    let row = middle(text).y;
    let at = |y| LogicalPosition::new(handle, y);

    let start = at(row);
    let end = at(row + 120.);

    pointer(&ui, &pump, WindowEvent::PointerMoved { position: start });
    pointer(
        &ui,
        &pump,
        WindowEvent::PointerPressed {
            position: start,
            button,
        },
    );
    for step in 1..=6 {
        let position = at(row + step as f32 * 20.);

        pointer(&ui, &pump, WindowEvent::PointerMoved { position });
    }

    assert_eq!(data.get_rows().row_data(2).unwrap().label, name);

    pointer(
        &ui,
        &pump,
        WindowEvent::PointerReleased {
            position: end,
            button,
        },
    );
    pump.run_for(Duration::from_millis(500));

    assert_eq!(data.get_rows().row_data(4).unwrap().label, name);
    assert_eq!(
        app.home_page_layout().unwrap().items()[2].section.label(),
        name.as_str()
    );
}
