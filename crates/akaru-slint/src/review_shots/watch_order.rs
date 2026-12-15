use super::*;
use crate::WatchOrderData;
use akaru_app::{AniListId, TitleKey, WatchEdge, WatchNode, WatchOrder};
use slint::platform::{Key, PointerEventButton};

#[test]
fn watch_order_narrow() {
    check_scene(1024, 640);
}

#[test]
fn watch_order_full() {
    check_scene(1440, 900);
}

fn check_scene(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);
    let names = [
        "Orbit of Ash",
        "After the rain",
        "Second Signal",
        "Late summer",
        "A different shore",
        "The last crossing",
        "Radio days",
        "Between stations",
        "Cloudland",
    ];
    let graph = WatchOrder {
        nodes: names
            .iter()
            .enumerate()
            .map(|(i, name)| WatchNode {
                key: TitleKey::AniList(AniListId::new(7000 + i as u32)),
                title: name.to_string(),
                format: if i < 6 { "TV" } else { "Movie" }.into(),
                release: if i == 8 {
                    String::new()
                } else {
                    format!("{}-03", 2014 + i)
                },
                progress: if i == 0 {
                    "4 / 12".into()
                } else {
                    String::new()
                },
                available: i == 1,
                cover: None,
            })
            .collect(),
        edges: (1..names.len())
            .map(|to| WatchEdge {
                from: if to <= 5 { to - 1 } else { to - 6 },
                to,
                kind: if to <= 5 { "Sequel" } else { "Side story" }.into(),
            })
            .collect(),
        partial: true,
    };
    crate::pages::title::watch_order::fixture(&ui, graph);
    let data = ui.global::<WatchOrderData>();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let log = opened.clone();
    data.on_open_node(move |key| log.borrow_mut().push(key));
    let weak = ui.as_weak();
    data.on_dismiss(move || weak.unwrap().global::<WatchOrderData>().set_open(false));
    let nodes = data.get_nodes();
    for i in 0..nodes.row_count() - 1 {
        let mut node = nodes.row_data(i).unwrap();
        node.art = music_art(i, false);
        nodes.set_row_data(i, node);
    }
    let frame = |name: &str| {
        pump.step();
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(400));
        pump.window.request_redraw();
        pump.step();
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            save(
                &PathBuf::from(dir).join(format!("order-{width}-{name}.png")),
                &pump,
                PhysicalSize::new(width, height),
            )
            .unwrap();
        }
    };
    let press = |text: slint::SharedString| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        pump.step();
    };
    let gesture = |start: LogicalPosition, delta: f32, reverse: bool| {
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position: start });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button,
        });
        let mut position = LogicalPosition::new(start.x + delta, start.y);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        pump.step();
        let pan = data.get_pan_x();
        if reverse {
            position = start;
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            pump.step();
        }
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        pump.step();
        pan
    };
    let center = |index| {
        let node = nodes.row_data(index).unwrap();
        LogicalPosition::new(
            48. + data.get_pan_x() + (node.x + 118.) * data.get_scale(),
            112. + data.get_pan_y() + (node.y + 48.) * data.get_scale(),
        )
    };
    frame("tree");
    // Sample the blank center band behind the light title and status text.
    for key in [0, 1] {
        let c = center(key);
        let p = pump.pixels.borrow()[c.y as usize * width as usize + c.x as usize];
        assert!(
            u32::from(p.r) * 3 + u32::from(p.g) * 6 + u32::from(p.b) < 1120,
            "Watch Order node {key} needs a dark label background"
        );
    }
    assert_eq!(data.get_focused(), 0);
    assert!(!data.get_can_chronology());
    assert!(data.get_status().contains("Partial"));
    let initial = data.get_pan_x();
    let moved = gesture(center(1), -70., true);
    assert!(moved < initial - 40., "card drag should pan the camera");
    assert!(
        opened.borrow().is_empty(),
        "return drag must not open a title"
    );
    gesture(center(1), 1., false);
    assert_eq!(&*opened.borrow(), &[1]);
    press(Key::RightArrow.into());
    assert_eq!(data.get_focused(), 1);
    press(Key::Return.into());
    assert_eq!(&*opened.borrow(), &[1, 1]);
    let toolbar = |right: f32| {
        gesture(LogicalPosition::new(width as f32 - right, 65.), 0., false);
    };
    toolbar(174.);
    assert!(data.get_scale() > 1.);
    toolbar(113.);
    frame("fit");
    assert!(data.get_scale() < 1.);
    for n in nodes.iter() {
        let x = data.get_pan_x() + n.x * data.get_scale();
        let y = data.get_pan_y() + n.y * data.get_scale();
        assert!(x >= -1. && x + 236. * data.get_scale() <= width as f32 - 95.);
        assert!(y >= -1. && y + 96. * data.get_scale() <= height as f32 - 215.);
    }
    press("2".into());
    assert_eq!(data.get_mode(), 1);
    frame("release");
    press("3".into());
    assert_eq!(
        data.get_mode(),
        1,
        "unavailable story order must stay disabled"
    );
    press("1".into());
    assert_eq!(data.get_mode(), 0);
    assert_eq!(data.get_focused(), 1);
    press(Key::Escape.into());
    assert!(!data.get_open());
    data.set_nodes(ModelRc::default());
    data.set_lines(ModelRc::default());
    data.set_focused(-1);
    data.set_status("Could not load related titles.".into());
    data.set_open(true);
    frame("unavailable");
    press(Key::Return.into());
    assert_eq!(&*opened.borrow(), &[1, 1]);
    toolbar(48.);
    assert!(!data.get_open());
}

