use std::{rc::Rc, sync::Arc, time::Duration};

use akaru_app::App;
use akaru_player::StoryboardStore;
use slint::{
    ComponentHandle, LogicalPosition, Model, PhysicalSize,
    platform::{PointerEventButton, WindowEvent},
};
use tokio::runtime::Runtime;

use super::{motion::motion_shots, review_window};
use crate::{
    AppWindow, FocusState, Motion, NavigationEdge, NavigationLabels, PageKind, SettingsData,
    SettingsPanel, ShellLayout,
    artwork_store::ArtworkStore,
    cards::Cards,
    frames::Frames,
    keys::Pressed,
    navigation::{Page, RAIL_SETTINGS},
    pages::{
        Command, Context, Controller,
        settings::{SettingsController, SettingsHub, panel},
    },
};

fn fixture(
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
    let layout = ui.global::<ShellLayout>();

    shots.advance(Duration::from_secs(2));
    shots.take("look-and-feel.png");
    for (edge, label) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);
        shots.take(&format!("bar-{label}.png"));
    }
    layout.set_edge(NavigationEdge::Left);
    layout.set_navigation_labels(NavigationLabels::Always);
    shots.take("bar-expanded.png");
    layout.set_edge(NavigationEdge::Top);
    layout.set_navigation_labels(NavigationLabels::OnHover);
    data.set_appearance_scroll(-1100.);
    shots.take("cards-and-motion.png");
    data.set_appearance_scroll(0.);
    data.invoke_change("more:theme".into(), "true".into());
    shots.take("themes.png");
    data.invoke_change("more:theme".into(), "false".into());
    if width == 1440 {
        shots.advance(Duration::from_secs(1));
        data.invoke_change("navigation.labels".into(), "Always".into());
        shots.strip("labels", 12);
    }

    hub.show(ui, SettingsPanel::Home);
    if width == 1440 {
        shots.strip("section", 12);
    }
    shots.take("home.png");
    data.invoke_move_home(0, 3);
    if width == 1440 {
        shots.strip("reorder", 10);
    }
    shots.take("reordered.png");

    for (panel, name) in [
        (SettingsPanel::Library, "library"),
        (SettingsPanel::LiveTv, "live-tv"),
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
        shots.take(&format!("{name}.png"));
    }

    data.invoke_search_changed("zoom".into());
    shots.take("search.png");
    data.invoke_action("manga.zoom".into());
    shots.take("search-target.png");
    data.invoke_change("more:manga".into(), "false".into());
    shots.advance(Duration::from_secs(1));
    data.invoke_change("more:manga".into(), "true".into());
    if width == 1440 {
        shots.strip("more", 10);
    }
    shots.take("reading-more.png");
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
    let name = data.get_rows().row_data(1).unwrap().label;

    focus.set_visible(true);
    controller.focus().borrow().sync(&ui);

    let right = Pressed::plain(char::from(slint::platform::Key::RightArrow).to_string());
    let down = Pressed::plain(char::from(slint::platform::Key::DownArrow).to_string());

    assert_eq!(controller.key(&ui, &right), Some(true));

    controller.focus().borrow_mut().handle(&ui, &down);
    controller.focus().borrow_mut().handle(&ui, &right);

    let item = controller.focus().borrow().focus().unwrap();

    assert_eq!(focus.get_row(), 2);
    assert_eq!(focus.get_item(), 1);

    data.invoke_change("home.section:0".into(), "false".into());

    assert!(controller.activate(&ui, item));
    assert_eq!(focus.get_row(), 3);

    data.invoke_move_home(1, 3);

    assert_eq!(focus.get_row(), 5);
    assert_eq!(data.get_rows().row_data(4).unwrap().label, name);

    pump.run_for(Duration::from_millis(500));

    let saved = app.home_page_layout().unwrap();

    assert_eq!(saved.items()[3].section.label(), name.as_str());
    assert!(!saved.items()[3].visible);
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
fn settings_sidebar_pointer_changes_the_content_and_keeps_the_sidebar_in_place() {
    let (pump, ui, _context) = review_window(1440, 900);
    let runtime = Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();

    let (_hub, _app) = fixture(&ui, &runtime, directory.path());
    let data = ui.global::<SettingsData>();
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;

        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
            pump.step();
        }
        pump.run_for(Duration::from_millis(60));
    };

    pump.step();
    click(133., 314.);

    assert_eq!(data.get_heading(), "Home");

    click(133., 447.);

    assert_eq!(data.get_heading(), "Playback");

    click(133., 268.);

    assert_eq!(data.get_heading(), "Look and feel");
}
