use std::collections::BTreeSet;

use slint::platform::PointerEventButton;

use super::*;
use crate::{NavState, NavigationEdge, NavigationLook};

#[test]
fn navigation_styles_have_distinct_chrome_and_still_navigate_on_every_edge() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Home);
    ui.set_rail_current(0);

    let layout = ui.global::<ShellLayout>();

    layout.set_reduced_motion(true);

    let calls = Rc::new(RefCell::new(Vec::new()));

    ui.on_navigate({
        let calls = calls.clone();
        move |key| calls.borrow_mut().push(key)
    });

    let looks = [
        (NavigationLook::Classic, "classic"),
        (NavigationLook::Floating, "floating"),
    ];
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);

    for (edge, label) in [
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Top, "top"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);

        let mut fingerprints = BTreeSet::new();
        for (look, name) in looks {
            layout.set_navigation_look(look);
            ui.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(500.0, 330.0),
            });
            pump.run_for(Duration::from_millis(32));

            let width = size.width as usize;
            let height = size.height as usize;
            let mut checksum = 0u64;

            for (index, px) in pump.pixels.borrow().iter().enumerate() {
                let x = index % width;
                let y = index / width;

                let in_rail = match edge {
                    NavigationEdge::Left => x < 80,
                    NavigationEdge::Right => x >= width - 80,
                    NavigationEdge::Top => y < 60,
                    NavigationEdge::Bottom => y >= height - 60,
                };
                if in_rail {
                    checksum = checksum
                        .wrapping_mul(1_099_511_628_211)
                        .wrapping_add((px.r as u64) << 16 | (px.g as u64) << 8 | px.b as u64);
                }
            }

            assert!(
                fingerprints.insert(checksum),
                "{label}/{name} is not distinct"
            );

            if let Some(output) = &output {
                save(
                    &output.join(format!("navigation-{label}-{name}.png")),
                    &pump,
                    size,
                )
                .unwrap();
            }

            let position = match edge {
                NavigationEdge::Left => LogicalPosition::new(40.0, 88.0),
                NavigationEdge::Right => LogicalPosition::new(984.0, 88.0),
                NavigationEdge::Top => {
                    LogicalPosition::new(ui.global::<NavState>().get_bar_start() + 67.0, 43.0)
                }
                NavigationEdge::Bottom => {
                    LogicalPosition::new(ui.global::<NavState>().get_bar_start() + 67.0, 609.0)
                }
            };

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
                pump.step();
            }

            assert_eq!(
                calls.borrow_mut().pop(),
                Some(0),
                "{label}/{name} home button"
            );
        }
    }

    ui.set_page(PageKind::Settings);

    let mut profile = akaru_app::ProfileSettings::default();

    profile.appearance.navigation_style = akaru_app::settings::NavigationStyle::Floating;
    crate::appearance::apply(&ui, &profile, &[]);
    crate::appearance::choices(&ui, &profile, &[]);

    let data = ui.global::<SettingsData>();

    data.set_panel(SettingsPanel::Appearance);
    data.set_heading("Appearance".into());
    data.set_description("Personalize Akaru.".into());
    pump.run_for(Duration::from_millis(100));
    if let Some(output) = &output {
        save(
            &output.join("navigation-appearance-narrow.png"),
            &pump,
            size,
        )
        .unwrap();
    }
}

