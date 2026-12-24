use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_app::{ProfileSettings, settings::Rgb};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, Rgb8Pixel, VecModel,
    platform::{Key, WindowEvent},
    private_unstable_api::re_exports::LogicalRect,
    winit_030::winit::event::{ElementState, MouseButton},
};

use super::{
    Options, Pump,
    find::{all_labelled, click, labelled, middle},
    review_window,
};
use crate::{
    AppWindow, BackdropSpotlightData, FieldFocus, FocusState, HomeData, HomeRail, Ids, LibraryData,
    MangaReaderData, Motion, NavState, Navigation, NavigationEdge, NavigationLabels, NoticeData,
    PageKind, Poster, SelectMenu, SettingsData, SettingsPanel, ShellLayout, Slide, TitleMenu,
    appearance,
    keys::named,
    navigation::{Page, Place},
    pages::settings::{appearance_rows, present},
    styles::{self, STYLES},
    window_chrome::history_button,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 900;

fn hover(pump: &Pump, ui: &AppWindow, position: LogicalPosition) {
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    pump.step();
}

fn rest(pump: &Pump) {
    for _ in 0..4 {
        pump.clock.set(pump.clock.get() + Duration::from_secs(1));
        pump.step();
    }
}

fn wheel(pump: &Pump, ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -120.0,
    });
    rest(pump);
}

fn fill(library: &LibraryData<'_>) {
    library.set_posters(ModelRc::new(VecModel::from(
        (0..90)
            .map(|id| Poster {
                id,
                title: "Glass Harbor".into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
}

fn drop_down(pump: &Pump, ui: &AppWindow) {
    let menu = ui.global::<SelectMenu>();

    menu.set_left(400.0);
    menu.set_top(200.0);
    menu.set_bottom(240.0);
    menu.set_field_width(240.0);
    menu.set_options(ModelRc::new(VecModel::from(
        (0..20)
            .map(|index| format!("Choice {index}").into())
            .collect::<Vec<_>>(),
    )));
    menu.set_highlight(0);
    menu.set_open(true);
    rest(pump);
}

fn point_at(ui: &AppWindow, section: i32, row: i32) {
    let focus = ui.global::<FocusState>();

    focus.set_section(section);
    focus.set_row(row);
    focus.set_item(0);
    focus.set_index(0);
    focus.set_visible(true);
}

fn picture(pump: &Pump, area: LogicalRect) -> Vec<Rgb8Pixel> {
    let pixels = pump.pixels.borrow();
    let columns = area.min_x() as usize..area.max_x() as usize;

    (area.min_y() as usize..area.max_y() as usize)
        .flat_map(|y| pixels[y * WIDTH as usize..][columns.clone()].to_vec())
        .collect()
}

fn heart(area: LogicalRect) -> LogicalRect {
    area.inflate(-area.width() / 3.0, -area.height() / 3.0)
}

fn shelf(row: i32, title: &str) -> HomeRail {
    HomeRail {
        row,
        title: title.into(),
        empty: "Nothing here yet.".into(),
        ..Default::default()
    }
}

#[test]
fn a_focused_hero_stays_in_view_while_a_shelf_has_nothing_to_focus() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let home = ui.global::<HomeData>();
    let mut shelves: Vec<_> = (1..12).map(|row| shelf(row, "Movies")).collect();

    shelves.push(shelf(0, "Next up"));
    ui.global::<BackdropSpotlightData>().set_item(Slide {
        id: 1,
        title: "Glass Harbor".into(),
        ..Default::default()
    });
    home.set_managed_layout(true);
    home.set_rails(ModelRc::new(VecModel::from(shelves)));
    ui.set_page(PageKind::Home);
    rest(&pump);
    home.set_scroll(-120.0);
    rest(&pump);
    point_at(&ui, ui.global::<Ids>().get_home(), home.get_feature_row());
    rest(&pump);

    assert_eq!(home.get_scroll(), 0.0);
}

#[test]
fn moving_up_into_the_top_bar_brings_back_the_top_of_the_page() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let ids = ui.global::<Ids>();
    let library = ui.global::<LibraryData>();

    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    fill(&library);
    ui.set_page(PageKind::Library);
    rest(&pump);
    library.set_scroll(-200.0);
    rest(&pump);

    assert_eq!(library.get_scroll(), -200.0);

    point_at(&ui, ids.get_rail(), ids.get_rail_row());
    rest(&pump);

    assert_eq!(library.get_scroll(), 0.0);
}

#[test]
fn the_notification_shortcut_reaches_the_app_while_the_panel_is_open() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let notices = ui.global::<NoticeData>();
    let calls = Rc::new(Cell::new(0));
    let page_keys = Rc::new(Cell::new(0));

    ui.on_key({
        let calls = calls.clone();
        let page_keys = page_keys.clone();

        move |text, _, _, _, alt, _| {
            if alt && text == "n" {
                calls.set(calls.get() + 1);
            } else if text != slint::SharedString::from(Key::Alt) {
                page_keys.set(page_keys.get() + 1);
            }
            true
        }
    });
    ui.set_page(PageKind::Home);
    rest(&pump);
    notices.set_open(true);
    rest(&pump);

    for text in [Key::Alt.into(), "n".into()] {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text });
    }
    for text in ["n".into(), Key::Alt.into()] {
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::RightArrow.into(),
    });

    assert_eq!(calls.get(), 1);
    assert_eq!(page_keys.get(), 0);
}

