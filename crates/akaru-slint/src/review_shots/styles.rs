use std::{cell::Cell, collections::BTreeSet, path::PathBuf, rc::Rc, time::Duration};

use akaru_app::{ProfileSettings, settings::MotionPreference};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize};

use super::{
    Shots,
    browse::{fill_home, show_features, slides},
    find::{all_labelled, click, labelled, middle},
    motion::motion_shots,
    review_window,
};
use crate::{
    BackdropSpotlightData, FocusState, HomeData, Ids, Motion, MountedStyles, Navigation,
    NavigationEdge, PageKind, ShellLayout, Styles,
    styles::{self, Look, STYLES, Style},
};

const LONG: &str = "The Extraordinarily Long and Winding Chronicle of the Last Lighthouse Keeper at the End of the Northern Sea";

fn asked_for() -> impl Iterator<Item = &'static Style> {
    let only = std::env::var("AKARU_REVIEW_STYLE").unwrap_or_default();

    STYLES
        .iter()
        .filter(move |style| only.is_empty() || only.split(',').any(|key| key == style.key))
}

fn rest(shots: &Shots) {
    for _ in 0..8 {
        shots.advance(Duration::from_millis(250));
    }
}

fn focus(shots: &Shots, row: i32, index: i32) {
    let state = shots.ui.global::<FocusState>();

    state.set_section(shots.ui.global::<Ids>().get_home());
    state.set_row(row);
    state.set_index(index);
    state.set_item(index);
    state.set_visible(row >= 0);
}

fn pictures(width: u32, height: u32) {
    let shots = motion_shots(&format!("styles-{width}"), PhysicalSize::new(width, height)).unwrap();
    let ui = &shots.ui;
    let home = ui.global::<HomeData>();
    let layout = ui.global::<ShellLayout>();

    crate::smart_backdrop::bind(ui);
    styles::offer(ui);
    ui.set_page(PageKind::Home);
    for style in asked_for() {
        let take = |state: &str| {
            rest(&shots);
            shots.take(&format!("{}-{state}.png", style.key));
        };

        styles::apply(ui, style);
        fill_home(ui);
        take("top");

        layout.set_edge(NavigationEdge::Left);
        take("left-bar");
        layout.set_edge(NavigationEdge::Top);

        home.set_scroll(-(height as f32) * 0.62);
        take("scrolled");
        home.set_scroll(0.0);

        focus(&shots, home.get_feature_row(), 0);
        take("focus-feature");
        focus(&shots, 5, 2);
        take("focus-shelf");
        focus(&shots, -1, -1);
        home.set_scroll(0.0);

        let mut long = slides();

        long[0].title = LONG.into();
        show_features(ui, long);
        take("long-title");

        home.set_backdrop_enabled(false);
        take("no-backdrop");
        home.set_backdrop_enabled(true);

        home.set_no_sources(true);
        home.set_rails(ModelRc::default());
        ui.global::<BackdropSpotlightData>()
            .set_item(Default::default());
        take("empty");
        home.set_no_sources(false);
    }

    fill_home(ui);
    home.set_actions_open(true);
    rest(&shots);
    shots.take("menu.png");
    home.set_actions_open(false);
    home.set_panel(ui.global::<Styles>().get_panel());
    rest(&shots);
    shots.take("picker.png");
}

#[test]
#[ignore = "renders every style into AKARU_REVIEW_SHOTS"]
fn review_styles_wide() {
    pictures(1920, 1080);
}

#[test]
#[ignore = "renders every style into AKARU_REVIEW_SHOTS"]
fn review_styles_regular() {
    pictures(1440, 900);
}

#[test]
#[ignore = "renders every style into AKARU_REVIEW_SHOTS"]
fn review_styles_compact() {
    pictures(1024, 640);
}

#[test]
#[ignore = "renders every style into AKARU_REVIEW_SHOTS"]
fn review_styles_huge() {
    pictures(3840, 2160);
}

fn stage() -> Shots {
    stage_from(PageKind::Home)
}

fn stage_from(page: PageKind) -> Shots {
    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    styles::offer(&ui);
    ui.set_page(page);
    fill_home(&ui);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size,
    };

    rest(&shots);
    shots
}

fn bright_pixels_below_the_navigation(shots: &Shots) -> usize {
    const NAVIGATION: usize = 120;
    const BRIGHT: u8 = 200;

    shots
        .pump
        .pixels
        .borrow()
        .iter()
        .skip(NAVIGATION * shots.pump.width)
        .filter(|pixel| pixel.r > BRIGHT && pixel.g > BRIGHT && pixel.b > BRIGHT)
        .count()
}

#[test]
fn home_is_drawn_on_its_first_visit_and_after_every_change_of_style() {
    const TITLES: usize = 1000;

    let shots = stage_from(PageKind::Settings);

    shots.ui.set_page(PageKind::Home);
    rest(&shots);

    assert!(bright_pixels_below_the_navigation(&shots) > TITLES);

    for style in STYLES.iter().rev() {
        styles::apply(&shots.ui, style);
        rest(&shots);

        assert!(
            bright_pixels_below_the_navigation(&shots) > TITLES,
            "{} stays dark",
            style.key
        );
    }
}