#[test]
fn appearance_navigation_choice_updates_live_and_saves_the_profile() {
    use akaru_app::settings::NavigationStyle;

    const CHILD: &str = "AKARU_NAVIGATION_STYLE_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::review_shots::nav_look_tests::appearance_navigation_choice_updates_live_and_saves_the_profile",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        return;
    }

    let options = Options::parse(["--offline"].into_iter().map(str::to_owned)).unwrap();
    let (pump, ui) = setup(&options).unwrap();

    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();

    session
        .router
        .open(Page::Settings(akaru_app::SettingsTab::Appearance));
    pump.run_for(Duration::from_millis(200));

    let data = ui.global::<SettingsData>();
    let layout = ui.global::<ShellLayout>();

    let nav = ui.global::<NavState>();
    let press = |name| {
        ui.invoke_key(
            crate::keys::named(name).unwrap().into(),
            false,
            false,
            false,
            false,
            false,
        )
    };
    let settings = session.router.current();

    ui.invoke_navigate(ui.global::<Ids>().get_more());

    assert!(nav.get_more_open());
    assert_eq!(nav.get_more_focus(), crate::navigation::RAIL_STATS);
    assert!(press("down"));
    assert_eq!(nav.get_more_focus(), crate::navigation::RAIL_EXTENSIONS);
    assert!(press("escape"));
    assert!(!nav.get_more_open());
    assert_eq!(session.router.current(), settings);

    let ids = ui.global::<Ids>();
    let state = ui.global::<FocusState>();

    let on_bar = |key| {
        state.get_visible()
            && state.get_section() == ids.get_rail()
            && state.get_row() == ids.get_rail_row()
            && state.get_item() == key
    };

    assert!(on_bar(ids.get_more()));

    ui.invoke_navigate(ids.get_more());

    assert!(session.router.back());
    assert!(!nav.get_more_open());
    assert_eq!(session.router.current(), settings);
    assert!(on_bar(ids.get_more()));

    state.set_visible(false);
    nav.set_more_open(true);
    pump.step();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });

    assert!(!nav.get_more_open());
    assert!(on_bar(ids.get_more()));

    let tip = ui.global::<crate::Tip>();

    tip.set_open(true);

    assert!(ui.get_tip_shown());

    ui.global::<ProfilesData>().set_menu_open(true);

    assert!(!ui.get_tip_shown());
    assert!(press("escape"));
    assert!(!ui.global::<ProfilesData>().get_menu_open());
    assert!(on_bar(ids.get_avatar()));

    let profiles = ui.global::<ProfilesData>();
    let type_key = |key: slint::platform::Key| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        pump.step();
    };

    state.set_visible(false);
    profiles.set_menu_open(true);
    pump.step();
    type_key(slint::platform::Key::Escape);

    assert!(!profiles.get_menu_open());
    assert!(on_bar(ids.get_avatar()));

    profiles.set_menu_open(true);
    pump.step();
    type_key(slint::platform::Key::Return);

    assert!(!profiles.get_menu_open());
    assert!(profiles.get_editor_open());

    profiles.set_editor_open(false);
    pump.run_for(Duration::from_millis(400));

    assert_eq!(layout.get_navigation_look(), NavigationLook::Classic);
    assert_eq!(data.get_navigation_styles().row_count(), 2);

    let row = || {
        data.get_rows()
            .iter()
            .find(|row| row.id == "appearance.navigation-style")
    };

    assert!(layout.get_match_style());
    assert!(row().is_none());

    data.invoke_select_edge(NavigationEdge::Left);
    pump.run_for(Duration::from_millis(400));

    let shown = row().unwrap();

    assert!(!layout.get_match_style());
    assert_eq!(shown.value, "Classic");
    assert_eq!(shown.options.row_count(), 2);

    data.invoke_change("appearance.navigation-style".into(), "Floating".into());

    assert_eq!(layout.get_navigation_look(), NavigationLook::Floating);

    pump.run_for(Duration::from_millis(600));

    assert_eq!(
        session.app.settings().unwrap().appearance.navigation_style,
        NavigationStyle::Floating
    );

    data.invoke_select_edge(NavigationEdge::Bottom);
    pump.run_for(Duration::from_millis(400));

    assert!(row().is_none());
    assert!(!layout.get_match_style());
    assert_eq!(layout.get_navigation_look(), NavigationLook::Floating);
    assert_eq!(layout.get_edge(), NavigationEdge::Bottom);
    assert_eq!(layout.get_navigation_transparency(), 40.0);

    data.invoke_change("appearance.navigation-transparency".into(), "65".into());

    assert_eq!(layout.get_navigation_transparency(), 65.0);

    pump.run_for(Duration::from_millis(500));

    assert_eq!(
        session
            .app
            .settings()
            .unwrap()
            .appearance
            .navigation_transparency,
        65
    );
    assert_eq!(layout.get_navigation_blur_radius(), 28.0);

    data.invoke_change("appearance.navigation-transparency".into(), "0".into());

    assert_eq!(layout.get_navigation_blur_radius(), 0.0);

    data.invoke_change("navigation.labels".into(), "Always".into());

    assert_eq!(
        layout.get_navigation_labels(),
        crate::NavigationLabels::Always
    );

    pump.run_for(Duration::from_millis(650));

    let saved = session.app.settings().unwrap();

    assert_eq!(saved.interface.navigation.label_choice(), "Always");
    assert_eq!(saved.appearance.navigation_transparency, 0);

    data.invoke_change("appearance.navigation-transparency".into(), "65".into());
    data.invoke_change("appearance.navigation-style".into(), "Classic".into());

    assert_eq!(layout.get_navigation_look(), NavigationLook::Classic);
    assert_eq!(layout.get_navigation_transparency(), 65.0);

    state.set_visible(false);
    session.router.open(Page::Libraries);
    pump.run_for(Duration::from_millis(200));

    assert!(press("down"));
    assert_eq!(state.get_section(), ids.get_libraries());
    assert!(press("up"));
    assert_eq!(state.get_row(), ids.get_libraries_inbox_row());
    assert!(press("enter"));

    pump.run_for(Duration::from_millis(200));

    assert!(matches!(session.router.current(), Page::MatchInbox(_)));

    session
        .router
        .open(Page::Settings(akaru_app::SettingsTab::Appearance));
    pump.run_for(Duration::from_millis(200));

    if let Some(output) = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from) {
        save(
            &output.join("navigation-appearance.png"),
            &pump,
            PhysicalSize::new(options.width, options.height),
        )
        .unwrap();
    }
}

