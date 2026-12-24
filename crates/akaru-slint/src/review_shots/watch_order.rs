use akaru_app::{AniListId, LibrarySpan, ListProgress, TitleKey, WatchEntry, WatchOrder};
use slint::platform::{Key, PointerEventButton};

use super::*;
use crate::WatchOrderData;

#[test]
fn watch_order_narrow() {
    check_scene(1024, 640);
}

#[test]
fn watch_order_full() {
    check_scene(1440, 900);
}

fn order_fixture() -> WatchOrder {
    let episode = |number| akaru_app::EpisodeCard {
        title_key: TitleKey::AniList(AniListId::new(7001)),
        reference: akaru_app::EpisodeRef::Main { number },
        season: None,
        title: format!("Episode {number}"),
        overview: String::new(),
        thumbnail: None,
        duration: None,
        availability: Vec::new(),
    };
    let entry = |id: u32, title: &str, format: &str, release: &str| WatchEntry {
        key: TitleKey::AniList(AniListId::new(id)),
        title: title.into(),
        format: format.into(),
        release: release.into(),
        episodes: Some(12),
        step: None,
        relation: String::new(),
        after: None,
        current: false,
        available: false,
        library: None,
        list: None,
        cover: None,
        banner: None,
    };
    let span = |label: &str, watched, next: Option<u32>| LibrarySpan {
        label: label.into(),
        total: 12,
        watched,
        next: next.map(episode),
        season: None,
    };
    WatchOrder {
        title: "Orbit of Ash".into(),
        entries: vec![
            WatchEntry {
                step: Some(1),
                current: true,
                library: Some(span("Season 1 · Episodes 1–12", 12, None)),
                ..entry(7001, "Orbit of Ash", "TV", "Spring 2015")
            },
            WatchEntry {
                relation: "Side story".into(),
                after: Some(1),
                episodes: Some(6),
                list: Some(ListProgress {
                    status: akaru_app::AniListStatus::Completed,
                    progress: 6,
                }),
                ..entry(
                    7002,
                    "Orbit of Ash: Short Circuits",
                    "Special",
                    "Summer 2015",
                )
            },
            WatchEntry {
                step: Some(2),
                current: true,
                library: Some(span("Season 1 · Episodes 13–24", 8, Some(21))),
                ..entry(
                    7003,
                    "Orbit of Ash: Battle at the Harbour",
                    "TV",
                    "Fall 2015",
                )
            },
            WatchEntry {
                relation: "Side story".into(),
                after: Some(2),
                episodes: Some(1),
                ..entry(7004, "Orbit of Ash: A Vampire's Tale", "OVA", "2016")
            },
            WatchEntry {
                step: Some(3),
                ..entry(7005, "Orbit of Ash: Last Light", "Movie", "Spring 2018")
            },
        ],
        partial: false,
        library_only: false,
    }
}

fn check_scene(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);

    let set_art = crate::pages::title::watch_order::fixture(&ui, order_fixture());

    for index in 0..5 {
        set_art(index, music_art(index, false), still(116 + index as u8 * 9));
    }

    let data = ui.global::<WatchOrderData>();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let played = Rc::new(RefCell::new(Vec::new()));
    let log = opened.clone();

    data.on_open_entry(move |row| log.borrow_mut().push(row));

    let log = played.clone();

    data.on_play_entry(move |row| log.borrow_mut().push(row));

    let weak = ui.as_weak();

    data.on_dismiss(move || weak.unwrap().global::<WatchOrderData>().set_open(false));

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
    let rows = data.get_nodes();

    frame("graph");

    assert_eq!(rows.row_count(), 5);
    assert!(data.get_has_extras());
    assert_eq!(data.get_focused(), 2, "the part in progress is up next");

    let first = rows.row_data(0).unwrap();
    let extra = rows.row_data(1).unwrap();
    let next = rows.row_data(2).unwrap();

    assert!(next.next && !first.next);
    assert_eq!(next.status, "8 of 12 watched");
    assert_eq!(next.detail, "TV · 12 episodes · Fall 2015");
    assert_eq!(first.status, "Watched");
    assert_eq!(extra.status, "Completed");
    assert_eq!(rows.row_data(4).unwrap().status, "Not in your library");
    assert!(
        next.x > extra.x && extra.x > first.x,
        "the story runs left to right"
    );
    assert_eq!(next.y, first.y);
    assert_ne!(extra.y, first.y, "side stories branch off the lane");

    let labels = data.get_labels();
    let texts = (0..labels.row_count())
        .map(|i| labels.row_data(i).unwrap().text.to_string())
        .collect::<Vec<_>>();

    assert_eq!(
        texts.iter().filter(|t| *t == "SEQUEL").count(),
        2,
        "{texts:?}"
    );
    assert_eq!(texts.iter().filter(|t| *t == "SIDE STORY").count(), 2);
    assert!(!data.get_lane_path().is_empty() && !data.get_arrow_path().is_empty());
    assert!(data.get_summary().contains("3 parts in the main story"));

    press("p".into());

    assert_eq!(&*played.borrow(), &[2]);
    assert!(!ui.global::<FocusState>().get_visible());

    press(Key::RightArrow.into());

    assert!(ui.global::<FocusState>().get_visible());
    assert_eq!(rows.row_data(data.get_focused() as usize).unwrap().key, 3);

    press(Key::Return.into());

    assert_eq!(&*opened.borrow(), &[3]);

    press(Key::LeftArrow.into());

    assert_eq!(data.get_focused(), 2);

    let scale = data.get_scale();

    press("-".into());

    assert!(data.get_scale() < scale);

    press("0".into());
    frame("fit");

    press("2".into());

    assert_eq!(data.get_filter(), 1);
    assert_eq!(rows.row_count(), 3);
    assert_eq!(rows.row_data(data.get_focused() as usize).unwrap().key, 2);

    frame("main-story");
    press("1".into());

    assert_eq!(rows.row_count(), 5);

    let target = rows.row_data(data.get_focused() as usize).unwrap();
    let pad = if width as f32 - 48. < 720. { 20. } else { 28. };
    let scale = data.get_scale();

    let click = LogicalPosition::new(
        24. + pad + data.get_pan_x() + (target.x + target.w / 2.) * scale,
        24. + 108. + data.get_pan_y() + (target.y + target.h / 2.) * scale,
    );
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position: click },
        WindowEvent::PointerPressed {
            position: click,
            button,
        },
        WindowEvent::PointerReleased {
            position: click,
            button,
        },
    ] {
        ui.window().dispatch_event(event);
    }
    pump.step();

    assert_eq!(&*opened.borrow(), &[3, 2]);

    press(Key::Escape.into());

    assert!(!data.get_open());

    data.set_nodes(ModelRc::default());
    data.set_labels(ModelRc::default());
    data.set_focused(-1);
    data.set_status("No related seasons, movies or specials found.".into());
    data.set_open(true);
    frame("unavailable");
    press(Key::Return.into());

    assert_eq!(opened.borrow().len(), 2);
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
    let reveal = find::inside(&ui, find::starting_with(&ui, "Play Episode 1,"), "Reveal").center();

    click(reveal.x as usize, reveal.y as usize);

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