#[test]
fn a_side_bar_closes_after_a_count_changes_under_the_pointer() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let layout = ui.global::<ShellLayout>();
    let bar = ui.global::<NavState>();
    let away = LogicalPosition::new(700.0, 450.0);

    layout.set_edge(NavigationEdge::Left);
    layout.set_navigation_labels(NavigationLabels::OnHover);
    ui.set_page(PageKind::Home);
    rest(&pump);

    let closed = labelled(&ui, "Downloads");

    hover(&pump, &ui, middle(closed));
    rest(&pump);

    assert!(labelled(&ui, "Downloads").width() > closed.width() + 40.0);

    bar.set_downloads(3);
    rest(&pump);
    hover(&pump, &ui, away);
    rest(&pump);

    assert_eq!(labelled(&ui, "Downloads").width(), closed.width());
}

#[test]
fn a_top_bar_tip_closes_after_its_count_changes_under_the_pointer() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let bar = ui.global::<NavState>();
    let away = LogicalPosition::new(700.0, 450.0);

    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.set_page(PageKind::Home);
    rest(&pump);
    hover(&pump, &ui, middle(labelled(&ui, "Downloads")));
    rest(&pump);

    assert!(ui.get_tip_shown());

    bar.set_downloads(3);
    rest(&pump);
    hover(&pump, &ui, away);
    rest(&pump);

    assert!(!ui.get_tip_shown());
}

fn signs_only(ui: &AppWindow, style: &str) {
    let mut settings = ProfileSettings::default();

    settings.appearance.style = style.into();
    appearance::apply(ui, &settings, &[]);
    ui.global::<ShellLayout>()
        .set_navigation_labels(NavigationLabels::IconsOnly);
    ui.set_page(PageKind::Libraries);
}

fn a_tip_closes_after_its_count_changes(style: &str) {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let away = LogicalPosition::new(700.0, 450.0);

    signs_only(&ui, style);
    rest(&pump);
    hover(&pump, &ui, middle(labelled(&ui, "Downloads")));
    rest(&pump);

    assert!(ui.get_tip_shown());

    ui.global::<NavState>().set_downloads(3);
    rest(&pump);
    hover(&pump, &ui, away);
    rest(&pump);

    assert!(!ui.get_tip_shown());
}

#[test]
fn a_side_bar_tip_closes_after_its_count_changes_under_the_pointer() {
    a_tip_closes_after_its_count_changes("compact");
}

#[test]
fn a_masthead_tip_closes_after_its_count_changes_under_the_pointer() {
    a_tip_closes_after_its_count_changes("magazine");
}

#[test]
fn a_dock_tip_closes_after_its_count_changes_under_the_pointer() {
    a_tip_closes_after_its_count_changes("mosaic");
}

#[test]
fn a_column_tip_closes_after_its_count_changes_under_the_pointer() {
    a_tip_closes_after_its_count_changes("stage");
}

#[test]
fn the_search_page_lights_no_other_entry_of_a_side_bar() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);

    signs_only(&ui, "compact");

    let home_beside = |entry: i32| {
        ui.set_rail_current(entry);
        rest(&pump);

        picture(&pump, heart(labelled(&ui, "Home")))
    };

    let dark = home_beside(Page::Libraries.rail_key());
    let lit = home_beside(Page::Home.rail_key());
    let searching = home_beside(ui.global::<Navigation>().get_search().key);

    assert!(lit != dark);
    assert!(searching == dark);
}

#[test]
fn a_page_on_its_way_out_does_not_open_its_cards() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let home = ui.global::<HomeData>();
    let opened = Rc::new(Cell::new(0));

    home.on_open_title({
        let opened = opened.clone();

        move |_| opened.set(opened.get() + 1)
    });
    home.set_managed_layout(true);
    home.set_rails(ModelRc::new(VecModel::from(vec![HomeRail {
        posters: ModelRc::new(VecModel::from(vec![Poster {
            id: 7,
            title: "Glass Harbor".into(),
            ..Default::default()
        }])),
        ..shelf(2, "Movies")
    }])));
    ui.global::<Motion>().set_live(true);
    ui.set_page(PageKind::Home);
    rest(&pump);

    let card = middle(labelled(&ui, "Glass Harbor"));

    click(&pump, &ui, card);

    assert_eq!(opened.get(), 1);

    ui.set_page(PageKind::Schedule);
    pump.step();

    assert!(!all_labelled(&ui, "Glass Harbor").is_empty());

    click(&pump, &ui, card);

    assert_eq!(opened.get(), 1);
}