#[test]
fn a_badge_never_crosses_the_label_while_the_side_bar_widens() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Settings);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Left);
    ui.global::<crate::ExtensionsData>().set_update_count(3);

    let move_to = |x: f32, y: f32| {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    };
    let red_columns = || {
        pump.pixels
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, px)| px.r > 60 && px.r / 2 > px.g.max(px.b))
            .map(|(index, _)| index % size.width as usize)
            .filter(|x| *x < 212)
            .collect::<BTreeSet<_>>()
    };

    move_to(600.0, 330.0);
    for _ in 0..40 {
        pump.step();
    }

    let narrow = red_columns();

    move_to(36.0, 200.0);

    let mut crossed = BTreeSet::new();

    for _ in 0..60 {
        pump.step();
        crossed.extend(red_columns().into_iter().filter(|x| (68..160).contains(x)));
    }

    let wide = red_columns();

    assert!(narrow.iter().any(|x| *x < 68), "{narrow:?}");
    assert!(wide.iter().any(|x| *x >= 160), "{wide:?}");
    assert!(crossed.is_empty(), "{crossed:?}");
}

#[test]
fn navigation_transparency_reveals_art_without_reframing_the_page() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Library);
    ui.set_rail_current(0);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(500.0, 360.0),
    });

    let library = ui.global::<LibraryData>();
    let layout = ui.global::<ShellLayout>();

    layout.set_reduced_motion(true);

    let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 520);

    for (index, px) in art.make_mut_slice().iter_mut().enumerate() {
        let x = index % 1200;

        *px = Rgba8Pixel {
            r: 170 + (x * 80 / 1200) as u8,
            g: 38,
            b: 12,
            a: 255,
        };
    }
    library.set_banner(Image::from_rgba8(art));

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * size.width as usize + x];
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);
    for (edge, label, inside_rail, control) in [
        (NavigationEdge::Left, "left", (18, 226), (40.0, 88.0)),
        (NavigationEdge::Right, "right", (1012, 226), (984.0, 88.0)),
        (NavigationEdge::Top, "top", (700, 24), (265.0, 43.0)),
    ] {
        layout.set_edge(edge);

        let calls = Rc::new(RefCell::new(Vec::new()));

        ui.on_navigate({
            let calls = calls.clone();
            move |key| calls.borrow_mut().push(key)
        });
        for (look, name) in [
            (NavigationLook::Classic, "classic"),
            (NavigationLook::Floating, "floating"),
        ] {
            layout.set_navigation_look(look);
            layout.set_navigation_transparency(0.0);

            ui.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(500.0, 360.0),
            });
            pump.run_for(Duration::from_millis(32));

            let before = px(inside_rail.0, inside_rail.1);
            let page = [px(400, 220), px(560, 220), px(750, 220)];
            let insets = (layout.get_left(), layout.get_right(), layout.get_top());

            layout.set_navigation_transparency(50.0);
            pump.run_for(Duration::from_millis(32));

            let halfway = px(inside_rail.0, inside_rail.1);

            layout.set_navigation_transparency(100.0);
            pump.run_for(Duration::from_millis(32));

            let revealed = px(inside_rail.0, inside_rail.1);

            assert!(
                halfway.r > before.r + 2 && revealed.r > halfway.r + 2,
                "{label}/{name} transparency must change through all three points: {before:?} → {halfway:?} → {revealed:?}"
            );
            assert!(
                before.r.saturating_sub(before.g) < 10,
                "{label}: 0% should be solid"
            );
            assert!(
                revealed.r.saturating_sub(revealed.g) > before.r.saturating_sub(before.g) + 7,
                "{label}/{name} should reveal real artwork beneath the rail: {before:?} → {revealed:?}"
            );
            assert_eq!(
                page,
                [px(400, 220), px(560, 220), px(750, 220)],
                "{label}/{name} moved or recolored the artwork within the page"
            );
            assert_eq!(
                insets,
                (layout.get_left(), layout.get_right(), layout.get_top())
            );

            if let Some(output) = &output {
                save(
                    &output.join(format!("navigation-transparency-{label}-{name}.png")),
                    &pump,
                    size,
                )
                .unwrap();
            }

            let position = LogicalPosition::new(control.0, control.1);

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
                pump.step();
            }

            assert_eq!(
                calls.borrow_mut().pop(),
                Some(0),
                "{label}/{name}: transparent rail should retain pointer navigation"
            );

            layout.set_navigation_transparency(0.0);
            pump.run_for(Duration::from_millis(32));

            let solid = px(inside_rail.0, inside_rail.1);

            assert!(
                solid.r.saturating_sub(solid.g) < 10,
                "{label}/{name} must obey Solid background"
            );
            assert_eq!(
                layout.get_navigation_transparency(),
                0.0,
                "Zero transparency is a solid bar"
            );
        }
    }
}