#[test]
fn missing_local_file_returns_to_the_same_page_without_a_retry_or_private_path() {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(1024, 640);
    let session = crate::start_session(&ui, &options, crate::router::Video::Headless).unwrap();
    session.router.start(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    pump.step();
    let directory = tempfile::tempdir().unwrap();
    session
        .router
        .open(Page::Player(crate::navigation::PlayRequest::Local(
            directory.path().join("private-user-name.mkv"),
        )));
    let failure = ui.global::<crate::PlaybackFailure>();
    pump.settle(|| failure.get_visible());
    assert!(failure.get_visible());
    assert_eq!(failure.get_reason(), "File not found");
    assert!(failure.get_alternative().is_empty());
    assert_eq!(session.router.current(), Page::Discover);
    if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
        save(
            &PathBuf::from(dir).join("missing-file.png"),
            &pump,
            PhysicalSize::new(1024, 640),
        )
        .unwrap();
    }
    failure.invoke_dismiss();
    pump.step();
    assert!(!failure.get_visible());
    assert_eq!(session.router.current(), Page::Discover);
}

#[test]
fn spoiler_grid_narrow() {
    check_spoilers(1024, 640);
}
#[test]
fn spoiler_grid_full() {
    check_spoilers(1440, 900);
}
fn check_spoilers(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);
    let data = ui.global::<TitleData>();
    data.set_header(TitleHeader {
        title: "Signal over the Sound".into(),
        kind: "Show".into(),
        playable: true,
        banner: still(116),
        ..Default::default()
    });
    let settings = ui.global::<SettingsData>();
    let protect = |hide| {
        settings.set_hide_spoiler_titles(hide);
        settings.set_hide_spoiler_thumbnails(hide);
        settings.set_hide_spoiler_descriptions(hide);
    };
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(320, 180);
    pixels
        .make_mut_slice()
        .fill(Rgba8Pixel::new(248, 31, 190, 255));
    let art = Image::from_rgba8(pixels);
    let populate = |secret: bool| {
        data.set_episodes(ModelRc::new(VecModel::from(
            (1..=8)
                .map(|id| crate::EpisodeRow {
                    key: id,
                    number: id,
                    label: format!("Episode {id}").into(),
                    title: if secret && id == 1 {
                        "Unexpected return"
                    } else {
                        "Open water"
                    }
                    .into(),
                    summary: if secret && id == 1 {
                        "A long-lost friend comes home."
                    } else {
                        "The first voyage."
                    }
                    .into(),
                    watched: id == 2,
                    length: "24m".into(),
                    playable: true,
                    thumbnail: if secret && id == 1 {
                        art.clone()
                    } else {
                        still(123)
                    },
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )))
    };
    let frame = |name: &str| {
        pump.step();
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(450));
        pump.window.request_redraw();
        pump.step();
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            save(
                &PathBuf::from(dir).join(format!("spoiler-{width}-{name}.png")),
                &pump,
                PhysicalSize::new(width, height),
            )
            .unwrap();
        }
        pump.pixels.borrow().clone()
    };
    populate(true);
    pump.run_for(Duration::from_millis(320));
    data.set_scroll(-310.);
    pump.run_for(Duration::from_millis(400));
    let visible = frame("unprotected");
    let bright = |p: &slint::Rgb8Pixel| p.r > 235 && p.g < 45 && p.b > 175;
    let (y, row) = visible
        .chunks_exact(width as usize)
        .enumerate()
        .find(|(_, row)| row.iter().filter(|p| bright(p)).count() > 75)
        .unwrap();
    let x = row.iter().position(bright).unwrap() + 46;
    protect(true);
    let masked = frame("hidden");
    assert!(!masked.iter().any(bright));
    populate(false);
    let alternate = frame("alternate");
    assert_eq!(
        masked
            .iter()
            .zip(alternate.iter())
            .filter(|(a, b)| a != b)
            .count(),
        0,
        "unseen title, artwork or synopsis leaked"
    );
    populate(true);
    pump.step();
    let played = Rc::new(std::cell::Cell::new(-1));
    let log = played.clone();
    data.on_play_episode(move |id| log.set(id));
    let click = |x: usize, y: usize| {
        let position = LogicalPosition::new(x as f32, y as f32);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
        pump.step();
    };
    let layout = ui.global::<ShellLayout>();
    let right = (width as f32 + layout.get_left() - layout.get_right()
        + if width == 1024 {
            ui.get_browsing_content_width()
        } else {
            -16.
        })
        / 2.;
    click(right as usize - 84, y + 20);
    assert_eq!(data.get_revealed_episode(), 1);
    assert_eq!(played.get(), -1);
    let revealed = frame("revealed");
    assert!(bright(&revealed[(y + 35) * width as usize + x]));
    click(x, y + 35);
    assert_eq!(played.get(), 1);
    protect(false);
    pump.step();
    assert_eq!(data.get_revealed_episode(), -1);
}

#[test]
fn offline_watch_order_dismisses_to_the_same_title() {
    let options = Options::parse(["--offline".to_owned()].into_iter()).unwrap();
    let (pump, ui, _context) = review_window(1024, 640);
    let session = crate::start_session(&ui, &options, crate::router::Video::Still).unwrap();
    session.router.start(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    pump.step();
    let card = ui.get_trending().row_data(0).expect("sample Discover card");
    ui.invoke_open_title(card.id);
    pump.run_for(Duration::from_millis(450));
    let original = Page::Title(TitleKey::AniList(AniListId::new(card.id as u32)));
    assert_eq!(session.router.current(), original);
    let data = ui.global::<WatchOrderData>();
    assert!(data.get_enabled());
    data.invoke_launch();
    assert!(data.get_open());
    data.invoke_dismiss();
    data.invoke_launch();
    pump.settle(|| !data.get_loading());
    assert!(data.get_open() && !data.get_loading());
    assert_eq!(data.get_nodes().row_count(), 0);
    assert!(!data.get_status().is_empty());
    data.invoke_dismiss();
    pump.step();
    assert!(!data.get_open());
    assert_eq!(session.router.current(), original);
    assert_eq!(ui.global::<TitleData>().get_header().title, card.title);
}