#[test]
fn every_listed_style_has_its_folder_and_every_folder_is_listed() {
    let (_pump, ui, _context) = review_window(1024, 640);

    let folders: BTreeSet<_> = ui
        .global::<MountedStyles>()
        .get_keys()
        .iter()
        .map(|key| key.to_string())
        .collect();
    let listed: BTreeSet<_> = STYLES.iter().map(|style| style.key.to_owned()).collect();
    let names: BTreeSet<_> = STYLES.iter().map(|style| style.name).collect();

    assert_eq!(folders, listed);
    assert_eq!(listed.len(), STYLES.len());
    assert_eq!(names.len(), STYLES.len());
    assert!(
        STYLES
            .iter()
            .all(|style| !style.line.is_empty() && !style.preview.is_empty())
    );
}

#[test]
fn a_style_draws_its_own_navigation_exactly_when_it_says_so() {
    let (_pump, ui, _context) = review_window(1024, 640);

    let drawn: BTreeSet<_> = ui
        .global::<MountedStyles>()
        .get_navigations()
        .iter()
        .map(|key| key.to_string())
        .collect();
    let declared: BTreeSet<_> = STYLES
        .iter()
        .filter(|style| style.navigation.is_some())
        .map(|style| style.key.to_owned())
        .collect();

    assert_eq!(drawn, declared);
}

#[test]
fn the_interface_starts_with_the_look_of_the_first_style() {
    let (_pump, ui, _context) = review_window(1024, 640);

    assert_eq!(Look::shown(&ui), STYLES[0].look);
}

#[test]
fn a_chosen_style_shows_its_whole_look() {
    let (_pump, ui, _context) = review_window(1024, 640);

    for style in STYLES.iter().rev() {
        styles::apply(&ui, style);

        assert_eq!(Look::shown(&ui), style.look, "{}", style.key);
    }
}

#[test]
fn reduced_motion_changes_the_style_without_an_animation() {
    let shots = stage();

    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    rest(&shots);
    for style in STYLES {
        styles::apply(&shots.ui, style);
        for _ in 0..4 {
            shots.advance(Duration::from_millis(16));
        }

        assert!(
            !shots.ui.window().has_active_animations(),
            "{} still moves with reduced motion",
            style.key
        );
    }
}

#[test]
fn a_new_style_asks_for_its_own_focus_rows() {
    let shots = stage();
    let asked = Rc::new(Cell::new(0));
    let asks = asked.clone();

    shots
        .ui
        .global::<HomeData>()
        .on_feature_changed(move || asks.set(asks.get() + 1));
    for style in &STYLES[1..] {
        asked.set(0);
        styles::apply(&shots.ui, style);
        rest(&shots);

        assert!(asked.get() > 0, "{} kept the old rows", style.key);
    }
}

fn every_place_opens(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    let opened = Rc::new(Cell::new(None));
    let pressed = Rc::new(Cell::new(0));

    ui.on_navigate({
        let opened = opened.clone();
        move |key| opened.set(Some(key))
    });
    ui.on_minimize({
        let pressed = pressed.clone();
        move || pressed.set(pressed.get() + 1)
    });
    ui.on_close_window({
        let pressed = pressed.clone();
        move || pressed.set(pressed.get() + 1)
    });
    ui.set_page(PageKind::Home);
    ui.global::<ShellLayout>().set_reduced_motion(true);

    for style in STYLES {
        let mut profile = ProfileSettings::default();

        profile.appearance.style = style.key.into();
        profile.interface.accessibility.motion = MotionPreference::Reduce;
        crate::appearance::apply(&ui, &profile, &[]);
        pump.run_for(Duration::from_millis(100));

        let model = ui.global::<Navigation>();

        if model.get_own_menu() {
            continue;
        }

        let fit = usize::try_from(model.get_fit()).unwrap();
        let links = model
            .get_places()
            .iter()
            .take(fit)
            .chain(model.get_tools().iter())
            .collect::<Vec<_>>();

        assert!(fit >= 3, "{} shows only {fit} places", style.key);

        for link in links {
            let areas = all_labelled(&ui, &link.label);

            assert!(
                areas
                    .iter()
                    .all(|area| area.min_x() >= 0.0 && area.max_x() <= width as f32),
                "{}: {} leaves the window",
                style.key,
                link.label
            );

            opened.set(None);
            for area in areas {
                click(&pump, &ui, middle(area));
            }

            assert_eq!(
                opened.get(),
                Some(link.key),
                "{}: {}",
                style.key,
                link.label
            );
        }

        for button in ["Minimize", "Close"] {
            pressed.set(0);
            click(&pump, &ui, middle(labelled(&ui, button)));

            assert_eq!(pressed.get(), 1, "{}: {button}", style.key);
        }
    }
}

#[test]
fn every_style_opens_every_place_in_a_small_window() {
    every_place_opens(1024, 640);
}

#[test]
fn every_style_opens_every_place_in_a_regular_window() {
    every_place_opens(1440, 900);
}