#[test]
fn horizontal_floating_dock_has_clear_caps_and_preserves_end_controls() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Home);
    ui.set_rail_current(0);

    let layout = ui.global::<ShellLayout>();

    layout.set_reduced_motion(true);
    layout.set_navigation_look(NavigationLook::Floating);

    let theme = ui.global::<crate::Theme>();

    theme.set_background(slint::Color::from_rgb_u8(12, 14, 18));
    theme.set_paper(slint::Color::from_rgb_u8(110, 30, 30));
    theme.set_paper_lighter(slint::Color::from_rgb_u8(175, 45, 50));
    layout.set_navigation_transparency(0.0);

    let navigation = Rc::new(RefCell::new(Vec::new()));

    ui.on_navigate({
        let navigation = navigation.clone();
        move |key| navigation.borrow_mut().push(key)
    });

    let closes = Rc::new(std::cell::Cell::new(0));

    ui.on_close_window({
        let closes = closes.clone();
        move || closes.set(closes.get() + 1)
    });

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * size.width as usize + x];
    let mouse = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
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
            pump.step();
        }
    };
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);

    for (edge, label, window_controls_y) in [
        (NavigationEdge::Top, "top", 30.0),
        (NavigationEdge::Bottom, "bottom", 24.0),
    ] {
        layout.set_edge(edge);

        let profiles = ui.global::<crate::ProfilesData>();

        profiles.set_menu_open(false);
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(500.0, 360.0),
        });
        pump.run_for(Duration::from_millis(32));

        let nav = ui.global::<NavState>();
        let y = nav.get_bar_top() as usize;
        let start = nav.get_bar_start() as usize;
        let end = nav.get_bar_end() as usize;

        assert_eq!(nav.get_bar_bottom() as usize, y + 50);
        assert!(start >= 12 && end <= 1012);

        for x in [0, 1023] {
            assert!(
                px(x, y + 29).r < 30,
                "{label}: no solid strip may span the outer gutters"
            );
        }
        for x in [start + 6, end - 6] {
            assert!(
                px(x, y + 2).r < 65,
                "{label}: the rounded cap must clear the upper corners"
            );
            assert!(
                px(x, y + 30).r > 140,
                "{label}: the tray must reach both end caps"
            );
            assert!(
                px(x, y + 47).r < 65,
                "{label}: the rounded cap must clear the lower corners"
            );
        }

        if let Some(output) = &output {
            save(
                &output.join(format!("floating-dock-caps-{label}.png")),
                &pump,
                size,
            )
            .unwrap();
        }

        mouse(start as f32 + 67.0, y as f32 + 25.0);

        assert_eq!(navigation.borrow_mut().pop(), Some(0), "{label}: Home");

        mouse(end as f32 - 29.0, y as f32 + 25.0);

        assert!(profiles.get_menu_open(), "{label}: profile");

        profiles.set_menu_open(false);

        let before = closes.get();

        mouse(985.0, window_controls_y);

        assert_eq!(closes.get(), before + 1, "{label}: window close");
    }

    if let Some(output) = &output {
        let mut profile = akaru_app::ProfileSettings::default();

        profile.appearance.navigation_style = akaru_app::settings::NavigationStyle::Floating;
        profile.appearance.navigation_transparency = 65;
        crate::appearance::apply(&ui, &profile, &[]);

        let mut artwork = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 520);

        for (index, px) in artwork.make_mut_slice().iter_mut().enumerate() {
            let x = index % 1200;
            let y = index / 1200;

            *px = Rgba8Pixel {
                r: 30 + (x * 70 / 1200) as u8,
                g: 45 + (y * 100 / 520) as u8,
                b: 125 + (x * 100 / 1200) as u8,
                a: 255,
            };
        }
        ui.global::<HomeData>()
            .set_banner(Image::from_rgba8(artwork));
        layout.set_reduced_motion(true);
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(500.0, 360.0),
        });
        for (edge, name) in [
            (NavigationEdge::Top, "top"),
            (NavigationEdge::Bottom, "bottom"),
        ] {
            layout.set_edge(edge);
            pump.run_for(Duration::from_millis(100));
            save(
                &output.join(format!("floating-dock-{name}.png")),
                &pump,
                size,
            )
            .unwrap();
        }
    }
}