fn look_and_feel(ui: &AppWindow, settings: &ProfileSettings) {
    appearance::apply(ui, settings, &[]);
    appearance::choices(ui, settings, &[]);
    present(ui, SettingsPanel::Appearance, appearance_rows(settings));
}

fn bring_into_view(pump: &Pump, ui: &AppWindow, label: &str) {
    let data = ui.global::<SettingsData>();

    while all_labelled(ui, label).is_empty() {
        assert!(
            data.get_appearance_scroll() > -4_000.0,
            "{label} is not on the page"
        );

        data.set_appearance_scroll(data.get_appearance_scroll() - 300.0);
        rest(pump);
    }

    let away = labelled(ui, label).min_y() - HEIGHT as f32 / 2.0;

    data.set_appearance_scroll((data.get_appearance_scroll() - away).min(0.0));
    rest(pump);
}

#[test]
fn a_custom_accent_leaves_no_swatch_lit() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let mut settings = ProfileSettings::default();
    let area = |ui: &AppWindow| {
        let first = labelled(ui, "Iris");
        let last = labelled(ui, "Orchid");

        first.union(&last)
    };

    settings.appearance.accent = Some(Rgb(0x12, 0x34, 0x56));
    look_and_feel(&ui, &settings);
    ui.set_page(PageKind::Settings);
    rest(&pump);
    bring_into_view(&pump, &ui, "Iris");

    let custom = picture(&pump, area(&ui));

    settings.appearance.accent = Some(Rgb(0x39, 0xa7, 0x74));
    look_and_feel(&ui, &settings);
    rest(&pump);

    assert!(picture(&pump, area(&ui)) != custom);

    settings.appearance.accent = Some(Rgb(0x12, 0x34, 0x56));
    look_and_feel(&ui, &settings);
    rest(&pump);

    assert!(picture(&pump, area(&ui)) == custom);
}

#[test]
fn a_theme_from_another_row_leaves_the_first_row_unlit() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let mut settings = ProfileSettings::default();
    let area = |ui: &AppWindow| {
        let first = labelled(ui, "OLED");
        let last = labelled(ui, "Paper");

        first.union(&last)
    };

    appearance::choose_theme(&mut settings, "midnight", &[]);
    look_and_feel(&ui, &settings);
    ui.set_page(PageKind::Settings);
    rest(&pump);
    bring_into_view(&pump, &ui, "OLED");

    let elsewhere = picture(&pump, area(&ui));

    appearance::choose_theme(&mut settings, "glacier", &[]);
    look_and_feel(&ui, &settings);
    rest(&pump);

    appearance::choose_theme(&mut settings, "midnight", &[]);
    look_and_feel(&ui, &settings);
    rest(&pump);

    assert!(picture(&pump, area(&ui)) == elsewhere);
}

#[test]
fn a_page_does_not_scroll_behind_an_open_sheet() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let data = ui.global::<SettingsData>();
    let beside = LogicalPosition::new(960.0, 840.0);

    look_and_feel(&ui, &ProfileSettings::default());
    ui.set_page(PageKind::Settings);
    rest(&pump);
    wheel(&pump, &ui, beside);

    let scrolled = data.get_appearance_scroll();

    assert!(scrolled < 0.0);

    data.set_license_title("Font".into());
    data.set_license("Terms".into());
    rest(&pump);
    wheel(&pump, &ui, beside);

    assert_eq!(data.get_appearance_scroll(), scrolled);
}

#[test]
fn a_page_does_not_scroll_away_from_its_open_drop_down() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let data = ui.global::<SettingsData>();

    look_and_feel(&ui, &ProfileSettings::default());
    ui.set_page(PageKind::Settings);
    rest(&pump);
    drop_down(&pump, &ui);
    wheel(&pump, &ui, LogicalPosition::new(960.0, 840.0));

    assert_eq!(data.get_appearance_scroll(), 0.0);
}

#[test]
fn a_page_does_not_scroll_away_from_an_open_title_menu() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let library = ui.global::<LibraryData>();
    let menu = ui.global::<TitleMenu>();
    let beside = LogicalPosition::new(960.0, 700.0);

    fill(&library);
    ui.set_page(PageKind::Library);
    rest(&pump);
    wheel(&pump, &ui, beside);

    let scrolled = library.get_scroll();

    assert!(scrolled < 0.0);

    menu.set_x(300.0);
    menu.set_y(300.0);
    menu.set_open(true);
    rest(&pump);
    wheel(&pump, &ui, beside);

    assert_eq!(library.get_scroll(), scrolled);
}

