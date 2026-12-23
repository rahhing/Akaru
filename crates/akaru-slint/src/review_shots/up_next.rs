use slint::platform::PointerEventButton;

use super::{
    player::{UP_NEXT, region, shown},
    *,
};

#[test]
fn up_next_narrow() {
    check_player(1024, 640);
}

#[test]
fn up_next_full() {
    check_player(1440, 900);
}

fn check_player(width: u32, height: u32) {
    let (pump, ui, _context) = review_window(width, height);
    let video = ui.global::<VideoData>();

    ui.set_page(PageKind::Player);
    video.set_controls_visible(true);
    video.set_still(still(130));
    video.set_episode_title("Opening Signal".into());
    video.set_series_title("Orbit of Ash".into());
    video.set_progress(0.94);
    video.set_skip_label("Skip credits".into());
    video.set_up_next("S01 E02".into());
    video.set_next_title("Second Signal · Across the quiet sea and beyond the horizon".into());
    video.set_next_detail("Orbit of Ash · 24 min".into());
    video.set_countdown(7);

    let actions = Rc::new(RefCell::new(Vec::new()));
    let record = |name: &'static str| {
        let log = actions.clone();
        move || log.borrow_mut().push(name)
    };

    video.on_skip_marker(record("credits"));
    video.on_play_next(record("play"));
    video.on_cancel_next(record("cancel"));

    let frame = |name: &str| {
        pump.step();
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(650));
        pump.window.request_redraw();
        pump.step();
        if let Some(folder) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            let path = PathBuf::from(folder).join(format!("up-next-{width}-{name}.png"));

            save(&path, &pump, PhysicalSize::new(width, height)).unwrap();
        }

        let card = region(&ui, UP_NEXT);

        assert!(shown(&card));

        let illustrated = video.get_next_art().size().width > 0;
        let copy_start = card.x as u32 + if illustrated { 168 } else { 12 };
        let copy_end = (card.x + card.width) as u32 - 10;
        let title_top = card.y as u32 + 38;

        for y in title_top..title_top + 28 {
            let pixels = pump.pixels.borrow();
            let row = &pixels[(y * width) as usize..((y + 1) * width) as usize];

            assert!(
                row[..copy_start as usize]
                    .iter()
                    .chain(&row[copy_end as usize..])
                    .all(|p| p.r < 200 || p.g < 200 || p.b < 200),
                "title escaped its copy column: {name}, {width}, row {y}",
            );
        }

        pump.pixels
            .borrow()
            .iter()
            .filter(|p| p.r > 190 && p.g < 55 && p.b > 175)
            .count()
    };
    let press_at = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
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
    let click = |index: usize, count: usize| {
        let card = region(&ui, UP_NEXT);
        let slot = (card.width - 16.0) / count as f32;

        press_at(
            card.x + 8.0 + (index as f32 + 0.5) * slot,
            card.y + card.height - 32.0,
        );
    };

    let baseline = frame("fallback");

    for (name, w, h) in [("landscape", 320, 180), ("portrait", 180, 270)] {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);

        for (i, p) in pixels.make_mut_slice().iter_mut().enumerate() {
            let x = i as u32 % w;
            let y = i as u32 / w;

            *p = if (x + y) % 80 < 40 {
                Rgba8Pixel::new(253, 12, 226, 255)
            } else {
                Rgba8Pixel::new(28, 62, 105, 255)
            };
        }
        video.set_next_art(Image::from_rgba8(pixels));

        assert!(
            frame(name) > baseline + 500,
            "missing {name} episode artwork at {width}"
        );
    }
    click(0, 3);
    click(1, 3);
    click(2, 3);

    assert_eq!(&*actions.borrow(), &["credits", "play", "cancel"]);

    video.set_next_art(Image::default());
    video.set_skip_label("".into());
    video.set_countdown(0);

    assert!(frame("manual") <= baseline + 100, "stale episode art");

    click(0, 2);
    click(1, 2);

    assert_eq!(
        &*actions.borrow(),
        &["credits", "play", "cancel", "play", "cancel"]
    );

    video.set_up_next("Episode 20".into());
    video.set_next_title("".into());
    video.set_next_detail("".into());
    frame("minimal");

    let open = region(&ui, UP_NEXT);

    video.set_menu(VideoMenuKind::Settings);
    pump.step();
    for x in [open.x + 100.0, open.x + open.width - 100.0] {
        press_at(x, open.y + open.height - 32.0);
    }

    assert_eq!(
        actions.borrow().len(),
        5,
        "menu must suppress underlying actions"
    );
}