#[test]
fn scrolling_episode_content_really_paints_behind_the_bottom_navigation() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.set_page(PageKind::Home);

    let layout = ui.global::<ShellLayout>();

    layout.set_edge(NavigationEdge::Bottom);
    layout.set_reduced_motion(true);

    let home = ui.global::<HomeData>();

    home.set_backdrop_enabled(false);

    let mut red = SharedPixelBuffer::<Rgba8Pixel>::new(120, 60);

    red.make_mut_slice().fill(Rgba8Pixel {
        r: 238,
        g: 8,
        b: 15,
        a: 255,
    });

    let thumb = Image::from_rgba8(red);
    let shelves: Vec<_> = (0..10)
        .map(|row| HomeRail {
            row,
            kind: 1,
            title: format!("Shelf {row}").into(),
            episodes: ModelRc::new(VecModel::from(
                (0..4)
                    .map(|card| Episode {
                        id: row * 4 + card,
                        series: format!("Episode {card}").into(),
                        thumbnail: thumb.clone(),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            )),
            ..Default::default()
        })
        .collect();

    home.set_rails(ModelRc::new(VecModel::from(shelves)));
    pump.run_for(Duration::from_millis(70));

    let card = find::labelled(&ui, "Episode 1");
    let columns = card.origin.x as usize..card.max_x() as usize;
    let is_red = |x: usize, y: usize| {
        let px = pump.pixels.borrow()[y * size.width as usize + x];

        px.r > 135 && px.r > px.g.saturating_add(100)
    };

    let remaining_red = |bottom: usize| {
        columns
            .clone()
            .map(|x| (586..bottom).filter(|&y| is_red(x, y)).count())
            .max()
            .unwrap_or_default()
    };
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);
    for (look, name) in [
        (NavigationLook::Classic, "classic"),
        (NavigationLook::Floating, "floating"),
    ] {
        layout.set_navigation_look(look);

        layout.set_navigation_transparency(100.0);

        assert_eq!(layout.get_bottom_overlay(), 60.0);

        let mut matched = None;

        for i in 1..16 {
            home.set_scroll(-(i as f32 * 32.0));
            pump.run_for(Duration::from_millis(24));
            if remaining_red(631) >= 20 {
                matched = Some(home.get_scroll());
                break;
            }
        }

        let scroll =
            matched.expect("the page scrolls thumbnails into the tray, not just its gutter");

        if let Some(output) = &output {
            save(
                &output.join(format!("live-content-behind-bottom-{name}.png")),
                &pump,
                size,
            )
            .unwrap();
        }

        assert_eq!(layout.get_navigation_blur_radius(), 28.0);
        assert_eq!(layout.get_navigation_transparency(), 100.0);

        layout.set_navigation_transparency(0.0);
        pump.run_for(Duration::from_millis(32));

        assert_eq!(layout.get_navigation_blur_radius(), 0.0);
        assert_eq!(layout.get_navigation_blend(), 0.0);
        assert_eq!(home.get_scroll(), scroll);

        assert!(
            !columns.clone().any(|x| is_red(x, 610)),
            "{name}: a solid navigation surface obscures the thumbnails"
        );

        layout.set_navigation_transparency(0.0);

        assert_eq!(layout.get_navigation_blur_radius(), 0.0);
    }
}

#[test]
fn keyboard_follows_visible_links_and_leaves_through_the_content_edge() {
    use akaru_focus::{Flow, Row, Target};

    use crate::{
        focus::{self, Exit, PageFocus, Step},
        keys::{Pressed, named},
    };

    let (pump, ui, _context) = review_window(1024, 640);
    let ids = ui.global::<Ids>();
    let home = focus::section(ids.get_home());
    let rail = focus::section(ids.get_rail());

    let mut graph = PageFocus::with_chrome(&ui, home, Exit::ToRail);

    graph.set_rows([Row::new(
        focus::row(ids.get_home_continue_row()),
        Flow::Horizontal,
        focus::indexed(1),
    )]);
    ui.global::<FocusState>().set_visible(true);

    let key = |name| Pressed::plain(named(name).unwrap());
    for (edge, enter, advance, leave) in [
        (NavigationEdge::Top, "up", "right", "down"),
        (NavigationEdge::Left, "left", "down", "right"),
        (NavigationEdge::Right, "right", "down", "left"),
        (NavigationEdge::Bottom, "down", "right", "up"),
    ] {
        ui.global::<ShellLayout>().set_edge(edge);
        pump.step();
        graph.refresh_chrome(&ui);
        graph.focus_on(Target::section(home)).unwrap();

        assert_eq!(graph.handle(&ui, &key(enter)), Step::Handled);
        assert_eq!(graph.focus().unwrap().section, rail);

        graph
            .focus_on(Target::item(
                rail,
                focus::row(ids.get_rail_row()),
                focus::key(0),
            ))
            .unwrap();
        for expected in [
            1,
            6,
            4,
            9,
            10,
            3,
            5,
            ids.get_more(),
            7,
            21,
            36,
            22,
            ids.get_avatar(),
        ] {
            assert_eq!(graph.handle(&ui, &key(advance)), Step::Handled);
            assert_eq!(focus::item_value(graph.focus().unwrap()), expected);
        }

        assert_eq!(graph.handle(&ui, &key(leave)), Step::Handled);
        assert_eq!(graph.focus().unwrap().section, home);
    }
}