#[test]
fn arrow_keys_bring_the_highlighted_choice_back_into_view() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);

    ui.set_page(PageKind::Settings);
    rest(&pump);
    drop_down(&pump, &ui);

    let second = labelled(&ui, "Choice 1");
    let sixth = labelled(&ui, "Choice 5");

    wheel(&pump, &ui, middle(second));

    assert!(labelled(&ui, "Choice 5").min_y() < sixth.min_y());

    ui.global::<SelectMenu>()
        .invoke_key(slint::SharedString::from(Key::DownArrow));
    rest(&pump);

    let highlighted = labelled(&ui, "Choice 1");

    assert!(highlighted.min_y() >= 240.0, "{highlighted:?}");
}

#[test]
fn a_manga_page_does_not_turn_behind_the_reader_settings() {
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);
    let reader = ui.global::<MangaReaderData>();
    let turns = Rc::new(Cell::new(0));
    let beside = LogicalPosition::new(300.0, 450.0);

    reader.on_turn({
        let turns = turns.clone();

        move |_| turns.set(turns.get() + 1)
    });
    reader.set_mode(1);
    reader.set_zoom(1.0);
    ui.set_page(PageKind::MangaReader);
    rest(&pump);
    wheel(&pump, &ui, beside);

    assert_eq!(turns.get(), 1);

    reader.set_controls(true);
    rest(&pump);
    wheel(&pump, &ui, beside);

    assert_eq!(turns.get(), 1);
}

#[test]
fn an_open_home_panel_keeps_keys_away_from_the_page_behind_it() {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);

    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();

    session.router.start(Page::Home);
    pump.run_for(Duration::from_millis(200));

    let home = ui.global::<HomeData>();
    let focus = ui.global::<FocusState>();
    let press = |name| {
        ui.invoke_key(
            named(name).unwrap().into(),
            false,
            false,
            false,
            false,
            false,
        )
    };
    let place = || (focus.get_section(), focus.get_row(), focus.get_item());

    ui.invoke_navigate(ui.global::<Ids>().get_more());
    press("escape");
    home.invoke_open_panel(3);

    let before = place();

    assert_eq!(home.get_panel(), 3);
    assert_ne!(before.0, -1);

    for name in ["right", "left", "down", "right", "up", "enter"] {
        press(name);

        assert_eq!(place(), before, "{name}");
    }

    assert_eq!(session.router.current(), Page::Home);
    assert!(!home.get_actions_open());
    assert_eq!(home.get_panel(), 3);

    press("escape");

    assert_eq!(home.get_panel(), 0);
}

#[test]
fn a_title_reached_by_going_back_lights_the_link_it_was_opened_from_in_every_style() {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(WIDTH, HEIGHT);

    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();
    let title = Page::Title(crate::synthetic_key("1"));
    let settings = Page::Settings(akaru_app::SettingsTab::Appearance);

    let step = |arrow| {
        ui.invoke_key(
            named(arrow).unwrap().into(),
            false,
            false,
            false,
            !cfg!(target_os = "macos"),
            cfg!(target_os = "macos"),
        );
        pump.run_for(Duration::from_millis(80));
    };
    let click = |button| {
        for state in [ElementState::Pressed, ElementState::Released] {
            assert!(history_button(&ui, button, state));
        }
        pump.run_for(Duration::from_millis(80));
    };
    let lit = || ui.get_rail_current();

    for style in STYLES {
        styles::apply(&ui, style);

        for (from, link) in [
            (Page::Home, Place::Home),
            (Page::Libraries, Place::Libraries),
        ] {
            session.router.reset(from);
            session.router.open(title.clone());
            pump.run_for(Duration::from_millis(80));

            assert_eq!(session.router.current(), title, "{}", style.name);
            assert_eq!(lit(), link.key(), "{}: opened", style.name);

            session.router.open(settings.clone());
            pump.run_for(Duration::from_millis(80));

            assert_eq!(lit(), Place::Settings.key(), "{}: settings", style.name);

            step("left");

            assert_eq!(session.router.current(), title, "{}", style.name);
            assert_eq!(lit(), link.key(), "{}: back", style.name);

            step("right");

            assert_eq!(session.router.current(), settings, "{}", style.name);
            assert_eq!(lit(), Place::Settings.key(), "{}: forward", style.name);

            click(MouseButton::Back);

            assert_eq!(session.router.current(), title, "{}", style.name);

            ui.global::<FieldFocus>().set_editing(true);
            click(MouseButton::Forward);
            ui.global::<FieldFocus>().set_editing(false);

            assert_eq!(session.router.current(), settings, "{}", style.name);
        }
    }
}
