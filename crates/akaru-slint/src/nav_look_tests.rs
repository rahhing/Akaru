use super::*;

use std::collections::BTreeSet;

use slint::platform::PointerEventButton;

use crate::{NavigationEdge, NavigationLook};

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
                    checksum = checksum.rotate_left(5)
                        ^ ((px.r as u64) << 16 | (px.g as u64) << 8 | px.b as u64);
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
                NavigationEdge::Top => LogicalPosition::new(88.0, 30.0),
                NavigationEdge::Bottom => LogicalPosition::new(88.0, 610.0),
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

    // Exercise the same preview gallery in the smallest normal desktop window.
    ui.set_page(PageKind::Settings);
    let mut profile = akaru_app::ProfileSettings::default();
    profile.appearance.navigation_style = akaru_app::settings::NavigationStyle::Floating;
    crate::appearance::apply(&ui, &profile, &[]);
    crate::appearance::choices(&ui, &profile, &[]);
    let data = ui.global::<SettingsData>();
    data.set_panel(SettingsPanel::Appearance);
    data.set_heading("Appearance".into());
    data.set_description("Personalize akaru.".into());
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
    assert_eq!(layout.get_navigation_look(), NavigationLook::Classic);
    assert_eq!(data.get_navigation_styles().row_count(), 2);
    let row = || {
        data.get_rows()
            .iter()
            .find(|row| row.id == "appearance.navigation-style")
            .unwrap()
    };
    assert_eq!(row().value, "Classic");
    assert_eq!(row().options.row_count(), 2);

    data.invoke_change("appearance.navigation-style".into(), "Floating Dock".into());
    assert_eq!(layout.get_navigation_look(), NavigationLook::Floating);
    pump.run_for(Duration::from_millis(600));
    assert_eq!(
        session.app.settings().unwrap().appearance.navigation_style,
        NavigationStyle::Floating
    );
    data.invoke_select_edge(NavigationEdge::Bottom);
    pump.run_for(Duration::from_millis(400));
    assert_eq!(layout.get_navigation_look(), NavigationLook::Floating);
    assert_eq!(layout.get_edge(), NavigationEdge::Bottom);
    assert_eq!(layout.get_navigation_transparency(), 100.0);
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
    data.invoke_change("appearance.navigation-blur".into(), "true".into());
    assert!(layout.get_navigation_blur());
    assert_eq!(layout.get_navigation_blur_radius(), 14.0);
    data.invoke_change("navigation.solid".into(), "true".into());
    assert_eq!(layout.get_navigation_blur_radius(), 0.0);
    assert!(layout.get_navigation_blur());
    data.invoke_change("navigation.solid".into(), "false".into());
    pump.run_for(Duration::from_millis(650));
    assert!(session.app.settings().unwrap().appearance.navigation_blur);
    data.invoke_change("appearance.navigation-style".into(), "Classic".into());
    assert_eq!(layout.get_navigation_look(), NavigationLook::Classic);
    assert_eq!(layout.get_navigation_transparency(), 65.0);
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
fn navigation_transparency_reveals_art_without_reframing_the_page() {
    let size = PhysicalSize::new(1024, 640);
    let (pump, ui, _context) = review_window(size.width, size.height);
    ui.set_page(PageKind::Home);
    ui.set_rail_current(0);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(500.0, 360.0),
    });
    let home = ui.global::<HomeData>();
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
    home.set_banner(Image::from_rgba8(art));

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * size.width as usize + x];
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);
    for (edge, label, inside_rail, control) in [
        (NavigationEdge::Left, "left", (18, 226), (40.0, 88.0)),
        (NavigationEdge::Right, "right", (1012, 226), (984.0, 88.0)),
        (NavigationEdge::Top, "top", (700, 16), (88.0, 30.0)),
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
            layout.set_opaque_navigation(false);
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
            if look == NavigationLook::Floating {
                assert!(
                    before.r > 15,
                    "{label}: artwork should already show through at 0%: {before:?}"
                );
            }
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

            layout.set_opaque_navigation(true);
            pump.run_for(Duration::from_millis(32));
            let solid = px(inside_rail.0, inside_rail.1);
            assert!(
                solid.r.saturating_sub(solid.g) < 10,
                "{label}/{name} must obey Solid background"
            );
            assert_eq!(
                layout.get_navigation_transparency(),
                100.0,
                "Solid pauses the preference rather than overwriting it"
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
    // Explicit colours distinguish gaps, the unwanted full-width slab, and the pill.
    let theme = ui.global::<crate::Theme>();
    theme.set_background(slint::Color::from_rgb_u8(12, 14, 18));
    theme.set_paper(slint::Color::from_rgb_u8(110, 30, 30));
    theme.set_paper_lighter(slint::Color::from_rgb_u8(175, 45, 50));
    layout.set_opaque_navigation(true);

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
    for (edge, label, y, window_controls_y) in [
        (NavigationEdge::Top, "top", 0usize, 100.0),
        (NavigationEdge::Bottom, "bottom", 580usize, 40.0),
    ] {
        layout.set_edge(edge);
        let profiles = ui.global::<crate::ProfilesData>();
        profiles.set_menu_open(false);
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(500.0, 360.0),
        });
        pump.run_for(Duration::from_millis(32));

        for x in [0, 1023] {
            assert!(
                px(x, y + 29).r < 30,
                "{label}: no solid strip may span the outer gutters"
            );
        }
        for x in [20, 1003] {
            assert!(
                px(x, y + 8).r < 65,
                "{label}: the rounded cap must clear the upper corners"
            );
            assert!(
                px(x, y + 30).r > 140,
                "{label}: the tray must reach both end caps"
            );
            assert!(
                px(x, y + 51).r < 65,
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

        mouse(101.0, y as f32 + 30.0);
        assert_eq!(navigation.borrow_mut().pop(), Some(0), "{label}: Home");
        mouse(980.0, y as f32 + 30.0);
        assert!(profiles.get_menu_open(), "{label}: profile");
        profiles.set_menu_open(false);
        let before = closes.get();
        mouse(985.0, window_controls_y);
        assert_eq!(closes.get(), before + 1, "{label}: window close");
    }

    // Render a separate review image with the actual shipping theme.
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

    let px = |x: usize, y: usize| pump.pixels.borrow()[y * size.width as usize + x];
    let remaining_red = |bottom: usize| {
        (586..bottom)
            .filter(|&y| {
                let px = px(360, y);
                px.r > 135 && px.r > px.g.saturating_add(100)
            })
            .count()
    };
    let output = std::env::var_os("AKARU_NAV_QA").map(PathBuf::from);
    for (look, name) in [
        (NavigationLook::Classic, "classic"),
        (NavigationLook::Floating, "floating"),
    ] {
        layout.set_navigation_look(look);
        layout.set_opaque_navigation(false);
        layout.set_navigation_transparency(100.0);
        layout.set_navigation_blur(false);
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

        layout.set_navigation_blur(true);
        assert_eq!(layout.get_navigation_blur_radius(), 14.0);
        assert_eq!(layout.get_navigation_transparency(), 100.0);
        layout.set_opaque_navigation(true);
        pump.run_for(Duration::from_millis(32));
        assert_eq!(layout.get_navigation_blur_radius(), 0.0);
        assert!(layout.get_navigation_blur());
        assert_eq!(home.get_scroll(), scroll);
        let solid = px(360, 610);
        assert!(
            solid.r < 80,
            "{name}: a solid navigation surface obscures the thumbnails"
        );

        layout.set_opaque_navigation(false);
        layout.set_navigation_transparency(0.0);
        assert_eq!(layout.get_navigation_blur_radius(), 0.0);
    }
}

#[test]
fn keyboard_focus_cannot_enter_a_hidden_top_menu() {
    use crate::focus::{self, Exit, PageFocus, Step};
    use akaru_focus::{Flow, Row};

    let (_pump, ui, _context) = review_window(1024, 640);
    ui.set_page(PageKind::Home);
    let ids = ui.global::<Ids>();
    let home = focus::section(ids.get_home());
    let top = focus::section(ids.get_top());
    let up = crate::keys::Pressed::plain(crate::keys::named("up").unwrap());
    ui.global::<FocusState>().set_visible(true);
    for hidden in [false, true, false] {
        ui.global::<ShellLayout>().set_hide_top_menu(hidden);
        let mut graph = PageFocus::with_chrome(&ui, home, Exit::ToRail);
        graph.set_rows([Row::new(
            focus::row(ids.get_home_continue_row()),
            Flow::Horizontal,
            focus::indexed(1),
        )]);
        graph.focus_on(Target::section(home)).unwrap();
        assert_eq!(graph.handle(&ui, &up), Step::Handled);
        assert_eq!(
            graph.focus().unwrap().section,
            if hidden { home } else { top }
        );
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
    // Two 266px pitches put card 202 under the first trending poster.
    let before = shell.focus_graph_builds.get();
    for frame in 1..=120 {
        ui.invoke_scrolled(row, -532.0 * frame as f32 / 120.0);
    }
    assert_eq!(shell.focus_graph_builds.get(), before);
    let press = |name| shell.handle_key(&crate::keys::named(name).unwrap(), false);
    assert!(press("down"));
    assert_eq!(shell.focus_graph_builds.get(), before + 1);
    assert_eq!((focus.get_row(), focus.get_item()), (row, 202));

    // Repeated offsets and malformed input must not invalidate clean geometry.
    ui.invoke_scrolled(row, -532.0);
    ui.invoke_scrolled(row, f32::NAN);
    assert!(press("right"));
    assert_eq!(focus.get_item(), 203);
    assert_eq!(shell.focus_graph_builds.get(), before + 1);
}