#[test]
fn narrow_navigation_clears_custom_and_native_window_controls() {
    let (pump, ui, _context) = review_window(1024, 640);
    let layout = ui.global::<ShellLayout>();
    let bar = ui.global::<NavState>();

    for (buttons, leading) in [(true, 0.0), (false, 78.0), (false, 0.0)] {
        ui.set_window_buttons(buttons);
        layout.set_titlebar_leading(leading);
        pump.run_for(Duration::from_millis(32));

        assert!(bar.get_bar_start() >= leading + 8.0);
        assert!(bar.get_bar_end() <= if buttons { 890.0 } else { 1012.0 });
        assert_eq!(bar.get_labelled(), !buttons && leading == 0.0);
    }
    layout.set_navigation_labels(crate::NavigationLabels::IconsOnly);
    pump.run_for(Duration::from_millis(32));

    assert!(!bar.get_labelled());

    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(bar.get_bar_start() + 67.0, 43.0),
    });
    pump.step();

    assert!(ui.global::<crate::Tip>().get_open());
    assert_eq!(ui.global::<crate::Tip>().get_text(), "Home");
}

fn check_window_button_line(width: u32, height: u32) {
    const CLOSE_FROM_EDGE: usize = 27;
    const GLYPH_REACH: usize = 7;
    const BUTTON_WIDTH: usize = 38;

    let (pump, ui, _context) = review_window(width, height);
    let bar = ui.global::<NavState>();
    let minimized = Rc::new(std::cell::Cell::new(0));

    ui.set_page(PageKind::Home);
    ui.global::<HomeData>().set_backdrop_enabled(false);
    ui.on_minimize({
        let minimized = minimized.clone();
        move || minimized.set(minimized.get() + 1)
    });

    for maximized in [false, true] {
        ui.set_is_maximized(maximized);
        settle(&pump);

        let middle = (bar.get_bar_top() + bar.get_bar_bottom()) / 2.0;
        let pixels = pump.pixels.borrow();
        let glyph_middle = |from_edge: usize| {
            let center = width as usize - from_edge;
            let lit: Vec<_> = (0..84)
                .filter(|y| {
                    (center - GLYPH_REACH..center + GLYPH_REACH)
                        .any(|x| pixels[y * width as usize + x].r > 90)
                })
                .collect();
            let (Some(first), Some(last)) = (lit.first(), lit.last()) else {
                panic!("no glyph {from_edge} px from the edge, width {width}");
            };

            (first + last + 1) as f32 / 2.0
        };

        for button in 0..3 {
            let found = glyph_middle(CLOSE_FROM_EDGE + button * BUTTON_WIDTH);

            assert!(
                (found - middle).abs() <= 0.5,
                "button {button} is at {found}, the bar at {middle}, width {width}"
            );
        }
    }

    let position = LogicalPosition::new(
        (width as usize - CLOSE_FROM_EDGE - 2 * BUTTON_WIDTH) as f32,
        (bar.get_bar_top() + bar.get_bar_bottom()) / 2.0 + 15.0,
    );
    let button = PointerEventButton::Left;

    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });

    assert_eq!(minimized.get(), 1);
}

#[test]
fn window_buttons_share_the_middle_line_of_the_compact_top_bar() {
    check_window_button_line(1024, 640);
}

#[test]
fn window_buttons_share_the_middle_line_of_the_medium_top_bar() {
    check_window_button_line(1200, 760);
}

#[test]
fn window_buttons_share_the_middle_line_of_the_regular_top_bar() {
    check_window_button_line(1440, 900);
}

#[test]
fn window_buttons_share_the_middle_line_of_the_wide_top_bar() {
    check_window_button_line(1920, 1080);
}

#[test]
fn window_buttons_stand_on_a_plate_only_over_a_picture() {
    const INSIDE_THE_PLATE: usize = 118;
    const BESIDE_THE_PLATE: usize = 130;
    const CLEARLY_DARKER: u8 = 30;

    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    let layout = ui.global::<ShellLayout>();
    let mut bright = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 520);

    bright.make_mut_slice().fill(Rgba8Pixel {
        r: 250,
        g: 250,
        b: 250,
        a: 255,
    });
    layout.set_reduced_motion(true);
    ui.global::<LibraryData>()
        .set_banner(Image::from_rgba8(bright));

    for edge in [NavigationEdge::Top, NavigationEdge::Left] {
        layout.set_edge(edge);

        let corner = |page| {
            ui.set_page(page);
            settle(&pump);

            let line = layout.get_buttons_middle() as usize * size.width as usize;
            let pixels = pump.pixels.borrow();

            let light = |from_edge: usize| pixels[line + size.width as usize - from_edge].r;

            (light(INSIDE_THE_PLATE), light(BESIDE_THE_PLATE))
        };

        let (plate, picture) = corner(PageKind::Library);
        let (empty, page) = corner(PageKind::Downloads);

        assert!(
            plate + CLEARLY_DARKER < picture,
            "{edge:?}: the plate is {plate}, the picture {picture}"
        );
        assert_eq!(empty, page, "{edge:?}: a plate stands on a plain page");
    }
}

