use super::*;
use slint::platform::PointerEventButton;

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
        // A long title must not paint white glyphs over the thumbnail, off
        // either edge of the card, or onto the video in its text-only state.
        let left = width - 456;
        let copy_start = left
            + if video.get_next_art().size().width > 0 {
                168
            } else {
                12
            };
        for y in (height - 240)..(height - 209) {
            let pixels = pump.pixels.borrow();
            let row = &pixels[(y * width) as usize..((y + 1) * width) as usize];
            assert!(
                row[..copy_start as usize]
                    .iter()
                    .chain(&row[(width - 34) as usize..])
                    .all(|p| p.r < 200 || p.g < 200 || p.b < 200),
                "title escaped its copy column: {name}, {width}, row {y}",
            );
        }
        // Count only the synthetic episode image's bright magenta ident.
        pump.pixels
            .borrow()
            .iter()
            .filter(|p| p.r > 190 && p.g < 55 && p.b > 175)
            .count()
    };
    let click = |right: f32| {
        let position = LogicalPosition::new(width as f32 - right, height as f32 - 158.);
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
    click(379.);
    click(240.);
    click(101.);
    assert_eq!(&*actions.borrow(), &["credits", "play", "cancel"]);
    video.set_next_art(Image::default());
    video.set_skip_label("".into());
    video.set_countdown(0);
    assert!(frame("manual") <= baseline + 100, "stale episode art");
    click(344.);
    click(136.);
    assert_eq!(
        &*actions.borrow(),
        &["credits", "play", "cancel", "play", "cancel"]
    );
    video.set_up_next("Episode 20".into());
    video.set_next_title("".into());
    video.set_next_detail("".into());
    frame("minimal");
    video.set_menu(VideoMenuKind::Settings);
    pump.step();
    click(344.);
    click(136.);
    assert_eq!(
        actions.borrow().len(),
        5,
        "menu must suppress underlying actions"
    );
}