#[test]
fn window_buttons_stand_on_a_plate_over_the_home_of_a_style_with_a_full_picture() {
    let size = PhysicalSize::new(1440, 900);
    let (pump, ui, _context) = review_window(size.width, size.height);

    let layout = ui.global::<ShellLayout>();
    let home = ui.global::<HomeData>();
    let mut bright = SharedPixelBuffer::<Rgba8Pixel>::new(1600, 900);

    bright.make_mut_slice().fill(Rgba8Pixel {
        r: 250,
        g: 250,
        b: 250,
        a: 255,
    });

    let mut settings = akaru_app::settings::ProfileSettings::default();

    settings.appearance.style = "stage".into();
    settings.interface.accessibility.motion = akaru_app::settings::MotionPreference::Reduce;
    crate::appearance::apply(&ui, &settings, &[]);
    home.set_backdrop_enabled(true);
    home.set_banner(Image::from_rgba8(bright));
    ui.set_page(PageKind::Home);
    settle(&pump);

    let line = layout.get_buttons_middle() as usize * size.width as usize;
    let pixels = pump.pixels.borrow();

    let light = |from_edge: usize| pixels[line + size.width as usize - from_edge].r;
    let (plate, picture) = (light(118), light(130));

    assert!(
        plate + 30 < picture,
        "the plate is {plate}, the picture {picture}"
    );
}

#[test]
fn the_logo_of_a_right_side_bar_gives_way_to_the_window_buttons() {
    const BAR_BESIDE_THE_LOGO: usize = 58;

    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    let layout = ui.global::<ShellLayout>();

    layout.set_reduced_motion(true);
    layout.set_edge(NavigationEdge::Right);
    ui.set_page(PageKind::Downloads);

    let logo_shows = |window_buttons| {
        layout.set_window_buttons(window_buttons);
        settle(&pump);

        let pixels = pump.pixels.borrow();
        let light =
            |row: usize, from_edge: usize| pixels[(row + 1) * size.width as usize - from_edge].r;

        let mut below_the_buttons = 44..53;
        let differs = |row: usize, column: usize| {
            light(row, column).abs_diff(light(row, BAR_BESIDE_THE_LOGO)) > 2
        };

        below_the_buttons.any(|row| (19..54).any(|column| differs(row, column)))
    };

    assert!(!logo_shows(true));
    assert!(logo_shows(false));
}

fn moving_window() -> (Pump, AppWindow, SlintContext) {
    let (pump, ui, context) = review_window(1024, 640);

    ui.global::<crate::Motion>().set_live(true);
    ui.set_page(PageKind::Home);
    settle(&pump);

    (pump, ui, context)
}

fn settle(pump: &Pump) {
    for _ in 0..120 {
        pump.step();
    }
}

fn presence_after(pump: &Pump, ui: &AppWindow, change: impl FnOnce()) -> Vec<f32> {
    change();

    (0..120)
        .map(|_| {
            pump.step();
            ui.get_page_presence()
        })
        .collect()
}

#[test]
fn a_page_leaves_quickly_enters_calmly_and_keeps_its_scroll_on_back() {
    let (pump, ui, _context) = moving_window();
    let home = ui.global::<HomeData>();

    home.set_scroll(-140.0);
    settle(&pump);

    let kept = home.get_scroll();
    let opened = presence_after(&pump, &ui, || ui.set_page(PageKind::Schedule));

    let hidden = opened.iter().position(|presence| *presence < 0.05).unwrap();
    let entered = opened
        .iter()
        .rposition(|presence| *presence < 0.99)
        .unwrap();

    assert!(opened[..hidden].is_sorted_by(|before, after| before >= after));
    assert!(opened[hidden + 1..].is_sorted());
    assert!(hidden < entered - hidden);
    assert_eq!(opened.last(), Some(&1.0));

    let returned = presence_after(&pump, &ui, || ui.set_page(PageKind::Home));

    assert!(returned.iter().any(|presence| *presence < 0.05));
    assert_eq!(home.get_scroll(), kept);
}

#[test]
fn another_title_enters_again_without_waiting_for_an_exit() {
    let (pump, ui, _context) = moving_window();

    ui.set_page(PageKind::Title);
    settle(&pump);

    let entered = presence_after(&pump, &ui, || ui.set_page_visit(1));

    assert!(entered[0] < 0.2, "{entered:?}");
    assert!(entered.is_sorted(), "{entered:?}");
    assert_eq!(entered.last(), Some(&1.0));
}

#[test]
fn the_player_settings_panels_and_reduced_motion_have_no_page_transition() {
    let (pump, ui, _context) = moving_window();

    for page in [PageKind::Player, PageKind::Home] {
        let presence = presence_after(&pump, &ui, || ui.set_page(page));

        assert!(presence.iter().all(|value| *value == 1.0));
    }

    ui.set_page(PageKind::Settings);
    settle(&pump);

    let presence = presence_after(&pump, &ui, || ui.set_page(PageKind::SettingsServerSignIn));

    assert!(presence.iter().all(|value| *value == 1.0));

    ui.global::<ShellLayout>().set_reduced_motion(true);
    settle(&pump);

    let presence = presence_after(&pump, &ui, || ui.set_page(PageKind::Home));

    assert!(presence.iter().all(|value| *value == 1.0));
}

#[test]
fn reduced_motion_updates_both_shell_and_wheel_scrolling() {
    let (_pump, ui, _) = review_window(1024, 640);
    let context = i_slint_core::window::WindowInner::from_pub(ui.window()).context();
    let mut profile = akaru_app::ProfileSettings::default();

    for reduced in [true, false] {
        profile.interface.accessibility.motion = if reduced {
            akaru_app::settings::MotionPreference::Reduce
        } else {
            akaru_app::settings::MotionPreference::System
        };
        crate::appearance::apply(&ui, &profile, &[]);

        assert_eq!(ui.global::<ShellLayout>().get_reduced_motion(), reduced);
        assert_eq!(
            context.motion_preference() == i_slint_core::MotionPreference::Reduced,
            reduced
        );
        assert!(!ui.global::<crate::Motion>().get_live());
    }
}

#[test]
fn discover_scroll_coalesces_focus_work_and_uses_the_final_offset() {
    use crate::catalog::{Catalog, Shelf, ShelfKind, Title};

    let (_pump, ui, _context) = review_window(1024, 640);

    ui.set_page(PageKind::Discover);
    ui.set_tab(0);

    let shell = crate::shell::Shell::new(&ui);

    shell.set_active(true);

    let titles = |base: i32| {
        (0..24)
            .map(|n| Title {
                id: base + n,
                title: format!("Title {n}"),
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };

    shell.install_catalog(Catalog {
        trending: titles(100),
        shelves: [
            ShelfKind::CurrentSeason,
            ShelfKind::PastSeason,
            ShelfKind::Movies,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, kind)| Shelf {
            kind,
            titles: titles(200 + i as i32 * 100),
        })
        .collect(),
        ..Default::default()
    });
    shell.resume();

    let focus = ui.global::<FocusState>();

    focus.set_visible(true);

    assert_eq!(focus.get_row(), ui.global::<Ids>().get_trending_row());

    let row = ui
        .global::<crate::DiscoverControls>()
        .get_anime_shelves()
        .row_data(0)
        .unwrap()
        .row_id;
    let before = shell.focus_graph_builds.get();

    for frame in 1..=120 {
        ui.invoke_scrolled(row, -420.0 * frame as f32 / 120.0);
    }

    assert_eq!(shell.focus_graph_builds.get(), before);

    let press = |name| shell.handle_key(&crate::keys::named(name).unwrap(), false);

    assert!(press("down"));
    assert_eq!(shell.focus_graph_builds.get(), before + 1);
    assert_eq!((focus.get_row(), focus.get_item()), (row, 202));

    ui.invoke_scrolled(row, -420.0);
    ui.invoke_scrolled(row, f32::NAN);

    assert!(press("right"));
    assert_eq!(focus.get_item(), 203);
    assert_eq!(shell.focus_graph_builds.get(), before + 1);
}

#[test]
fn a_page_glides_back_to_its_top_when_its_own_entry_is_pressed() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);

    let tile = |key| crate::LibraryTile {
        key,
        name: "Shelf".into(),
        ..Default::default()
    };
    let libraries = ui.global::<crate::LibrariesData>();
    let place = ui.global::<crate::PagePlace>();

    libraries.set_tiles(ModelRc::new((0..24).map(tile).collect::<VecModel<_>>()));
    ui.set_page(PageKind::Libraries);
    pump.run_for(Duration::from_millis(600));

    libraries.set_scroll(-500.0);
    pump.run_for(Duration::from_millis(32));

    assert!(!place.get_at_top());

    place.invoke_return_to_top();
    pump.run_for(Duration::from_millis(600));

    assert_eq!(libraries.get_scroll(), 0.0);
    assert!(place.get_at_top());
}
